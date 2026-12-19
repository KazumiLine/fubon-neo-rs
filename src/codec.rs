//! UniFFI `RustBuffer` 序列化編解碼。
//!
//! 格式逐項對照官方 C++ 生成綁定的 converter（`fubon.cpp` 的
//! `FfiConverter*::read/write` 與 `RustStream`）：
//! - 數值（i32/i64/u64/f64）big-endian 固定寬度；bool 1 byte（0/1，讀取時非零為 true）
//! - string：i32 長度前綴 + UTF-8 bytes（巢狀時）；頂層參數/回傳的 string 是 raw bytes，見 [`crate::ffi`]
//! - sequence：i32 元素數 + 逐元素
//! - optional：1 byte 標記（0/1），有值時接內容
//! - enum / error variant：i32 discriminant（官方值，見生成碼）
//! - record：欄位依宣告順序連續寫入，無長度前綴
//! - object handle：u64 big-endian 指標值

use crate::FubonError;

/// 可序列化進 UniFFI buffer 的型別。
pub trait Encode {
    fn encode(&self, w: &mut Writer);
}

/// 可從 UniFFI buffer 反序列化的型別。
pub trait Decode: Sized {
    fn decode(r: &mut Reader<'_>) -> Result<Self, FubonError>;
}

#[derive(Debug, Default)]
pub struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    pub fn put_u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    pub fn put_bool(&mut self, v: bool) {
        self.buf.push(u8::from(v));
    }

    pub fn put_i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    pub fn put_i64(&mut self, v: i64) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    pub fn put_u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    pub fn put_f64(&mut self, v: f64) {
        self.buf.extend_from_slice(&v.to_be_bytes());
    }

    /// 巢狀 string：i32 長度前綴 + UTF-8。
    pub fn put_string(&mut self, v: &str) {
        self.put_i32(v.len() as i32);
        self.buf.extend_from_slice(v.as_bytes());
    }
}

#[derive(Debug)]
pub struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    pub fn remaining(&self) -> usize {
        self.buf.len() - self.pos
    }

    pub fn is_exhausted(&self) -> bool {
        self.pos == self.buf.len()
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8], FubonError> {
        if self.remaining() < n {
            return Err(FubonError::Codec(format!(
                "buffer underflow: need {n} bytes, {} remaining",
                self.remaining()
            )));
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    pub fn get_u8(&mut self) -> Result<u8, FubonError> {
        Ok(self.take(1)?[0])
    }

    pub fn get_bool(&mut self) -> Result<bool, FubonError> {
        Ok(self.get_u8()? != 0)
    }

    pub fn get_i32(&mut self) -> Result<i32, FubonError> {
        Ok(i32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub fn get_i64(&mut self) -> Result<i64, FubonError> {
        Ok(i64::from_be_bytes(self.take(8)?.try_into().unwrap()))
    }

    pub fn get_u64(&mut self) -> Result<u64, FubonError> {
        Ok(u64::from_be_bytes(self.take(8)?.try_into().unwrap()))
    }

    pub fn get_f64(&mut self) -> Result<f64, FubonError> {
        Ok(f64::from_be_bytes(self.take(8)?.try_into().unwrap()))
    }

    pub fn get_string(&mut self) -> Result<String, FubonError> {
        let len = self.get_i32()?;
        if len < 0 {
            return Err(FubonError::Codec(format!("negative string length {len}")));
        }
        let bytes = self.take(len as usize)?;
        String::from_utf8(bytes.to_vec())
            .map_err(|e| FubonError::Codec(format!("invalid UTF-8 string: {e}")))
    }
}

macro_rules! impl_prim {
    ($t:ty, $put:ident, $get:ident) => {
        impl Encode for $t {
            fn encode(&self, w: &mut Writer) {
                w.$put(*self);
            }
        }
        impl Decode for $t {
            fn decode(r: &mut Reader<'_>) -> Result<Self, FubonError> {
                r.$get()
            }
        }
    };
}

impl_prim!(bool, put_bool, get_bool);
impl_prim!(i32, put_i32, get_i32);
impl_prim!(i64, put_i64, get_i64);
impl_prim!(u64, put_u64, get_u64);
impl_prim!(f64, put_f64, get_f64);

impl Encode for String {
    fn encode(&self, w: &mut Writer) {
        w.put_string(self);
    }
}

impl Encode for str {
    fn encode(&self, w: &mut Writer) {
        w.put_string(self);
    }
}

impl Decode for String {
    fn decode(r: &mut Reader<'_>) -> Result<Self, FubonError> {
        r.get_string()
    }
}

impl<T: Encode + ?Sized> Encode for &T {
    fn encode(&self, w: &mut Writer) {
        (**self).encode(w);
    }
}

impl<T: Encode> Encode for Option<T> {
    fn encode(&self, w: &mut Writer) {
        match self {
            None => w.put_u8(0),
            Some(v) => {
                w.put_u8(1);
                v.encode(w);
            }
        }
    }
}

impl<T: Decode> Decode for Option<T> {
    fn decode(r: &mut Reader<'_>) -> Result<Self, FubonError> {
        if r.get_u8()? == 0 {
            Ok(None)
        } else {
            Ok(Some(T::decode(r)?))
        }
    }
}

impl<T: Encode> Encode for [T] {
    fn encode(&self, w: &mut Writer) {
        w.put_i32(self.len() as i32);
        for v in self {
            v.encode(w);
        }
    }
}

impl<T: Encode> Encode for Vec<T> {
    fn encode(&self, w: &mut Writer) {
        self.as_slice().encode(w);
    }
}

impl<T: Decode> Decode for Vec<T> {
    fn decode(r: &mut Reader<'_>) -> Result<Self, FubonError> {
        let count = r.get_i32()?;
        if count < 0 {
            return Err(FubonError::Codec(format!(
                "negative sequence length {count}"
            )));
        }
        // 不依 count 直接 reserve，避免惡意/損壞 buffer 造成大配置；
        // 每個元素至少佔 1 byte，remaining 是安全上限。
        let mut out = Vec::with_capacity((count as usize).min(r.remaining() + 1));
        for _ in 0..count {
            out.push(T::decode(r)?);
        }
        Ok(out)
    }
}

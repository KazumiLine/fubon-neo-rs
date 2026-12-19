//! UniFFI scaffolding FFI 基礎層：`RustBuffer` 所有權、`RustCallStatus`
//! 錯誤路徑、contract/checksum 驗證。
//!
//! 所有權規則（對照官方 C++ 生成綁定 `rust_call` / `FfiConverter*::lift/lower`）：
//! - 傳入 scaffolding 的 `RustBuffer` 參數所有權移交給 core，呼叫後不可再釋放。
//! - 回傳的 `RustBuffer` 所有權歸呼叫端，讀完必須以 `ffi_fubon_rustbuffer_free` 釋放。
//! - `RustCallStatus.error_buf` 在 code != 0 時所有權歸呼叫端，必須釋放。
//! - 頂層 string 參數/回傳是 raw UTF-8 bytes（無長度前綴）；
//!   其他型別的 buffer 內容是 [`crate::codec`] 的序列化格式。

use std::ffi::c_void;
use std::sync::OnceLock;

use crate::codec::{Decode, Encode, Reader, Writer};
use crate::generated::ffi as sys;
use crate::FubonError;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct RustBuffer {
    pub capacity: u64,
    pub len: u64,
    pub data: *mut u8,
}

impl RustBuffer {
    pub const fn empty() -> Self {
        Self {
            capacity: 0,
            len: 0,
            data: std::ptr::null_mut(),
        }
    }

    fn as_slice(&self) -> &[u8] {
        if self.data.is_null() || self.len == 0 {
            &[]
        } else {
            // SAFETY: buffer 由 core 配置，len 為有效長度，呼叫端持有所有權期間有效。
            unsafe { std::slice::from_raw_parts(self.data, self.len as usize) }
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct ForeignBytes {
    pub len: i32,
    pub data: *const u8,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct RustCallStatus {
    pub code: i8,
    pub error_buf: RustBuffer,
}

impl Default for RustBuffer {
    fn default() -> Self {
        Self::empty()
    }
}

impl Default for RustCallStatus {
    fn default() -> Self {
        Self::new()
    }
}

impl RustCallStatus {
    pub const fn new() -> Self {
        Self {
            code: 0,
            error_buf: RustBuffer::empty(),
        }
    }
}

/// 官方 SDK 版本（對齊 libfubon v2.5.0）。
pub const SDK_VERSION: &str = "2.5.0";
/// UniFFI contract version（生成碼 `ensure_initialized` 的期望值）。
pub const CONTRACT_VERSION: u32 = 26;

/// 讀取原生庫的 UniFFI contract version。
pub fn contract_version() -> u32 {
    // SAFETY: 純函數，無參數。
    unsafe { sys::ffi_fubon_uniffi_contract_version() }
}

/// 全部 checksum 的 (函數名, 期望值, 原生庫實際值)。
/// 期望值來自官方 C++ 生成碼 `ensure_initialized`。
pub fn checksums() -> Vec<(&'static str, u16, u16)> {
    sys::checksum_table()
        .iter()
        .map(|(name, expected, f)| (*name, *expected, unsafe { f() }))
        .collect()
}

/// 驗證 contract version 與全部 checksum，並註冊 callback vtable。
/// 每個公開方法呼叫前都會經此（Once 快取結果），與官方生成綁定的
/// `initialize()` / `ensure_initialized()` 行為對齊。
pub fn ensure_initialized() -> Result<(), FubonError> {
    static INIT: OnceLock<Result<(), String>> = OnceLock::new();
    INIT.get_or_init(|| {
        let actual = contract_version();
        if actual != CONTRACT_VERSION {
            return Err(format!(
                "UniFFI contract version mismatch: expected {CONTRACT_VERSION}, got {actual}"
            ));
        }
        for (name, expected, actual) in checksums() {
            if expected != actual {
                return Err(format!(
                    "UniFFI API checksum mismatch for {name}: expected {expected}, got {actual}"
                ));
            }
        }
        crate::generated::objects::init_callback_vtable();
        Ok(())
    })
    .clone()
    .map_err(FubonError::ContractMismatch)
}

/// 釋放 core 配置的 buffer。空 buffer 為 no-op。
pub fn free_buffer(buf: RustBuffer) {
    if buf.data.is_null() && buf.capacity == 0 {
        return;
    }
    let mut status = RustCallStatus::new();
    // SAFETY: buf 由 core 配置且所有權歸呼叫端；釋放後不再使用。
    unsafe { sys::ffi_fubon_rustbuffer_free(buf, &mut status) };
    // free 本身失敗無可挽回；若 error_buf 有內容也要釋放避免洩漏一層。
    if status.code != 0 && !status.error_buf.data.is_null() {
        let mut status2 = RustCallStatus::new();
        unsafe { sys::ffi_fubon_rustbuffer_free(status.error_buf, &mut status2) };
    }
}

fn buffer_from_bytes(bytes: &[u8]) -> Result<RustBuffer, FubonError> {
    let foreign = ForeignBytes {
        len: bytes.len() as i32,
        data: bytes.as_ptr(),
    };
    let mut status = RustCallStatus::new();
    // SAFETY: foreign 指向呼叫期間有效的 bytes；core 複製內容。
    let buf = unsafe { sys::ffi_fubon_rustbuffer_from_bytes(foreign, &mut status) };
    check_status(status)?;
    Ok(buf)
}

/// 頂層 string 參數：raw UTF-8 bytes（對照 `FfiConverterString::lower`）。
pub fn lower_string(v: &str) -> Result<RustBuffer, FubonError> {
    buffer_from_bytes(v.as_bytes())
}

/// 其他型別的頂層參數：codec 序列化後包成 buffer。
pub fn lower_value<T: Encode>(v: &T) -> Result<RustBuffer, FubonError> {
    let mut w = Writer::new();
    v.encode(&mut w);
    buffer_from_bytes(&w.into_bytes())
}

/// 頂層 string 回傳：raw bytes 讀出後釋放 buffer。
pub fn lift_string(buf: RustBuffer) -> Result<String, FubonError> {
    let bytes = buf.as_slice().to_vec();
    free_buffer(buf);
    String::from_utf8(bytes).map_err(|e| FubonError::Codec(format!("invalid UTF-8 string: {e}")))
}

/// 其他型別的回傳：codec 反序列化後釋放 buffer；要求 buffer 恰好讀完。
pub fn lift_value<T: Decode>(buf: RustBuffer) -> Result<T, FubonError> {
    let bytes = buf.as_slice().to_vec();
    free_buffer(buf);
    let mut reader = Reader::new(&bytes);
    let value = T::decode(&mut reader)?;
    if !reader.is_exhausted() {
        return Err(FubonError::Codec(format!(
            "trailing {} bytes after decoding {}",
            reader.remaining(),
            std::any::type_name::<T>()
        )));
    }
    Ok(value)
}

/// 處理 `RustCallStatus`：0 成功、1 官方 FubonError、2 core panic。
/// 對照 C++ `check_rust_call`；差異是 code=1 時一律嘗試解碼 FubonError
/// （官方對未宣告錯誤的方法會丟 Unexpected 並洩漏 error_buf），
/// 且所有路徑都釋放 error_buf。
pub fn check_status(status: RustCallStatus) -> Result<(), FubonError> {
    match status.code {
        0 => {
            free_buffer(status.error_buf);
            Ok(())
        }
        1 => {
            // error_buf 內容是序列化 FubonError（i32 variant + string）。
            match lift_value::<FubonError>(status.error_buf) {
                Ok(err) => Err(err),
                Err(codec_err) => Err(FubonError::Codec(format!(
                    "failed to decode FubonError from error_buf: {codec_err}"
                ))),
            }
        }
        2 => {
            let message = if status.error_buf.len > 0 {
                lift_string(status.error_buf)
                    .unwrap_or_else(|_| "A Rust panic has occurred".to_string())
            } else {
                free_buffer(status.error_buf);
                "A Rust panic has occurred".to_string()
            };
            Err(FubonError::Panic(message))
        }
        code => {
            let message = lift_string(status.error_buf).unwrap_or_default();
            Err(FubonError::UnexpectedStatus { code, message })
        }
    }
}

/// 呼叫回傳 `RustBuffer` 的 scaffolding 函數。
///
/// # Safety
/// `f` 必須是簽名正確的 scaffolding 呼叫，且參數 buffer 所有權依約移交。
pub unsafe fn call_buffer<F>(f: F) -> Result<RustBuffer, FubonError>
where
    F: FnOnce(*mut RustCallStatus) -> RustBuffer,
{
    let mut status = RustCallStatus::new();
    let ret = f(&mut status);
    check_status(status)?;
    Ok(ret)
}

/// 呼叫無回傳的 scaffolding 函數。
///
/// # Safety
/// 同 [`call_buffer`]。
pub unsafe fn call_void<F>(f: F) -> Result<(), FubonError>
where
    F: FnOnce(*mut RustCallStatus),
{
    let mut status = RustCallStatus::new();
    f(&mut status);
    check_status(status)
}

/// 呼叫回傳 bool（i8）的 scaffolding 函數。
///
/// # Safety
/// 同 [`call_buffer`]。
pub unsafe fn call_bool<F>(f: F) -> Result<bool, FubonError>
where
    F: FnOnce(*mut RustCallStatus) -> i8,
{
    let mut status = RustCallStatus::new();
    let ret = f(&mut status);
    check_status(status)?;
    Ok(ret != 0)
}

/// 呼叫回傳物件 handle（`void*`）的 scaffolding 函數（constructor / clone）。
///
/// # Safety
/// 同 [`call_buffer`]；回傳 handle 所有權歸呼叫端。
pub unsafe fn call_ptr<F>(f: F) -> Result<*mut c_void, FubonError>
where
    F: FnOnce(*mut RustCallStatus) -> *mut c_void,
{
    let mut status = RustCallStatus::new();
    let ret = f(&mut status);
    check_status(status)?;
    if ret.is_null() {
        return Err(FubonError::Codec(
            "scaffolding returned null object handle".to_string(),
        ));
    }
    Ok(ret)
}

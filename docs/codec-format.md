# 富邦 Neo SDK v2.5.0 — UniFFI 序列化格式與 FFI 協定規格筆記

供 Rust codec 實作對照。結論全部來自生成碼，未執行 `libfubon`；凡生成碼無法直接確認者標 ****。

## 0. 素材與引用縮寫

| 縮寫 | 檔案 |
|---|---|
| `scaffolding.hpp` | `~/workspace/research/fubon-neo-2.5.0/extracted/cpp/fubon-cpp-sdk-2.5.0_unpacked/bindings/fubon_scaffolding.hpp`（263 行） |
| `fubon.hpp` | 同目錄 `fubon.hpp`（6000 行） |
| `fubon.cpp` | 同目錄 `fubon.cpp`（14115 行） |
| `sdk.hpp` | 同目錄 `sdk.hpp`（65 行，手寫 wrapper） |
| `fubon.go` | `~/workspace/research/fubon-neo-2.5.0/extracted/go/fubon-go-sdk-2.5.0_unpacked/fubon/fubon.go`（18642 行） |
| `fubon.h` | 同目錄 `fubon.h`（1984 行） |
| `sdk.go` | 同目錄 `sdk.go`（219 行，手寫 wrapper） |

規模：97 個 method + 2 個 constructor + 7 個 callback method = 106 個 checksum 函數；6 個物件型別（`Accounting`、`FubonCore`、`FugleRealtime`、`FutOptAccounting`、`FutOptFunctions`、`StockFunctions`）；25 個 flat enum；96 個 record converter（`FfiConverterType*`）、63 個 optional converter、34 個 sequence converter（`fubon.hpp` converter 宣告區 L4220 起）。

**總原則（最重要的一句）**：buffer 內所有多位元組數值一律 **big-endian**、無 padding、無 alignment、無欄位名/tag；每個參數各自一個 `RustBuffer`（或直接傳值，見 §6），回傳值一個 `RustBuffer`（或直接傳值），錯誤走 `RustCallStatus` out-param。

---

## 1. RustBuffer / ForeignBytes / RustCallStatus

### 1.1 佈局

```c
struct ForeignBytes { int32_t len; uint8_t *data;}; // scaffolding.hpp:11-14
struct RustBuffer { uint64_t capacity; uint64_t len; uint8_t *data;}; // scaffolding.hpp:16-20
struct RustCallStatus { int8_t code; RustBuffer error_buf;}; // scaffolding.hpp:22-25
```

Go 版相同（`fubon.h:26-41`，差異：`ForeignBytes.data` 為 `const uint8_t*`、`error_buf` 拼作 `errorBuf`）。

- 欄位序固定 `capacity, len, data`，不要寫反。`len` 是有效 byte 數，`capacity` 是配置大小；讀取只看 `data[0..len]`（`fubon.hpp:4126-4129` `RustStreamBuffer`：get 區間 `data..data+len`、put 區間 `data..data+capacity`；`fubon.go:52-55` `AsReader` 用 `len`）。
- 64-bit 下 C ABI 尺寸：`RustBuffer` 24 bytes、`ForeignBytes` 16 bytes（`len` 後 4 bytes padding）、`RustCallStatus` 32 bytes（`code` 後 7 bytes padding，`error_buf` offset 8）。生成碼只給 C struct 宣告，Rust 端應以 `#[repr(C)]` 對應並 static-assert 尺寸/offset。
- `ForeignBytes` 只用於 `ffi_fubon_rustbuffer_from_bytes(ForeignBytes, RustCallStatus*) -> RustBuffer`（`scaffolding.hpp:151`）：把外來 bytes **複製**進 Rust 配置的 buffer；呼叫端保留原記憶體（`fubon.cpp:575-580` `FfiConverterString::lower`、`fubon.go:76-89` `bytesToRustBuffer`）。`len` 為 `int32_t`。
- RustBuffer 管理函數（`scaffolding.hpp:150-153`）：
- `ffi_fubon_rustbuffer_alloc(uint64_t size, RustCallStatus*) -> RustBuffer`
- `ffi_fubon_rustbuffer_from_bytes(ForeignBytes, RustCallStatus*) -> RustBuffer`
- `ffi_fubon_rustbuffer_free(RustBuffer, RustCallStatus*)`
- `ffi_fubon_rustbuffer_reserve(RustBuffer, uint64_t additional, RustCallStatus*) -> RustBuffer`（兩份生成碼都只宣告、從未呼叫）

### 1.2 Buffer 所有權（誰釋放）

生成碼呈現的慣例：

- **參數 buffer**：呼叫端 `lower()` 產生後傳入 method，之後**從不** `rustbuffer_free`（例 `fubon.cpp:626-631` `Accounting::bank_remain`）。所有權移交 Rust 端，由 scaffolding 消費/釋放；Rust codec 不可再 free 參數 buffer。
- **回傳 buffer**：呼叫端 `lift()` 讀完後 `rustbuffer_free(buf)`（每個 record/enum/optional/sequence 的 `lift` 皆然，例 `fubon.cpp:1870-1877` `FfiConverterTypeAccount::lift`；Go `LiftFromRustBuffer` 以 `defer rbuf.Free()`，`fubon.go:123-134`）。
- **error_buf**：同回傳 buffer，由呼叫端 lift 後釋放（見 §1.3）。
- **產生參數 buffer 的兩條路**：
1. C++ record/enum/optional/sequence：`rustbuffer_alloc(allocation_size)` 後用 `RustStream` 寫入（例 `fubon.cpp:1879-1886`）。注意它**不回寫 `buf.len`**——`rustbuffer_alloc(size)` 回傳的 buffer 其 `len == capacity == size`（預先填滿），寫入只是覆寫內容；Rust codec 若走 alloc 路徑，必須把 `len` 設為實際寫入長度，不能只設 capacity。
2. Go 全部型別 + C++ string：先在本地序列化成 bytes，再 `rustbuffer_from_bytes`（`fubon.go:107-121` `LowerIntoRustBuffer`、`fubon.cpp:575-580`）。Rust codec 建議走這條（或 alloc 後正確設 len），語意最明確。
- **空 buffer**：Go `bytesToRustBuffer` 在 `len==0` 時直接回傳零值 `C.RustBuffer{}`（capacity=0,len=0,data=null），不呼叫 from_bytes（`fubon.go:76-79`）；C++ 空 string 則呼叫 from_bytes(len=0)（`fubon.cpp:575-580`）。Rust 端接受零值 buffer 作為空參數（尤其空 string 參數）；Rust codec 產生空 string 參數時可用零值 buffer，讀取時須容忍 data=null 且 len=0。

### 1.3 RustCallStatus.code 語意

`fubon.cpp:349-368` `check_rust_call` 與 `fubon.go:140-158` `checkCallStatus` 完全一致：

| code | 意義 | error_buf 內容 | 呼叫端行為 |
|---|---|---|---|
| 0 | 成功 | 不讀（為零值/空） | 取回傳值 |
| 1 | 型別化錯誤（`FubonError`） | 序列化後的 `FubonError`（§5）：`i32 BE discriminant(1..27)` + `i32 BE len` + message UTF-8 bytes | lift error_buf 後 throw/回傳 error；回傳值不 lift |
| 2 | Rust panic / unexpected error | **原始 UTF-8 字串 bytes，無長度前綴**（整個 buffer 即訊息）；`len==0` 表示 panic 訊息本身建構失敗 | 以 `FfiConverterString::lift`（整 buffer 當字串）讀出後 throw |
| 其他 | 未知 | — | throw "Unexpected Rust call status" |

細節：

- 呼叫前 status 清零：C++ `RustCallStatus status = {0}`（`fubon.cpp:373` `rust_call`）；Go `var status C.RustCallStatus`（`fubon.go:135-138`）。
- code=1 但該 method 無型別化錯誤（error_cb=nullptr）時：C++ 落到 throw "Unexpected Rust call status"，且**不釋放 error_buf**（`fubon.cpp:354-359`）；Go `checkCallStatusUnknown` panic "function not returning an error returned an error"，同樣不釋放（`fubon.go:160-177`）。Rust codec 應比生成碼嚴格：code=1 一律嘗試 lift 並釋放 error_buf，或至少釋放後再報錯。
- code=1/2 時回傳的 `RustBuffer`（若有）生成碼不 lift、不 free（C++ `rust_call` 先 `check_rust_call` 才 return，`fubon.cpp:377-387`；Go 回傳 default value，例 `fubon.go:2320-2325`）。錯誤路徑下 Rust 端回傳零值 buffer，故不 free 不漏；Rust codec 可防禦性地在 code!=0 時 free 回傳 buffer（若 data 非 null），但須確認不會 double-free——保守作法是照生成碼不 free。
- 沒有 code=3（cancelled）用於 `RustCallStatus`；Go `uniffiCallbackCancelled=3`（`fubon.go:14651-14659`）是 foreign-future 通用常數，本 SDK 無 async method，未被使用。

---

## 2. 基本型別編碼（buffer 內，nested）

### 2.1 Byte order 證據

- C++：`RustStream::operator>>`/`operator<<` 在 native 非 big-endian 時把 `sizeof(T)` bytes **反轉**（`fubon.hpp:4146-4170`），即 wire format 為 big-endian。
- Go：所有 `writeInt8/16/32/64`、`writeUint*`、`writeFloat32/64` 與對應 read 全部 `binary.BigEndian`（`fubon.go:194-334`）。

### 2.2 實際用到的型別

API 型別只用到 **i32、i64、u64、f64、bool、string** 六種基本型別（`fubon.hpp:4220-4263` 只有 `FfiConverterInt32/UInt64/Int64/Double/Bool/String` 六個基本 converter；Go 對應 `FfiConverterInt32/Int64/Uint64/Float64/Bool/String`）。i8/i16/u8/u16/u32/f32 **沒有**對應 converter、未出現在任何 record 欄位或參數中（Go `writeInt8` 等只是 optional tag/bool 的底層 helper 與通用模板殘留）。

| 型別 | 寬度 | 編碼 | 出處 |
|---|---|---|---|
| i32 | 4 | big-endian two's complement | `fubon.cpp:456-477` `FfiConverterInt32` |
| i64 | 8 | big-endian two's complement | `fubon.cpp:500-521` `FfiConverterInt64` |
| u64 | 8 | big-endian | `fubon.cpp:478-499` `FfiConverterUInt64` |
| f64 | 8 | IEEE 754 bits 以 big-endian 寫出（byte 反轉） | `fubon.cpp:522-543` `FfiConverterDouble`；Go `writeFloat64` BigEndian |
| bool | 1 | `0x00`=false、`0x01`=true；讀取時任何非零為 true（C++ `!!val` `fubon.cpp:545-566`；Go `readInt8!= 0` `fubon.go:1426-1428`） | 同左 |
| string（nested） | 4+N | `i32 BE byte 長度` + UTF-8 bytes，**無 NUL 結尾** | `fubon.cpp:582-601` `FfiConverterString::read/write`；`fubon.go:1448-1478` |

未使用型別若未來需要（依同一 UniFFI 慣例）：i8/u8 為 1 byte、i16/u16 為 2 bytes BE、u32 為 4 bytes BE、f32 為 4 bytes IEEE 754 BE。Go helper `writeInt16/writeUint32/writeFloat32` 等（`fubon.go:206-252`）支持此推測，但本 SDK 無實際欄位可驗證。

### 2.3 String 的兩種形態（易踩坑）

- **Nested**（record 欄位、optional 內、sequence 元素、error message）：`i32 BE len + bytes`（上表）。
- **Top-level**（參數或回傳值本身是 string 時）：buffer 內容是**原始 UTF-8 bytes，無長度前綴**，長度即 `RustBuffer.len`。證據：`FfiConverterString::lift` 直接以 `(buf.data, buf.len)` 建字串（`fubon.cpp:567-573`），`lower` 以 from_bytes 傳原始 bytes（`fubon.cpp:575-580`）；Go `Lift` 讀完整個 buffer（`fubon.go:1438-1446`），`Lower` 走 `stringToRustBuffer`（`fubon.go:1461-1463`）。
- 同理 panic 的 error_buf（code=2）是 top-level string 形態（§1.3）。
- 長度上限：nested string/sequence 長度為 i32；Go 寫入時檢查 `> math.MaxInt32` panic（`fubon.go:1466-1468`），C++ 直接 cast 截斷（`fubon.cpp:594-597`）。Rust codec 應檢查並報錯。
- UTF-8 有效性：生成碼不驗證（C++/Go 都當 bytes 搬）。Rust 端 scaffolding 以 `String` 型別接收，invalid UTF-8 會導致 panic（code=2）或錯誤；Rust codec 寫入端保證 UTF-8、讀取端應驗證並報錯而非 lossy 轉換（或明確記錄 lossy 決策）。

### 2.4 Sequence

`i32 BE 元素個數` + 依序每個元素的 nested 編碼，無元素長度前綴（元素自帶長度資訊或固定寬度）。

- 出處：`fubon.cpp:12401-12421` `FfiConverterSequenceTypeAccount::read/write`；`fubon.go:17190-17215` `FfiConverterSequenceAccount`。
- 空 sequence = 4 bytes `00 00 00 00`。Go 讀取時 count=0 回傳 nil slice（`fubon.go:17192-17194`），nil 與空在 wire 上無區別。
- Top-level sequence 參數（如 `orders: Vec<FutOptOrder>`）同樣是「一個 RustBuffer，內容為 i32 count + 元素」；但多數 method 回傳的不是裸 sequence，而是 `*Response` record 包裝（§8.2）。

### 2.5 Optional

`1 byte tag`（`0x00`=None、`0x01`=Some；讀取時非零即 Some）+ Some 時接值的 nested 編碼。None 只有 tag 一個 byte，**不是空 buffer**。

- 出處：`fubon.cpp:9533-9542,9674-9691` `FfiConverterOptionalInt64/String::read/write`（tag 以 `char`/`uint8_t` 讀寫）；`fubon.go:14859-14878` `FfiConverterOptionalInt32`（tag 為 int8）。
- Top-level optional 參數（如 constructor 的 `pong_inteval: Option<u64>`、`cert_pass: Option<String>`）也是一個 RustBuffer，內容即 tag(+值)（`fubon.cpp:707-709` `FubonCore::init`）。
- 可巢狀：`Option<Vec<T>>`、`Option<Record>`、`Option<Enum>` 皆為 tag + 內層編碼（63 個 optional converter 涵蓋這些組合）。

### 2.6 Enum（flat，無 associated data）

`i32 BE discriminant`，值從 **1** 開始依宣告序遞增，**0 不使用**（保留/無效）。

- 出處：`fubon.cpp:7180-7225` `FfiConverterBsAction::read/write`（BUY=1, SELL=2, UN_SUPPORTED=3, UN_DEFINED=4）；所有 enum 在 `fubon.hpp` 皆宣告為 `enum class X: int32_t` 且首值 =1。
- 未知 discriminant：C++ throw "No matching X variant"；Go 直接 cast 不驗證（`fubon.go:12972-12975` `BsAction(id)`）。Rust codec 建議回傳 decode error（或保留 raw i32 供 forward-compat，需主代理決策）。
- Top-level enum 參數（如 `filled_history` 的 `market_type: FutOptMarketType`）是一個 RustBuffer，內容為 4 bytes discriminant（`fubon.cpp:1003-1008`）。
- 25 個 enum 的完整 variant/值表見附錄 B。注意多個 enum 有 `UN_SUPPORTED`/`UN_DEFINED` 尾值，顯然是 Rust 端對未知字串的 fallback variant；codec 必須原樣傳遞這些值，不要當錯誤。
- 唯一帶資料的 enum 是錯誤型別 `FubonError`（§5），編碼形狀相同（i32 discriminant + payload），只是出現在 error_buf。

### 2.7 Record

欄位依宣告序依序 nested 編碼，**無長度前綴、無欄位 tag、無 padding**；record 總長度只能靠逐欄位解析得知（string/sequence/optional 自帶長度）。

- 出處：`fubon.cpp:1888-1902` `FfiConverterTypeAccount::read/write`（name, branch_no, account, account_type 四個 string 依序）；`fubon.go:7037-7055` 相同順序。欄位序與 `fubon.hpp:1301-1306` struct 宣告序一致。
- Top-level record 參數/回傳：一個 RustBuffer，內容即欄位串接（無外層長度）。
- 尾隨 bytes：Go `LiftFromRustBuffer` 檢查讀完後無剩餘，否則 panic "Junk remaining in buffer"（`fubon.go:123-134`）；C++ lift 不檢查（`fubon.cpp:1870-1877`）。Rust codec 建議嚴格檢查（decode 後 cursor 必須 == len），有助於及早發現版本不一致。
- 截斷/負長度：生成碼多半直接 crash/panic（C++ stream 讀取失敗不檢查、負 len 進 `string.resize`；Go make 負長度 panic）。Rust codec 必須做 bounds check 並回傳 error，不要照抄。

### 2.8 Map / Bytes / Timestamp / Duration / Custom type

**皆不存在**：

- 無 `FfiConverterMap*`、無 map 型別欄位（`fubon.hpp` 的 `std::map` 僅用於 callback HandleMap，`fubon.hpp:4185-4218`）。
- 無 bytes 型別（`Vec<u8>`）：`ForeignBytes` 只是 buffer 建構機制，不是 API 型別。
- 無 timestamp/duration 型別：`fubon.hpp` include `<chrono>` 但無任何欄位使用；日期/時間一律 string（如 `start_date`、`date`、`time` 欄位）或數值。
- 無 custom type（newtype 包裝）：所有型別都是上述基本型別、record、flat enum、optional、sequence、物件、callback 的組合。

---

## 3. 物件 Handle

### 3.1 物件種類與取得方式

6 個物件：`Accounting`、`FubonCore`、`FugleRealtime`、`FutOptAccounting`、`FutOptFunctions`、`StockFunctions`（`scaffolding.hpp:38-148` 每個都有 clone/free 宣告）。

只有 2 個 constructor（`scaffolding.hpp:49,62`）：

```c
void* uniffi_fubon_fn_constructor_fuboncore_new(RustBuffer pong_inteval, RustBuffer missed_count, RustBuffer url, RustCallStatus *out_status);
void* uniffi_fubon_fn_constructor_fuglerealtime_new(RustCallStatus *out_status);
```

- `FubonCore::new` 參數依序 `Option<u64> pong_inteval`（原文拼字 inteval）、`Option<i64> missed_count`、`Option<String> url`，各自一個 buffer（tag+值形態，§2.5）；`fubon.cpp:706-711`、`fubon.go:2300-2304`。手寫 wrapper 預設值：C++ `init(30, 3, nullopt)`（`sdk.hpp:30-38`），Go `NewFubonSDK()` 傳 `(nil, nil, nil)`（`sdk.go:75-77`）——兩邊預設不同，codec 層不應內建預設，由上層決定。
- 其餘 4 個物件（`Accounting`、`FutOptAccounting`、`FutOptFunctions`、`StockFunctions`）**無 constructor**，只能經 `FubonCore::get_ref() -> SdkRef` 取得（§3.4）；`FugleRealtime` 雖可獨立建構，但其 4 個 method 只是回傳 URL 字串。

### 3.2 Handle 傳遞方式：原生指標 `void*`

- Constructor 回傳 `void*`（owned handle）；clone `void* uniffi_fubon_fn_clone_<obj>(void* ptr, RustCallStatus*) -> void*` 回傳新 handle；free `void uniffi_fubon_fn_free_<obj>(void* ptr, RustCallStatus*)` 消費 handle（`scaffolding.hpp:38-39` 等，每物件一組）。
- handle 是 Rust `Arc<T>` 的 raw pointer（Go 註解明說 `freeRustArcPtr`，`fubon.go:1540-1545`；clone/free 即 Arc strong count +/-）。Rust codec 應把 handle 當 opaque `*mut c_void`，不可解參考、不可自行 free 記憶體，只能呼叫對應 clone/free。
- **Method 呼叫慣例（關鍵）**：每次呼叫 method 前，先 clone 出一個新 handle 作為第一個參數 `ptr` 傳入，呼叫後**不** free 該 clone（`fubon.cpp:626-631`：`auto ptr = this->_uniffi_internal_clone_pointer();` 後直接傳入；Go `incrementPointer` 內部 clone、`decrementPointer` 只減本地計數不 free clone，`fubon.go:1507-1530`）。method 在 Rust 端消費（drop）傳入的 Arc handle；原始 handle 由物件持有，destructor/`Destroy()` 時 free 一次（`fubon.cpp:674-685`、`fubon.go:2190-2193`）。
- Rust codec 實作含意：`call_method(&self)` 內部必須 `clone_handle(self.ptr)` 後傳入，且不得再 free 該 clone；`Drop` 時 `free_handle(self.ptr)` 一次。漏 clone 直接傳原始 ptr 會導致 Rust 端 drop 後 use-after-free。
- Copy 語意：C++ copy constructor 會 clone（`fubon.cpp:616-620`）；Go 以 finalizer + `Destroy()` 管理（`fubon.go:2199-2213`）。Rust 端用 `Clone` impl 呼叫 clone 函數、`Drop` 呼叫 free 函數即可對應。

### 3.3 物件出現在 buffer 內時

物件欄位在 record 內編碼為 **8 bytes big-endian 的指標值**（`uintptr_t`/`uint64` BE），不是原生 endian：

- 寫入：先 clone，再把 clone 的指標值以 BE u64 寫入（`fubon.cpp:1725-1738` `FfiConverterAccounting::lower/write`；`fubon.go:2219-2231` `Write` 用 `writeUint64`）。
- 讀取：讀 BE u64 還原指標，直接接管該 handle（不 clone）（`fubon.cpp:1729-1734`；`fubon.go:2215-2217`）。
- allocation_size 固定 8（`fubon.cpp:1865-1867` 等）。
- 此設計假設 64-bit 平台（指標 8 bytes）；32-bit 未驗證，Rust codec 可 static-assert `size_of::<*mut c_void>() == 8`。

### 3.4 SdkRef：含物件欄位的 record

```c
struct SdkRef { // fubon.hpp:2994-2999，欄位序即 wire 序
std::shared_ptr<StockFunctions> stock;
std::shared_ptr<Accounting> accounting;
std::shared_ptr<FutOptFunctions> futopt;
std::shared_ptr<FutOptAccounting> futopt_accounting;
};
```

- Wire 格式：32 bytes = 4 個 BE u64 指標，依序 stock、accounting、futopt、futopt_accounting（`fubon.cpp:5674-5688` `FfiConverterTypeSdkRef::read/write`；`fubon.go:11321-11339`）。
- `get_ref` 是少數無型別化錯誤的 method（error_cb=nullptr，`fubon.cpp:741-747`），回傳 buffer lift 後 free，4 個 handle 各自接管、之後各自 clone/free 管理。
- 這是唯一含物件欄位的 record；沒有 `Option<Object>` 或 `Vec<Object>`。

---

## 4. Callback（Callback interface `Callback`）

### 4.1 VTable 結構

欄位序固定 8 個函數指標：7 個 method + `uniffi_free` 在最後（`scaffolding.hpp:28-37`；Go 型別化版本 `fubon.h:481-490`）：

```c
struct UniffiVTableCallbackInterfaceCallback {
void *on_order;
void *on_order_changed;
void *on_filled;
void *on_futopt_order;
void *on_futopt_order_changed;
void *on_futopt_filled;
void *on_event;
void *uniffi_free;
};
```

C++ 欄位型別全是 `void*`（`fubon.hpp:4112-4121` 以 `reinterpret_cast<void*>` 填入）；Go 是型別化函數指標（`fubon.h:383-479` 的 `UniffiCallbackInterfaceCallbackMethod0..6` 與 `UniffiCallbackInterfaceFree`）。Rust codec 應定義 `#[repr(C)]` struct、欄位為 `extern "C" fn` 指標。

### 4.2 每個函數指標簽名

7 個 method 簽名形狀一致（`fubon.hpp:4101-4107`；`fubon.h:383,397,411,425,439,453,467`）：

```c
void (*)(uint64_t uniffi_handle, RustBuffer arg0, RustBuffer arg1,
void *uniffi_out_return, RustCallStatus *out_status);
void (*uniffi_free)(uint64_t uniffi_handle);
```

| 欄位 | arg0 | arg1 | 邏輯簽名（`fubon.hpp:4081-4097`） |
|---|---|---|---|
| `on_order` | `Option<String> err` | `OrderResult data` | `void on_order(Option<String>, OrderResult)` |
| `on_order_changed` | `Option<String> err` | `OrderResult data` | 同上 |
| `on_filled` | `Option<String> err` | `FilledData data` | |
| `on_futopt_order` | `Option<String> err` | `FutOptOrderResult data` | |
| `on_futopt_order_changed` | `Option<String> err` | `FutOptOrderResult data` | |
| `on_futopt_filled` | `Option<String> err` | `FutOptFilledData data` | |
| `on_event` | `String code` | `String data` | `void on_event(String, String)`；code 為事件代碼字串（`sdk.go:24` 註解：如 "100" 連線、"200" 登入、"300" 斷線） |

- 每個參數各自一個 RustBuffer，內容為該型別的 top-level 編碼：`Option<String>` 是 tag(+i32 len+bytes)、record 是欄位串接、`String` 是原始 bytes（§2.3）。出處：`fubon.cpp:9286-9411` 各 dispatch 以 `FfiConverterOptionalString::lift(err)`、`FfiConverterTypeOrderResult::lift(data)` 等讀取；Go `fubon.go:14698-14828` 相同。
- 全部 method 回傳 void，無型別化錯誤：`uniffi_out_return` 生成碼完全不使用（C++ `write_value` 是空 lambda，`fubon.cpp:9297` 等；Go dispatch 忽略該參數）。Rust 端傳入 null 或 dummy 指標；Rust codec 的 callback 簽名保留 `*mut c_void` 參數但不寫入。
- `out_status`：C++ dispatch 經 `rust_call_trait_interface`（`fubon.cpp:389-405`）：正常完成**不寫** status（Rust 端預先清零，code=0 即成功）；使用者 callback 丟出 C++ exception 時設 `code=2`、`error_buf = FfiConverterString::lower(e.what())`（原始字串 bytes，無長度前綴，與 panic 路徑同格式）。沒有 code=1 路徑（無型別化錯誤），`rust_call_trait_interface_with_error`（`fubon.cpp:408-428`）是未被使用的模板殘留。
- Go dispatch 完全不寫 `callStatus`、不 recover panic（`fubon.go:14698-14828`）；使用者 panic 會穿過 cgo 邊界。Rust codec 應比照 C++：callback 內 `catch_unwind`，panic 時填 code=2 + 訊息 buffer；並在成功時明確把 `out_status.code` 設 0（不依賴對方清零）。

### 4.3 init_callback_vtable

```c
void uniffi_fubon_fn_init_callback_vtable_callback(UniffiVTableCallbackInterfaceCallback &vtable); // scaffolding.hpp:149
```

- C++ 宣告為 reference、Go 傳 pointer（`fubon.go:14847-14849` `register()` 傳 `&UniffiVTableCallbackInterfaceCallbackINSTANCE`）；ABI 上同為指標。無回傳、無 out_status。
- 呼叫時機：C++ 在 `ensure_initialized()` 最後、checksum 全部通過後呼叫一次（`fubon.cpp:337`），且 `ensure_initialized` 由 `std::call_once` 保證只跑一次（`fubon.cpp:341-346`）；Go 在 package `init()` 中、checksum 檢查**之前**呼叫（`fubon.go:334-338`）。
- VTable 儲存：C++ 是 `static inline` 全域（`fubon.hpp:4112`），Go 是 package 全域變數（`fubon.go:14830-14840`）。Rust 端可能複製 vtable 內容或保留指標；Rust codec 必須讓 vtable 靜態存活（`static`），且只 init 一次（重複 init 的效果生成碼未定義）。

### 4.4 Handle 產生與 inner_register_callback

```c
void uniffi_fubon_fn_method_fuboncore_inner_register_callback(void *ptr, uint64_t callback, RustCallStatus *out_status); // scaffolding.hpp:55
```

- Handle 是呼叫端自產的 `uint64_t`，直接傳值（非 buffer）：`lower(callback)` 把 callback 物件存入本地 HandleMap 並回傳 handle（`fubon.cpp:9267-9269`；`fubon.go:14639-14641`），再傳入 `inner_register_callback`（`fubon.cpp:748-754`；`fubon.go:2397-2405`）。此 method 無型別化錯誤（error_cb=nullptr）、回傳 void。
- Handle 編號：C++ 從 **0** 起遞增（`fubon.hpp:4185-4218` `HandleMap::cur_handle = 0`，insert 回傳現值再 +1）；Go 從 **1** 起（先 +1 再存，`fubon.go:14673-14680`）。兩邊不一致證明 handle 對 Rust 端是 opaque 值、只原樣傳回 dispatch 與 `uniffi_free`；Rust codec 任選起始值（建議從 1 起，保留 0 為無效值方便除錯），但同一 handle 在 `uniffi_free` 前不可重用給不同物件。
- 每次 `inner_register_callback` 都 insert 一筆新 handle（即使同一 callback 物件重複註冊，`lower` 每次都 insert，`fubon.cpp:9267-9269`）。Rust 端保存最新註冊的 handle、舊 handle 會經 `uniffi_free` 釋放或直接遺棄，生成碼無法確認；Rust codec 不應假設重複註冊會自動清理舊 handle。
- Callback 若出現在 buffer 內（本 SDK 無此欄位，僅 converter 存在）：BE u64 handle（`fubon.cpp:9271-9280`；`fubon.go:14635-14645`）。

### 4.5 uniffi_free 語意與 buffer 所有權

- `uniffi_free(handle)`：Rust 端不再需要該 callback 時呼叫，呼叫端從 HandleMap 移除（`fubon.cpp:9413-9415`；`fubon.go:14842-14845`）。移除後該 handle 的 dispatch 不應再發生；C++ dispatch 以 `handle_map.at(handle)` 取物件，未知 handle 會 throw `std::out_of_range` 且**不在** try 內（`fubon.cpp:9287` 在 `rust_call_trait_interface` 之前），Go 則 panic（`fubon.go:14700-14703`）。Rust codec 的 dispatch 應容忍未知/已釋放 handle（忽略或回 code=2），不可 panic 穿過 FFI。
- `uniffi_free` 呼叫時機由 Rust 端決定（如 core 被 drop、或被新 callback 取代時）；生成碼無法確認是否保證呼叫。Rust codec 必須讓 callback 物件存活到 `uniffi_free` 為止，不能在註冊後自行釋放。
- Callback 參數 buffer 所有權：dispatch 端 lift 每個參數 buffer 並 free（`FfiConverterOptionalString::lift(err)` 等內含 `rustbuffer_free`，`fubon.cpp:9290-9291`；Go lift 內 `defer Free()`）。即 Rust 端把 buffer 所有權移交給 callback 實作，實作負責釋放；Rust codec 的 dispatch 讀完（或複製）後必須對每個參數 buffer 呼叫 `ffi_fubon_rustbuffer_free`，即使 decode 失敗也要 free。
- 回傳 buffer：無（void）。錯誤回報只有 `out_status` 的 code=2 路徑（§4.2）；其中 error_buf 由 callback 端以 `rustbuffer_from_bytes` 產生、所有權移交 Rust 端。

---

## 5. 錯誤型別 FubonError

### 5.1 編碼形狀

出現在 `RustCallStatus.error_buf`（code=1 時），內容：

```
i32 BE discriminant (1..27) + i32 BE message 長度 + message UTF-8 bytes
```

即 discriminant 後接一個 nested string（§2.3）。所有 variant 都只攜帶一個 message string，無其他欄位。

- 出處：`fubon.cpp:7733-7827` `FfiConverterFubonError::read/write`（read 以 int32 switch、每 case 讀一個 string；write 寫 `get_variant_idx()` + `what()` string）；`fubon.go:13776-13841` 相同（小差異：Go read 用 `readUint32`、write 用 `writeInt32`，1..27 範圍內 bytes 相同）。
- Discriminant 從 1 起，0 為基底類別預設值（`fubon.hpp:3646-3649` `get_variant_idx() { return 0;}`），wire 上不應出現；未知 discriminant：C++ throw "Unexpected error variant"（`fubon.cpp:7819-7820`），Go panic（`fubon.go:13835-13836`）。注意 Go read 是**先讀 message 再 switch**（`fubon.go:13777-13780`），C++ 是 switch 後讀；bytes 佈局相同，不影響 codec。
- message 是 Rust 端錯誤的 `Display` 字串；內容格式（是否含錯誤碼前綴等）生成碼無法確認，codec 只需原樣保留。

### 5.2 Variant 清單（27 個）

| 值 | Variant | 值 | Variant | 值 | Variant |
|---|---|---|---|---|---|
| 1 | AccountTypeError | 10 | OrderCheckError | 19 | ResponseFormatError |
| 2 | ResponseError | 11 | DmaError | 20 | NoTradeAccountError |
| 3 | LoginError2 | 12 | ResponseProtocalError（原文拼字） | 21 | CanNotModifyError |
| 4 | LoginError | 13 | NoDmaIpError | 22 | ContractError |
| 5 | NotLoginError | 14 | RealtimeError | 23 | PermissionDenied |
| 6 | CertError | 15 | MaintenanceDataFormatError | 24 | InvalidScopeFormat |
| 7 | OtherError | 16 | EmptyTargetResponseError | 25 | SettlementBankNotSupportedError |
| 8 | ConfigUrlError | 17 | EmptyDataError | 26 | NonceError |
| 9 | TwoFactorLoginError | 18 | ResponseParseError | 27 | NoDataResponse |

出處：`fubon.cpp:7738-7817`；`fubon.hpp:3654-4060`（`fubon_error` namespace 下各 struct，`get_variant_idx` 依序 1..27）；`fubon.go:13221-13248,13781-13834`。

### 5.3 Result 成功/失敗路徑

- 97 個 method 中 91 個回傳 `Result<T, FubonError>`：error_cb = `FfiConverterFubonError::lift`（`fubon.cpp` 全域計數 91 處）。成功 code=0 → lift 回傳 buffer 得 T；失敗 code=1 → lift error_buf 得 FubonError 並 throw（C++）/回傳 `(default, *FubonError)`（Go，例 `fubon.go:1831-1834` 起各 method）。
- 6 個 method 無型別化錯誤（error_cb=nullptr）：`FubonCore::get_ref`、`FubonCore::inner_register_callback`、`FugleRealtime` 的 4 個 URL method（`fubon.cpp:743,750,824,831,838,845`）。2 個 constructor 與所有 clone/free 亦無型別化錯誤。這些呼叫若 code=1，生成碼視為 unexpected（§1.3）；code=2 panic 路徑對所有呼叫都存在。
- 雙層錯誤注意：多數 `Result` 的 T 本身是 `*Response` record，內含 `is_success: bool` + `message: Option<String>` 業務層錯誤（§8.2）。`is_success=false` 仍是 code=0 的「成功回傳」，與 FubonError 是兩個獨立層級，codec/上層不可混為一談。

---

## 6. 非 buffer 的直接傳值參數/回傳

`scaffolding.hpp` 全部 223 個宣告盤點：回傳型別 `RustBuffer` 98 個（95 method + 3 rustbuffer 管理函數）、`void*` 8 個、`void` 9 個、`int8_t` 1 個、`uint16_t` 106 個（checksum）、`uint32_t` 1 個（contract version）。

### 6.1 直接傳值參數

| 參數型別 | 出現處 | 說明 |
|---|---|---|
| `void *ptr` | 全部 97 個 method + 6 組 clone/free 的第一參數 | 物件 handle（§3.2），每次 method 傳 clone |
| `uint64_t callback` | `fuboncore_inner_register_callback`（`scaffolding.hpp:55`） | Callback handle（§4.4） |
| `int64_t` | 5 個 method（下表） | 原生 endian、暫存器/堆疊傳值，不經 buffer |
| `RustCallStatus *out_status` | 除 checksum/contract/init-vtable 外全部函數的最後參數 | out-param 指標 |
| `UniffiVTableCallbackInterfaceCallback &` | `init_callback_vtable_callback`（`scaffolding.hpp:149`） | ABI 上為指標（§4.3） |
| `uint64_t size/additional`、`ForeignBytes bytes`、`RustBuffer buf` | rustbuffer 管理函數（`scaffolding.hpp:150-153`） | §1.1 |

`int64_t` 直接參數的 5 個 method（`scaffolding.hpp:93,126,141,142,148`；C++ 以 `FfiConverterInt64::lower` 原樣傳遞，例 `fubon.cpp:1066-1071`）：

| Method | 參數 |
|---|---|
| `FutOptFunctions::make_modify_lot_obj(order, lot)` | `int64_t lot` |
| `StockFunctions::make_modify_quantity_obj(order, quantity)` | `int64_t quantity` |
| `StockFunctions::reserve_cash(account, amount)` | `int64_t amount` |
| `StockFunctions::reserve_stock(account, stock_no, quantity)` | `int64_t quantity` |
| `StockFunctions::transfer_stock(account, target_branch_no, target_account, stock_no, quantity)` | `int64_t quantity` |

注意對比：`Option<i64>` 參數（如 constructor `missed_count`）走 buffer；裸 `i64` 才直接傳值。同理裸 enum/record/sequence/optional/string 一律 buffer，裸 bool/i64/handle 才直接傳值——本 SDK 裸 bool 參數不存在、裸 i32/u64/f64 參數不存在。

### 6.2 直接傳值回傳

| 回傳型別 | 出現處 |
|---|---|
| `void*` | 2 個 constructor + 6 個 clone（§3） |
| `int8_t`（bool） | 僅 `FubonCore::logout() -> bool`（`scaffolding.hpp:57`；C++ `FfiConverterBool::lift(uint8_t)` 非零為 true，`fubon.cpp:762-768`；Go `C.int8_t`，`fubon.go:2458-2471`） |
| `void` | 6 個 free + `inner_register_callback` + `init_callback_vtable_callback` + `rustbuffer_free` |
| `uint16_t` | 106 個 checksum 函數，無參數、無 out_status（§7） |
| `uint32_t` | `ffi_fubon_uniffi_contract_version()`，無參數、無 out_status（§7） |
| `RustBuffer` | 其餘 95 個 method（回傳 record/string/enum 等皆包裝為 buffer） |

---

## 7. ensure_initialized：contract version 與 checksum

- Contract version：bindings 硬編碼 **26**，與 `ffi_fubon_uniffi_contract_version() -> uint32_t` 回傳值比對，不等即 throw/panic（`fubon.cpp:11-17`；`fubon.go:340-350` `uniffiCheckChecksums`）。
- Checksum：106 個 `uniffi_fubon_checksum_<kind>_<...>() -> uint16_t` 函數（宣告 `scaffolding.hpp:154-259`），逐一與硬編碼期望值比對，任一不等即 throw/panic "UniFFI API checksum mismatch"（`fubon.cpp:18-336`；Go 相同值，`fubon.go:351` 起）。組成：97 method + 2 constructor + 7 callback method。完整期望值表見附錄 A（由生成碼擷取，C++/Go 兩邊逐一相同）。
- 執行時機差異：C++ 懶初始化——首次 `rust_call` 時 `call_once(ensure_initialized)`（`fubon.cpp:341-346,370-375`），且參數 `lower()`（含 rustbuffer_alloc/from_bytes）在 initialize 之前就已執行；callback vtable init 在 ensure 的最後（`fubon.cpp:337`）。Go 在 package `init()` 急切執行，先 register vtable 再查 checksum（`fubon.go:334-338`）。
- Rust codec 建議：提供顯式 `init()`，依序 (1) contract version == 26、(2) 106 個 checksum 全比對、(3) init callback vtable，並保證在任何 method/constructor/register 之前完成一次（`Once`）。Checksum 不符應視為 SDK 版本不一致的硬錯誤，不要降級繼續。

---

## 8. 與標準 UniFFI 不同 / 需特別注意之處

### 8.1 整體即標準 UniFFI（contract 26）

序列化（BE、i32 長度前綴、optional tag、enum discriminant 從 1、record 欄位串接、物件指標 BE u64 入 buffer、callback handle + vtable）皆為標準 UniFFI 產物形狀，無自訂 codec 痕跡。真正的特殊點在 API 設計層（以下）與生成碼瑕疵（§8.4）。

### 8.2 `*Response` 包裝與雙層錯誤（最重要）

幾乎所有 method 回傳的不是裸資料，而是 record：

```
{ is_success: bool, data: Option<T>, message: Option<String>}
```

共 35 個 `*Response` record 全部同形（`fubon.hpp` 各 struct；例 `VecOrderResponse` `fubon.hpp:3450-3454`，wire 為 bool + optional sequence + optional string，`fubon.cpp:6928-6940`）。其中 13 個 `Vec*Response` 的 `data` 是 `Option<Vec<...>>`，但命名不一致：`LoginResponse`、`InventoryResponse`、`FilledResponse`、`BatchResponse`、`RealizedResponse` 等非 Vec 前綴者 data 也是 sequence。Codec 實作不要依名稱推斷型別，逐型別照 converter。

錯誤因此有三層：(1) `RustCallStatus` code=1 的 `FubonError`（傳輸/型別化錯誤）、(2) code=0 但 `is_success=false` + `message`（業務錯誤）、(3) callback 的 `err: Option<String>`。上層 API 設計需明確處理三者。

### 8.3 其他 API 形狀注意

- 物件取得路徑不對稱：4 個功能物件只能經 `get_ref()` 的 `SdkRef` 取得（§3.4）；`FugleRealtime` 可獨立建構但只有 URL 字串 method，與 `FubonCore::realtime_ws_url(mode)` 功能重疊。
- Callback 註冊名為 `inner_register_callback`（手寫 wrapper 改名 `register_callback`，`sdk.hpp:58-60`）；callback method 參數是 `(err: Option<String>, data: Record)` 而非 Result 型別，err 與 data 可同時有值，語意由上層定義。
- 拼字原樣保留（codec 符號名必須照抄）：`pong_inteval`、`ResponseProtocalError`、`LoginError2`、`BsAction`（非 BSAction，`fubon.hpp` enum 名）、`TpslOrder`/`FutOptTpslWrapper`（C++）對 `TPSLOrder`（forward decl 區）等大小寫差異以 scaffolding 符號為準。
- 日期/時間/價格多為 string 或 f64 混用（如 `strike_price: Option<f64>` 但 `price: Option<String>`），codec 層不要做型別轉換。

### 8.4 生成碼瑕疵（Rust codec 不要照抄）

1. **`FfiConverterFubonError::allocation_size` 只回 4**（`fubon.cpp:7829-7831`），未計 message string；其 `lower()` 若被呼叫會寫出配置範圍。實際路徑上 FubonError 只被 lift（error_buf 由 Rust 端產生），lower 未被使用。Rust codec 若需產生 error buffer（callback 錯誤路徑不用 FubonError，見 §4.2），自行正確計算長度。
2. **C++ record `lower()` 不回寫 `buf.len`**，依賴 alloc 的 len==capacity（§1.2 推測）；Rust codec 明確設 len。
3. **C++ lift 不檢查尾隨 bytes、不檢查 stream 讀取失敗**；Go lift 檢查尾隨但 string read 用單次 `Read`（`fubon.go:1450-1457`）。Rust codec 做完整 bounds/trailing 檢查。
4. **Go callback dispatch 不寫 callStatus、不 recover**（§4.2）；C++ dispatch 的 handle 查表在 try 外（§4.5）。Rust codec 兩者都防護。
5. **code=1 無 error_cb 時 leak error_buf**（§1.3）；Rust codec 釋放。
6. **Enum 未知值處理不一致**（C++ throw / Go 放行，§2.6）；Rust codec 統一回 decode error 或保留 raw，需決策並記錄。
7. **Handle 起始值不一致**（C++ 0 / Go 1，§4.4）；證明 opaque，Rust codec 自選但文件化。
8. `rustbuffer_reserve` 宣告未用；`rust_call_trait_interface_with_error`、`UniffiForeignFuture*` 型別（`fubon.h:85-379`）皆為模板殘留，本 SDK 無 async/foreign future。

### 8.5 Rust codec 實作檢查清單

- [] `#[repr(C)]` 定義 `RustBuffer{capacity:u64,len:u64,data:*mut u8}`、`ForeignBytes{len:i32,data:*const u8}`、`RustCallStatus{code:i8,error_buf:RustBuffer}`，static-assert 尺寸 24/16/32（64-bit）。
- [] Writer：i32/i64/u64/f64 BE、bool 1 byte、string i32 len+bytes、sequence i32 count、optional tag byte、enum i32 discriminant、record 欄位串接、物件 BE u64 指標、callback handle BE u64（buffer 內時）。
- [] Reader：bounds check、負長度拒絕、UTF-8 驗證、enum discriminant 驗證、讀完 cursor==len 檢查。
- [] Top-level string 參數/回傳走原始 bytes；其餘 top-level 型別走 nested 編碼入 buffer；參數 buffer 所有權移交不 free，回傳/error buffer lift 後 free。
- [] Method 呼叫前 clone handle 傳入、不 free clone；`Clone`→clone 函數、`Drop`→free 函數。
- [] Status 處理：0 取值、1 lift FubonError、2 以原始字串讀 panic 訊息、其他報 unexpected；三路徑都正確釋放 error_buf。
- [] Callback：static vtable（7 method + uniffi_free 序）、init 一次、handle map、dispatch 內 catch_unwind + 填 code=2、參數 buffer 必 free、未知 handle 不 panic、物件存活至 uniffi_free。
- [] Init：contract==26、106 checksum 全驗（附錄 A）、再 init vtable，`Once` 保證。

---

## 附錄 A：Checksum 期望值（106 個）

來源：`fubon.cpp:18-336` `ensure_initialized`，與 `fubon.go` `uniffiCheckChecksums` 逐一相同。函數皆為 `uint16_t <name>()` 無參數。

| 函數 | 期望值 |
|---|---|
| `uniffi_fubon_checksum_method_accounting_bank_remain` | 65068 |
| `uniffi_fubon_checksum_method_accounting_inventories` | 45452 |
| `uniffi_fubon_checksum_method_accounting_maintenance` | 27982 |
| `uniffi_fubon_checksum_method_accounting_query_settlement` | 47446 |
| `uniffi_fubon_checksum_method_accounting_realized_gains_and_loses` | 34785 |
| `uniffi_fubon_checksum_method_accounting_realized_gains_and_loses_summary` | 7232 |
| `uniffi_fubon_checksum_method_accounting_unrealized_gains_and_loses` | 34150 |
| `uniffi_fubon_checksum_method_fuboncore_apikey_dma_login` | 39838 |
| `uniffi_fubon_checksum_method_fuboncore_apikey_login` | 34941 |
| `uniffi_fubon_checksum_method_fuboncore_dma_login` | 24617 |
| `uniffi_fubon_checksum_method_fuboncore_exchange_realtime_token` | 59280 |
| `uniffi_fubon_checksum_method_fuboncore_get_ref` | 19643 |
| `uniffi_fubon_checksum_method_fuboncore_inner_register_callback` | 63289 |
| `uniffi_fubon_checksum_method_fuboncore_login` | 14967 |
| `uniffi_fubon_checksum_method_fuboncore_logout` | 55792 |
| `uniffi_fubon_checksum_method_fuboncore_realtime_ws_url` | 8569 |
| `uniffi_fubon_checksum_method_fuboncore_recover_event_data` | 21208 |
| `uniffi_fubon_checksum_method_fuglerealtime_fubon_ws_url` | 56118 |
| `uniffi_fubon_checksum_method_fuglerealtime_realtime_rest_url` | 17171 |
| `uniffi_fubon_checksum_method_fuglerealtime_realtime_ws_normal_url` | 50269 |
| `uniffi_fubon_checksum_method_fuglerealtime_realtime_ws_speed_url` | 26902 |
| `uniffi_fubon_checksum_method_futoptaccounting_close_position_record` | 24974 |
| `uniffi_fubon_checksum_method_futoptaccounting_query_hybrid_position` | 64541 |
| `uniffi_fubon_checksum_method_futoptaccounting_query_margin_equity` | 54826 |
| `uniffi_fubon_checksum_method_futoptaccounting_query_single_position` | 24666 |
| `uniffi_fubon_checksum_method_futoptfunctions_batch_cancel_order` | 30541 |
| `uniffi_fubon_checksum_method_futoptfunctions_batch_modify_lot` | 11806 |
| `uniffi_fubon_checksum_method_futoptfunctions_batch_modify_price` | 30226 |
| `uniffi_fubon_checksum_method_futoptfunctions_batch_order_detail` | 55565 |
| `uniffi_fubon_checksum_method_futoptfunctions_batch_order_lists` | 19974 |
| `uniffi_fubon_checksum_method_futoptfunctions_batch_place_order` | 35670 |
| `uniffi_fubon_checksum_method_futoptfunctions_cancel_condition_orders` | 36780 |
| `uniffi_fubon_checksum_method_futoptfunctions_cancel_order` | 64838 |
| `uniffi_fubon_checksum_method_futoptfunctions_convert_symbol` | 13974 |
| `uniffi_fubon_checksum_method_futoptfunctions_filled_history` | 41140 |
| `uniffi_fubon_checksum_method_futoptfunctions_get_condition_history` | 38576 |
| `uniffi_fubon_checksum_method_futoptfunctions_get_condition_order` | 44065 |
| `uniffi_fubon_checksum_method_futoptfunctions_get_condition_order_by_id` | 36085 |
| `uniffi_fubon_checksum_method_futoptfunctions_get_order_results` | 58690 |
| `uniffi_fubon_checksum_method_futoptfunctions_get_order_results_detail` | 22899 |
| `uniffi_fubon_checksum_method_futoptfunctions_get_time_slice_order` | 51347 |
| `uniffi_fubon_checksum_method_futoptfunctions_get_trail_history` | 53379 |
| `uniffi_fubon_checksum_method_futoptfunctions_get_trail_order` | 42451 |
| `uniffi_fubon_checksum_method_futoptfunctions_make_modify_lot_obj` | 7302 |
| `uniffi_fubon_checksum_method_futoptfunctions_make_modify_price_obj` | 12140 |
| `uniffi_fubon_checksum_method_futoptfunctions_modify_lot` | 53477 |
| `uniffi_fubon_checksum_method_futoptfunctions_modify_price` | 13316 |
| `uniffi_fubon_checksum_method_futoptfunctions_multi_condition` | 34397 |
| `uniffi_fubon_checksum_method_futoptfunctions_order_history` | 36350 |
| `uniffi_fubon_checksum_method_futoptfunctions_place_order` | 10722 |
| `uniffi_fubon_checksum_method_futoptfunctions_query_estimate_margin` | 23597 |
| `uniffi_fubon_checksum_method_futoptfunctions_single_condition` | 51549 |
| `uniffi_fubon_checksum_method_futoptfunctions_time_slice_order` | 12248 |
| `uniffi_fubon_checksum_method_futoptfunctions_trail_profit` | 51675 |
| `uniffi_fubon_checksum_method_stockfunctions_batch_cancel_order` | 61059 |
| `uniffi_fubon_checksum_method_stockfunctions_batch_modify_price` | 57915 |
| `uniffi_fubon_checksum_method_stockfunctions_batch_modify_quantity` | 41675 |
| `uniffi_fubon_checksum_method_stockfunctions_batch_order_detail` | 46697 |
| `uniffi_fubon_checksum_method_stockfunctions_batch_order_lists` | 43387 |
| `uniffi_fubon_checksum_method_stockfunctions_batch_place_order` | 35116 |
| `uniffi_fubon_checksum_method_stockfunctions_cancel_condition_orders` | 21931 |
| `uniffi_fubon_checksum_method_stockfunctions_cancel_order` | 1548 |
| `uniffi_fubon_checksum_method_stockfunctions_daytrade_and_stock_info` | 37741 |
| `uniffi_fubon_checksum_method_stockfunctions_filled_history` | 12455 |
| `uniffi_fubon_checksum_method_stockfunctions_get_condition_daytrade_by_id` | 9812 |
| `uniffi_fubon_checksum_method_stockfunctions_get_condition_history` | 29553 |
| `uniffi_fubon_checksum_method_stockfunctions_get_condition_order` | 12777 |
| `uniffi_fubon_checksum_method_stockfunctions_get_condition_order_by_id` | 33222 |
| `uniffi_fubon_checksum_method_stockfunctions_get_order_results` | 36817 |
| `uniffi_fubon_checksum_method_stockfunctions_get_order_results_detail` | 47248 |
| `uniffi_fubon_checksum_method_stockfunctions_get_time_slice_order` | 17271 |
| `uniffi_fubon_checksum_method_stockfunctions_get_trail_history` | 59895 |
| `uniffi_fubon_checksum_method_stockfunctions_get_trail_order` | 20014 |
| `uniffi_fubon_checksum_method_stockfunctions_make_modify_price_obj` | 38562 |
| `uniffi_fubon_checksum_method_stockfunctions_make_modify_quantity_obj` | 45756 |
| `uniffi_fubon_checksum_method_stockfunctions_margin_quota` | 15955 |
| `uniffi_fubon_checksum_method_stockfunctions_modify_price` | 35503 |
| `uniffi_fubon_checksum_method_stockfunctions_modify_quantity` | 26108 |
| `uniffi_fubon_checksum_method_stockfunctions_multi_condition` | 1755 |
| `uniffi_fubon_checksum_method_stockfunctions_multi_condition_day_trade` | 31792 |
| `uniffi_fubon_checksum_method_stockfunctions_multi_condition_stop` | 27256 |
| `uniffi_fubon_checksum_method_stockfunctions_order_history` | 62589 |
| `uniffi_fubon_checksum_method_stockfunctions_place_order` | 56590 |
| `uniffi_fubon_checksum_method_stockfunctions_query_reserved_stocks` | 33207 |
| `uniffi_fubon_checksum_method_stockfunctions_query_reserves` | 38415 |
| `uniffi_fubon_checksum_method_stockfunctions_query_symbol_quote` | 44790 |
| `uniffi_fubon_checksum_method_stockfunctions_query_symbol_snapshot` | 45589 |
| `uniffi_fubon_checksum_method_stockfunctions_query_transfer_inventory` | 27551 |
| `uniffi_fubon_checksum_method_stockfunctions_query_transfers` | 29377 |
| `uniffi_fubon_checksum_method_stockfunctions_reserve_cash` | 36601 |
| `uniffi_fubon_checksum_method_stockfunctions_reserve_stock` | 18258 |
| `uniffi_fubon_checksum_method_stockfunctions_single_condition` | 58686 |
| `uniffi_fubon_checksum_method_stockfunctions_single_condition_day_trade` | 10847 |
| `uniffi_fubon_checksum_method_stockfunctions_single_condition_stop` | 23823 |
| `uniffi_fubon_checksum_method_stockfunctions_time_slice_order` | 31205 |
| `uniffi_fubon_checksum_method_stockfunctions_trail_profit` | 60015 |
| `uniffi_fubon_checksum_method_stockfunctions_transfer_stock` | 40102 |
| `uniffi_fubon_checksum_constructor_fuboncore_new` | 18384 |
| `uniffi_fubon_checksum_constructor_fuglerealtime_new` | 14978 |
| `uniffi_fubon_checksum_method_callback_on_order` | 25725 |
| `uniffi_fubon_checksum_method_callback_on_order_changed` | 4323 |
| `uniffi_fubon_checksum_method_callback_on_filled` | 3870 |
| `uniffi_fubon_checksum_method_callback_on_futopt_order` | 58307 |
| `uniffi_fubon_checksum_method_callback_on_futopt_order_changed` | 15230 |
| `uniffi_fubon_checksum_method_callback_on_futopt_filled` | 15244 |
| `uniffi_fubon_checksum_method_callback_on_event` | 55482 |

## 附錄 B：Enum variant 與 discriminant（25 個）

來源：`fubon.hpp` 各 `enum class X: int32_t` 宣告。Wire 編碼一律 i32 BE discriminant。

| Enum | Variants（名稱=discriminant） |
|---|---|
| `TradingType` | REFERENCE=1, INDEX=2, SCHEDULED=3 |
| `FutOptConditionMarketType` | FUTURE=1, OPTION=2, FUTURE_NIGHT=3, OPTION_NIGHT=4 |
| `ConditionMarketType` | COMMON=1, FIXING=2, ODD=3, INTRADAY_ODD=4 |
| `FutOptPriceType` | LIMIT=1, MARKET=2, RANGE_MARKET=3, REFERENCE=4, UN_SUPPORTED=5, UN_DEFINED=6 |
| `BsAction` | BUY=1, SELL=2, UN_SUPPORTED=3, UN_DEFINED=4 |
| `FutOptMarketType` | FUTURE=1, OPTION=2, FUTURE_NIGHT=3, OPTION_NIGHT=4, UN_SUPPORTED=5, UN_DEFINED=6 |
| `Market` | TAIEX=1, TAISDAQ=2, TAIEMG=3, UNSUPPORTED=4 |
| `TimeInForce` | ROD=1, FOK=2, IOC=3, UN_SUPPORTED=4, UN_DEFINED=5 |
| `PriceType` | LIMIT=1, MARKET=2, LIMIT_UP=3, LIMIT_DOWN=4, REFERENCE=5, UN_SUPPORTED=6, UN_DEFINED=7 |
| `TriggerContent` | BID_PRICE=1, ASK_PRICE=2, MATCHED_PRICE=3, TOTAL_QUANTITY=4, TIME=5, TOTAL_VALUE=6 |
| `FutOptConditionOrderType` | NEW=1, CLOSE=2 |
| `TimeSliceOrderType` | TYPE1=1, TYPE2=2, TYPE3=3, TYPE4=4, TYPE5=5, TYPE6=6, TYPE7=7 |
| `Operator` | GREATER_THAN_OR_EQUAL=1, LESS_THAN_OR_EQUAL=2, GREATER_THAN=3, LESS_THAN=4 |
| `MarketType` | COMMON=1, FIXING=2, ODD=3, INTRADAY_ODD=4, EMG=5, EMG_ODD=6, UN_SUPPORTED=7, UN_DEFINED=8 |
| `FutOptOrderType` | NEW=1, CLOSE=2, AUTO=3, FDAY_TRADE=4, UN_SUPPORTED=5, UN_DEFINED=6 |
| `ConditionPriceType` | LIMIT=1, MARKET=2, BID_PRICE=3, ASK_PRICE=4, MATCHED_PRICE=5, LIMIT_UP=6, LIMIT_DOWN=7, REFERENCE=8 |
| `Direction` | UP=1, DOWN=2 |
| `OrderType` | STOCK=1, MARGIN=2, SHORT=3, SBL=4, DAY_TRADE=5, UN_SUPPORTED=6, UN_DEFINED=7 |
| `ConditionOrderType` | STOCK=1, MARGIN=2, SHORT=3, DAY_TRADE=4 |
| `FutOptConditionPriceType` | LIMIT=1, MARKET=2, BID_PRICE=3, ASK_PRICE=4, MATCHED_PRICE=5, LIMIT_UP=6, LIMIT_DOWN=7, REFERENCE=8, RANGE_MARKET=9 |
| `CallPut` | CALL=1, PUT=2, UN_SUPPORTED=3, UN_DEFINED=4 |
| `StopSign` | FULL=1, PARTIAL=2, UNTIL_END=3 |
| `ConditionStatus` | TYPE1=1, TYPE2=2, TYPE3=3, TYPE4=4, TYPE5=5, TYPE6=6, TYPE7=7, TYPE8=8, TYPE9=9, TYPE10=10, TYPE11=11 |
| `HistoryStatus` | TYPE1=1, TYPE2=2, TYPE3=3, TYPE4=4, TYPE5=5, TYPE6=6 |
| `StockType` | STOCK=1, COVERT_BOND=2, ETF_AND_ETN=3 |

## 附錄 C：推測項目清單（生成碼無法直接確認）

1. C ABI struct 尺寸/padding（RustBuffer 24、ForeignBytes 16、RustCallStatus 32 bytes，64-bit）。
2. `rustbuffer_alloc(size)` 回傳 buffer 的 `len == capacity == size`。
3. 參數 buffer 所有權移交 Rust 端並由其釋放；錯誤路徑（code!=0）回傳 buffer 為零值、不需 free。
4. 物件 handle 為 `Arc<T>` raw pointer；method 消費傳入的 clone handle（drop Arc），故呼叫後不可 free clone、不可傳原始 handle。
5. 物件入 buffer 的 8-byte 指標假設 64-bit 平台。
6. code=0 時 error_buf 為零值/空；code=2 時 error_buf 為 panic 訊息原始字串（格式由生成碼 lift 方式確認，內容來源為推測）。
7. Callback `uniffi_out_return` 為 null/dummy；`out_status` 由 Rust 端預先清零；vtable 被 Rust 端複製或保留指標（故須 static 存活）；重複 init vtable / 重複註冊 callback 時舊 handle 的清理時機；`uniffi_free` 的呼叫時機保證。
8. 未使用基本型別（i8/i16/u8/u16/u32/f32）若出現時的編碼（依 Go helper 推測）。
9. Invalid UTF-8 字串傳入 Rust 端的行為（推測 panic → code=2）。
10. FubonError message 字串的內容格式（推測為 Rust `Display` 輸出）。
11. 零值 RustBuffer（data=null,len=0）作為空 string 參數被 Rust 端接受（Go 生成碼如此產生，推測可通）。

# fubon-neo（Rust 版富邦 Neo SDK）

富邦新一代 API（Fubon Neo API）v2.5.0 的 Rust package。Rust 直呼官方
`libfubon` 原生庫的 UniFFI scaffolding，函數與型別與官方 C# / C++ / Go 版
1:1 對齊；行情層（Fugle marketdata REST / WebSocket）比照 C# 版包裝完整實現。

- Core：97 個方法（FubonCore 10、StockFunctions 43、Accounting 7、
  FutOptFunctions 29、FutOptAccounting 4、FugleRealtime 4）、2 constructor、
  96 record、25 enum、27 種 `FubonError`、7 個 callback 事件
- 行情：REST 32 個 endpoint、WebSocket stock/futopt 訂閱、query models
- 輸入輸出經 C# 版同輸入對照驗證（見 `tools/csharp-parity/`、`docs/api-parity.md`）

> **非官方專案**：本專案為社群自行開發的 Rust 綁定，與富邦證券無隸屬、
> 合作或背書關係；富邦證券不對本專案提供支援。對應官方版本為
> **Fubon Neo API v2.5.0**（crate 版本號與官方 SDK 版號對齊，原生庫與
> 綁定規格皆取自該版官方套件）。官方文件與下載：
> https://www.fbs.com.tw/TradeAPI/docs/download/download-sdk
>
> **平台驗證狀態**：目前僅 **Linux x86_64** 實際執行驗證（`cargo test`
> 與 C# 版同輸入比對）；macOS（x86_64 / aarch64）、Windows（x86_64 / x86）、
> Linux aarch64 的原生庫已隨附但**未在該平台實際跑過**（Windows x86 僅做
> 連結測試）。真實帳號登入、下單與行情連線亦未驗證，詳見
> 「已知限制與未驗證事項」。使用前請自行在測試環境驗證，交易風險自負。

## 安裝

本 package 未發布 crates.io。注意：本 repo 使用 Git SHA-256 object
format，cargo 內建的 git 抓取（libgit2）尚不支援，**不能直接用
`git = "..."` 相依**（會報 `unknown remote object format 'sha256'`）。
請先 clone（需支援 SHA-256 repo 的 git 版本）再以路徑相依：

```bash
git clone https://github.com/KazumiLine/fubon-neo-rs
```

```toml
[dependencies]
fubon-neo = { path = "../fubon-neo-rs" }
# 只要 core、不要行情層：
# fubon-neo = { path = "../fubon-neo-rs", default-features = false }
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
```

`build.rs` 依 target 自動選 `vendor/<rid>/` 原生庫、連結、設定 rpath
（Linux `$ORIGIN`、macOS `@loader_path`）並複製到產出目錄旁，
`cargo test` 與下游 binary 可直接執行。可用環境變數覆寫：
`FUBON_NEO_LIB_DIR`（自備原生庫目錄）、`FUBON_NEO_NO_COPY=1`（不複製）。

## 平台矩陣

| 平台 | target | 原生庫 | 實跑驗證 | 備註 |
|---|---|---|---|---|
| Linux x86_64 | `x86_64-unknown-linux-gnu` | `vendor/linux-x64/libfubon.so` | ✅ 已驗證 | glibc ≥ 2.28；無 musl 版 |
| Linux aarch64 | `aarch64-unknown-linux-gnu` | `vendor/linux-arm64/libfubon.so` | 未實跑 | 同上 |
| macOS x86_64 | `x86_64-apple-darwin` | `vendor/osx-x64/libfubon.dylib` | 未實跑 | |
| macOS aarch64 | `aarch64-apple-darwin` | `vendor/osx-arm64/libfubon.dylib` | 未實跑 | |
| Windows x86_64 | `x86_64-pc-windows-msvc` | `vendor/win-x64/fubon.dll` + `fubon.lib` | 未實跑 | DLL 複製到 exe 旁 |
| Windows x86 | `i686-pc-windows-msvc` | `vendor/win-x86/fubon.dll` + `fubon.lib` | 僅連結測試 | import lib 由 DLL 匯出表自行產生（官方未提供），見 `vendor/PROVENANCE.md` |

其他 target 在 build 時給出明確錯誤訊息。未實跑平台歡迎回報測試結果。

## 使用範例

### 登入與查詢

```rust
use fubon_neo::FubonSDK;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // 建構時即連線；測試環境用 FubonSDK::with_url("wss://...") 指定主機
    let sdk = FubonSDK::new()?;
    let login = sdk.login("身分證字號", "登入密碼", "憑證路徑.pfx", Some("憑證密碼"))?;
    if login.is_success {
        let account = &login.data.as_ref().unwrap()[0];
        let inventories = sdk.accounting.inventories(account)?;
        println!("{inventories:?}");
    }
    sdk.logout()?;
    Ok(())
}
```

### 下單與 callback

```rust
use fubon_neo::*;

// 事件：對齊 C# OnOrder 等欄位，或實作 Callback trait 後 register_callback
sdk.set_on_order(|err, data| println!("order err={err:?} {data:?}"))?;
sdk.set_on_event(|code, data| println!("event {code}: {data}"))?;

let order = Order {
    buy_sell: BsAction::Buy,
    symbol: "2330".to_string(),
    price: Some("1000".to_string()),
    quantity: 1000,
    market_type: MarketType::Common,
    price_type: PriceType::Limit,
    time_in_force: TimeInForce::Rod,
    order_type: OrderType::Stock,
    user_def: None,
};
let result = sdk.stock.place_order(account, &order)?;
```

### 行情（REST + WebSocket）

```rust
use fubon_neo::marketdata::query::stock::*;
use fubon_neo::marketdata::*;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut sdk = fubon_neo::FubonSDK::new()?;
    // ... 登入後
    sdk.init_realtime(Mode::Speed, None, None)?;
    let md = sdk.market_data.as_ref().unwrap();

    // REST：回傳原始回應（對齊 C# HttpResponseMessage）
    let resp = md.rest_client.stock.intraday.quote("2330", None).await?;
    println!("{}", resp.text());

    // WebSocket：訊息為原始 String（對齊 C# OnMessage）
    let stock = &md.websocket_client.stock;
    stock.set_on_message(|msg| println!("{msg}"));
    stock.set_on_disconnected(|reason| println!("disconnected: {reason}"));
    stock.connect().await?;
    stock.subscribe(StockChannel::Trades, &["2330"]).await?;
    Ok(())
}
```

## 與 C# 版對照

| C# | Rust |
|---|---|
| `new FubonSDK()` / `(url)` / `(pong, missed, url)` | `FubonSDK::new()` / `with_url(url)` / `with_config(pong, missed, url)` |
| `sdk.Stock` / `Accounting` / `FutOpt` / `FutOptAccounting` | `sdk.stock` / `accounting` / `futopt` / `futopt_accounting` |
| `Login` / `DmaLogin` / `ApikeyLogin` / `ApikeyDmaLogin` / `Logout` | `login` / `dma_login` / `apikey_login` / `apikey_dma_login` / `logout` |
| `RegisterCallback(Callback)` | `register_callback(Arc<dyn Callback>)` |
| `OnOrder` 等 Action 欄位 | `set_on_order(...)` 等 setter（err 為 `Option<String>`） |
| 例外 `FubonException.*` | `Err(FubonError::*)`（variant 名對齊；Go 版回傳 error 同理） |
| `InitRealtime(mode, versions, baseUrl)` | `init_realtime(mode, versions, base_url)`；無參數形式為 `init_realtime_default()` |
| `sdk.MarketData.WebSocketClient.Stock` | `sdk.market_data.websocket_client.stock` |
| `Connect(timeout, enablePingPong)` / `Disconnect(msg)` / `Ping(msg)` | `connect_with(timeout_ms, enable_ping_pong)` / `disconnect_with(msg)` / `ping(msg)`（另有預設值版 `connect()` / `disconnect()`） |
| `Subscribe(channel, symbols)` / `(channel, symbol)` / `(channel, params)` | `subscribe` / `subscribe_one` / `subscribe_params` |
| `Unsubscribe(ids)` / `(id)` / `(params)` | `unsubscribe` / `unsubscribe_one` / `unsubscribe_params` |
| `OnMessage` / `OnDisconnected` 等事件欄位 | `set_on_message` / `set_on_disconnected` / `set_on_connected` / `set_on_close` / `set_on_error` / `set_on_exception`；另可 `subscribe_messages()` 取 mpsc channel |
| `MarketData.RestClient.Stock.Intraday.Quote(...)` 回 `Task<HttpResponseMessage>` | `market_data.rest_client.stock.intraday.quote(...)` 回 `async RestResponse { status, headers, body }`，`text()` 對齊 `Content.ReadAsStringAsync` |
| QueryModels `ToQueryString(uri)` | `QueryModel::to_query_string()` / `to_query_string_with_uri(uri)` |

逐項對照與完成狀態見 `docs/api-parity.md`；序列化格式見 `docs/codec-format.md`。

## 設計說明

- **錯誤模型**：方法回 `Result<T, FubonError>`。注意官方三層錯誤：
  `FubonError`（呼叫層）之外，多數回應 record 有 `is_success / message`
  （業務層），callback 另有 `err: Option<String>`。
- **async/sync**：core 方法同步（對齊 C# 同步 API）；行情 REST/WS 為 async
  （對齊 C# `Task`）。REST 傳輸用 ureq（同步 + rustls，免 OpenSSL 系統相依）
  以 `spawn_blocking` 包裝；WebSocket 用 tokio-tungstenite。
  行情層以 cargo feature `marketdata`（預設開）隔離，core-only 使用者可關閉。
- **Send/Sync**：物件 wrapper 為 `Send + Sync`（core 以 Arc handle +
  內部同步管理）；callback trait 要求 `Send + Sync`。
- **生成碼**：`src/generated/` 由 `codegen/generate.py` 從官方 C++ UniFFI
  綁定產生並 checked-in，勿手改（見 `codegen/README.md`）。

## 已知限制與未驗證事項

- **未以真實帳號驗證**：登入、下單、callback 事件觸發、真實 token 行情連線
  均未實測（開發過程禁止登入/連交易主機）。已驗證的是純函數 I/O 與 C# 一致、
  codec golden bytes、checksum/contract、REST 請求形狀（C# 攔截比對）、
  本機 mock REST/WS 協定。首次正式使用請先在測試環境驗證。
- 期貨/選擇權在 C++/Go 官方支援範圍外，但 v2.5.0 原生庫與綁定實際包含
  完整期貨函數（本 package 全數實現）；官方支援承諾以富邦文件為準。
- Linux 無 musl 版（glibc ≥ 2.28，Alpine/靜態編譯不可用）；
  Windows x86 的 import lib 為自行產生（已做 i686 連結測試，未在真實
  Windows 上執行）。
- WebSocket subscribe/auth/ping 的確切 wire JSON 未與正式主機比對
  （依 C# IL 字串常數與官方 Python/JS 版協定實現，本機 mock 驗證）。
- `FubonSDK::new()` / `with_url()` 的 pong/missed 傳 null 由 core 選預設
  （C# IL 證實；core 預設值本身未直接驗證）。

## 原生庫來源與授權

`vendor/` 原生庫取自官方 C# SDK v2.5.0 套件（win-x64 `fubon.lib` 取自官方
C++ 套件，win-x86 `fubon.lib` 由 DLL 匯出表自行產生），
SHA-256 見 `vendor/SHA256SUMS`，出處見 `vendor/PROVENANCE.md`。
官方套件未附 LICENSE 檔；`vendor/` 內原生庫的權利屬於富邦證券，
本專案僅為互通性目的隨附。**再散布或用於產品（含多用戶服務內嵌）前，
請自行向富邦證券確認授權範圍**；本專案的 Rust 程式碼與文件不主張
對原生庫的任何權利。

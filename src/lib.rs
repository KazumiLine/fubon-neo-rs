//! 富邦新一代 API（Fubon Neo API）Rust SDK v2.5.0。
//!
//! Rust 直呼官方 `libfubon` 原生庫的 UniFFI scaffolding，函數與型別
//! 與官方 C# / C++ / Go 版 1:1 對齊（97 個 core 方法、2 constructor、
//! callback），另含 C# 版包裝的行情層（`marketdata` feature，預設開）：
//! Fugle marketdata REST / WebSocket 用戶端。
//!
//! # 快速開始
//!
//! ```no_run
//! use fubon_neo::FubonSDK;
//!
//! let sdk = FubonSDK::new().unwrap();
//! let login = sdk
//!     .login("身分證字號", "登入密碼", "憑證路徑.pfx", Some("憑證密碼"))
//!     .unwrap();
//! if login.is_success {
//!     let account = &login.data.as_ref().unwrap()[0];
//!     let inventories = sdk.accounting.inventories(account).unwrap();
//!     println!("{inventories:?}");
//! }
//! sdk.logout().unwrap();
//! ```
//!
//! # 錯誤模型
//!
//! 方法回傳 `Result<T, FubonError>`：C# 版以例外拋出的官方錯誤、
//! Go 版以 `(T, *FubonError)` 回傳的錯誤，在 Rust 版即 `Err(FubonError::*)`。
//! 注意官方三層錯誤：`FubonError`（呼叫層）之外，多數回應 record 還有
//! `is_success / message`（業務層），callback 另有 `err: Option<String>`。
//!
//! # 平台
//!
//! 原生庫支援 linux x86_64/aarch64（glibc）、macos x86_64/aarch64、
//! windows x86_64/x86，見 README 平台矩陣與 `vendor/PROVENANCE.md`。

pub mod codec;
mod error;
pub mod ffi;
pub mod generated;

#[cfg(feature = "marketdata")]
pub mod marketdata;

pub use generated::objects::{
    Accounting, Callback, FubonCore, FugleRealtime, FutOptAccounting, FutOptFunctions,
    StockFunctions,
};
pub use generated::types::FubonError;
pub use generated::types::*;

use std::sync::{Arc, Mutex};

/// 高階封裝，對齊 C# 版 `FubonSDK` 表面：
/// `stock` / `accounting` / `futopt` / `futopt_accounting` 欄位、
/// 登入/登出/註冊 callback 方法，及行情層 `init_realtime` / `market_data`。
pub struct FubonSDK {
    core: FubonCore,
    handlers: Arc<Mutex<CallbackHandlers>>,
    handlers_registered: Mutex<bool>,
    pub stock: StockFunctions,
    pub accounting: Accounting,
    pub futopt: FutOptFunctions,
    pub futopt_accounting: FutOptAccounting,
    /// 行情用戶端；`init_realtime` 成功後才有值（對齊 C# `MarketData` 欄位）。
    #[cfg(feature = "marketdata")]
    pub market_data: Option<marketdata::MarketData>,
}

impl FubonSDK {
    /// 預設建構（對齊 C# `FubonSDK()`）：pong/missed 傳 null 由 core 選預設、
    /// 預設主機。注意建構時即連線（官方 Go smoke test 證實），
    /// 測試環境請用 `with_url` / `with_config` 指定測試主機。
    pub fn new() -> Result<Self, FubonError> {
        Self::build(None, None, None)
    }

    /// 指定主機建構（對齊 C# `FubonSDK(string url)`）。
    pub fn with_url(url: &str) -> Result<Self, FubonError> {
        Self::build(None, None, Some(url))
    }

    /// 自訂連線參數建構（對齊 C# `FubonSDK(ulong, long, string)`）。
    pub fn with_config(
        pong_interval: u64,
        missed_count: i64,
        url: &str,
    ) -> Result<Self, FubonError> {
        Self::build(Some(pong_interval), Some(missed_count), Some(url))
    }

    fn build(
        pong_interval: Option<u64>,
        missed_count: Option<i64>,
        url: Option<&str>,
    ) -> Result<Self, FubonError> {
        let core = FubonCore::new(pong_interval, missed_count, url)?;
        let refs = core.get_ref()?;
        let handlers = Arc::new(Mutex::new(CallbackHandlers::default()));
        // 對齊 C#：建構子即註冊內部 adapter，轉發到 On* 欄位
        core.inner_register_callback(Arc::new(HandlerAdapter {
            handlers: Arc::clone(&handlers),
        }))?;
        Ok(Self {
            core,
            handlers,
            handlers_registered: Mutex::new(true),
            stock: refs.stock,
            accounting: refs.accounting,
            futopt: refs.futopt,
            futopt_accounting: refs.futopt_accounting,
            #[cfg(feature = "marketdata")]
            market_data: None,
        })
    }

    /// 底層 core（`exchange_realtime_token`、`realtime_ws_url` 等方法在此）。
    pub fn core(&self) -> &FubonCore {
        &self.core
    }

    /// 憑證登入（對齊 C# `Login`）。
    pub fn login(
        &self,
        personal_id: &str,
        password: &str,
        cert_path: &str,
        cert_pass: Option<&str>,
    ) -> Result<LoginResponse, FubonError> {
        self.core.login(personal_id, password, cert_path, cert_pass)
    }

    /// DMA 登入（對齊 C# `DmaLogin`）。
    pub fn dma_login(
        &self,
        personal_id: &str,
        password: &str,
    ) -> Result<LoginResponse, FubonError> {
        self.core.dma_login(personal_id, password)
    }

    /// API Key 登入（對齊 C# `ApikeyLogin`）。
    pub fn apikey_login(
        &self,
        personal_id: &str,
        api_key: &str,
        cert_path: &str,
        cert_pass: Option<&str>,
    ) -> Result<LoginResponse, FubonError> {
        self.core
            .apikey_login(personal_id, api_key, cert_path, cert_pass)
    }

    /// API Key DMA 登入（對齊 C# `ApikeyDmaLogin`）。
    pub fn apikey_dma_login(
        &self,
        personal_id: &str,
        api_key: &str,
    ) -> Result<LoginResponse, FubonError> {
        self.core.apikey_dma_login(personal_id, api_key)
    }

    /// 登出（對齊 C# `Logout`）。
    pub fn logout(&self) -> Result<bool, FubonError> {
        self.core.logout()
    }

    /// 註冊事件 callback（對齊 C# `RegisterCallback`）。
    pub fn register_callback(&self, callback: Arc<dyn Callback>) -> Result<(), FubonError> {
        // 對齊 C#：不重新向 core 註冊，而是疊加到 On* 欄位一併觸發
        self.handlers.lock().unwrap().extra.push(callback);
        Ok(())
    }

    fn ensure_handlers_registered(&self) -> Result<(), FubonError> {
        let mut registered = self.handlers_registered.lock().unwrap();
        if !*registered {
            self.core.inner_register_callback(Arc::new(HandlerAdapter {
                handlers: Arc::clone(&self.handlers),
            }))?;
            *registered = true;
        }
        Ok(())
    }

    /// 對齊 C# `OnOrder` 欄位（err 為 None 表示無錯誤）。
    pub fn set_on_order<F: Fn(Option<String>, OrderResult) + Send + Sync + 'static>(
        &self,
        f: F,
    ) -> Result<(), FubonError> {
        self.handlers.lock().unwrap().on_order = Some(Arc::new(f));
        self.ensure_handlers_registered()
    }

    /// 對齊 C# `OnOrderChanged` 欄位（err 為 None 表示無錯誤）。
    pub fn set_on_order_changed<F: Fn(Option<String>, OrderResult) + Send + Sync + 'static>(
        &self,
        f: F,
    ) -> Result<(), FubonError> {
        self.handlers.lock().unwrap().on_order_changed = Some(Arc::new(f));
        self.ensure_handlers_registered()
    }

    /// 對齊 C# `OnFilled` 欄位（err 為 None 表示無錯誤）。
    pub fn set_on_filled<F: Fn(Option<String>, FilledData) + Send + Sync + 'static>(
        &self,
        f: F,
    ) -> Result<(), FubonError> {
        self.handlers.lock().unwrap().on_filled = Some(Arc::new(f));
        self.ensure_handlers_registered()
    }

    /// 對齊 C# `OnFutoptOrder` 欄位（err 為 None 表示無錯誤）。
    pub fn set_on_futopt_order<F: Fn(Option<String>, FutOptOrderResult) + Send + Sync + 'static>(
        &self,
        f: F,
    ) -> Result<(), FubonError> {
        self.handlers.lock().unwrap().on_futopt_order = Some(Arc::new(f));
        self.ensure_handlers_registered()
    }

    /// 對齊 C# `OnFutoptOrderChanged` 欄位（err 為 None 表示無錯誤）。
    pub fn set_on_futopt_order_changed<
        F: Fn(Option<String>, FutOptOrderResult) + Send + Sync + 'static,
    >(
        &self,
        f: F,
    ) -> Result<(), FubonError> {
        self.handlers.lock().unwrap().on_futopt_order_changed = Some(Arc::new(f));
        self.ensure_handlers_registered()
    }

    /// 對齊 C# `OnFutoptFilled` 欄位（err 為 None 表示無錯誤）。
    pub fn set_on_futopt_filled<F: Fn(Option<String>, FutOptFilledData) + Send + Sync + 'static>(
        &self,
        f: F,
    ) -> Result<(), FubonError> {
        self.handlers.lock().unwrap().on_futopt_filled = Some(Arc::new(f));
        self.ensure_handlers_registered()
    }

    /// 對齊 C# `OnEvent` 欄位。
    pub fn set_on_event<F: Fn(String, String) + Send + Sync + 'static>(
        &self,
        f: F,
    ) -> Result<(), FubonError> {
        self.handlers.lock().unwrap().on_event = Some(Arc::new(f));
        self.ensure_handlers_registered()
    }
}

impl std::fmt::Debug for FubonSDK {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FubonSDK").finish_non_exhaustive()
    }
}

type Handler<T> = Option<Arc<dyn Fn(Option<String>, T) + Send + Sync>>;

#[derive(Default)]
struct CallbackHandlers {
    on_order: Handler<OrderResult>,
    on_order_changed: Handler<OrderResult>,
    on_filled: Handler<FilledData>,
    on_futopt_order: Handler<FutOptOrderResult>,
    on_futopt_order_changed: Handler<FutOptOrderResult>,
    on_futopt_filled: Handler<FutOptFilledData>,
    on_event: Option<Arc<dyn Fn(String, String) + Send + Sync>>,
    extra: Vec<Arc<dyn Callback>>,
}

struct HandlerAdapter {
    handlers: Arc<Mutex<CallbackHandlers>>,
}

macro_rules! forward {
    ($name:ident, $ty:ty) => {
        fn $name(&self, err: Option<String>, data: $ty) {
            let (handler, extra) = {
                let guard = self.handlers.lock().unwrap();
                (guard.$name.clone(), guard.extra.clone())
            };
            if let Some(f) = handler {
                f(err.clone(), data.clone());
            }
            for cb in extra {
                cb.$name(err.clone(), data.clone());
            }
        }
    };
}

impl Callback for HandlerAdapter {
    forward!(on_order, OrderResult);
    forward!(on_order_changed, OrderResult);
    forward!(on_filled, FilledData);
    forward!(on_futopt_order, FutOptOrderResult);
    forward!(on_futopt_order_changed, FutOptOrderResult);
    forward!(on_futopt_filled, FutOptFilledData);
    fn on_event(&self, code: String, data: String) {
        let (handler, extra) = {
            let guard = self.handlers.lock().unwrap();
            (guard.on_event.clone(), guard.extra.clone())
        };
        if let Some(f) = handler {
            f(code.clone(), data.clone());
        }
        for cb in extra {
            cb.on_event(code.clone(), data.clone());
        }
    }
}

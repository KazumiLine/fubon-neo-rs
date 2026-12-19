//! 行情層：對齊 C# 版包裝的 Fugle marketdata 用戶端。
//!
//! 結構對齊 C#：`MarketData { websocket_client: { stock, future_option },
//! rest_client: { stock, future_option } }`，由
//! [`FubonSDK::init_realtime`](crate::FubonSDK::init_realtime) 建立。
//!
//! - REST 方法為 `async fn`（對齊 C# `Task<HttpResponseMessage>`），
//!   回傳原始回應 [`RestResponse`]（status + headers + body），不做 DTO 轉換。
//! - WebSocket 訊息保持原始 `String`（對齊 C# `OnMessage(string)`），
//!   以 callback 註冊（`set_on_message` / `set_on_disconnected`，
//!   對齊 C# 事件）為主，另提供 mpsc channel 訂閱。

pub mod query;
pub mod rest;
pub mod websocket;

pub use rest::{FutureOptionRestClient, RestClient, RestResponse, StockRestClient};
pub use websocket::{
    FutureOptionChannel, FutureOptionWebSocketClient, StockChannel, StockWebSocketClient,
    WebSocketClient,
};

use crate::FubonError;

/// 行情模式（對齊 C# `FugleMarketData.WebsocketModels.Mode`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Mode {
    /// 速度模式（預設）：express 主機，不支援 aggregates / candles channel。
    #[default]
    Speed,
    /// 一般模式：fubon-api 主機，支援全部 channel。
    Normal,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Speed => "speed",
            Mode::Normal => "normal",
        }
    }
}

/// WebSocket 版本選項（對齊 C# `WebsocketVersionOptions`）。
/// 省略的產品用最新版：stock `v1.0`、futopt `v1.1`。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebsocketVersionOptions {
    pub stock: Option<String>,
    pub futopt: Option<String>,
}

/// 行情產品。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Product {
    Stock,
    FutureOption,
}

impl Product {
    pub fn as_str(self) -> &'static str {
        match self {
            Product::Stock => "stock",
            Product::FutureOption => "futopt",
        }
    }

    fn supported_versions(self) -> &'static [&'static str] {
        match self {
            Product::Stock => &["v1.0"],
            Product::FutureOption => &["v1.0", "v1.1"],
        }
    }

    fn default_version(self) -> &'static str {
        match self {
            Product::Stock => "v1.0",
            Product::FutureOption => "v1.1",
        }
    }
}

/// 行情層錯誤。
#[derive(Debug)]
pub enum MarketDataError {
    /// core 呼叫失敗（token 交換等）。
    Core(FubonError),
    /// 參數驗證失敗（baseUrl、版本、channel 限制等），訊息對齊官方。
    InvalidArgument(String),
    /// HTTP 傳輸失敗。
    Http(String),
    /// WebSocket 傳輸/協定失敗。
    WebSocket(String),
    /// 認證失敗或逾時。
    Auth(String),
}

impl std::fmt::Display for MarketDataError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MarketDataError::Core(e) => write!(f, "{e}"),
            MarketDataError::InvalidArgument(m) => write!(f, "{m}"),
            MarketDataError::Http(m) => write!(f, "http error: {m}"),
            MarketDataError::WebSocket(m) => write!(f, "websocket error: {m}"),
            MarketDataError::Auth(m) => write!(f, "auth error: {m}"),
        }
    }
}

impl std::error::Error for MarketDataError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            MarketDataError::Core(e) => Some(e),
            _ => None,
        }
    }
}

impl From<FubonError> for MarketDataError {
    fn from(e: FubonError) -> Self {
        MarketDataError::Core(e)
    }
}

/// 行情用戶端集合（對齊 C# `MarketData`）。
#[derive(Debug)]
pub struct MarketData {
    pub websocket_client: WebSocketClient,
    pub rest_client: RestClient,
}

/// 驗證使用者提供的 WebSocket baseUrl：必須是 `wss://` 且不含版本段
/// （版本段由 SDK 依版本選項附加）。行為與訊息對齊官方實作。
pub fn validate_base_url(base_url: &str) -> Result<(), MarketDataError> {
    if !base_url.starts_with("wss://") {
        return Err(MarketDataError::InvalidArgument(format!(
            "baseUrl must be a wss:// URL, got: '{base_url}'"
        )));
    }
    if has_version_segment(base_url) {
        return Err(MarketDataError::InvalidArgument(format!(
            "baseUrl must not contain a version segment (got: '{base_url}'); \
             pass the host and path prefix only — the version segment is \
             appended by the SDK. The version comes from the versions option, \
             e.g. new WebsocketVersionOptions {{ FutOpt = \"v1.1\" }}."
        )));
    }
    Ok(())
}

/// 是否含 `/v<數字>(.<數字>)?(/|$)` 版本段（對齊官方 regex）。
fn has_version_segment(url: &str) -> bool {
    let bytes = url.as_bytes();
    let mut i = 0;
    while i + 2 < bytes.len() {
        if bytes[i] == b'/' && bytes[i + 1] == b'v' && bytes[i + 2].is_ascii_digit() {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'.' {
                let mut k = j + 1;
                if k < bytes.len() && bytes[k].is_ascii_digit() {
                    while k < bytes.len() && bytes[k].is_ascii_digit() {
                        k += 1;
                    }
                    j = k;
                }
            }
            if j == bytes.len() || bytes[j] == b'/' {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// 解析產品的串流版本：選項省略時用最新版，不支援的版本回傳錯誤。
pub fn resolve_version(
    product: Product,
    options: Option<&WebsocketVersionOptions>,
) -> Result<String, MarketDataError> {
    let requested = options.and_then(|o| match product {
        Product::Stock => o.stock.as_deref(),
        Product::FutureOption => o.futopt.as_deref(),
    });
    match requested {
        None => Ok(product.default_version().to_string()),
        Some(v) if product.supported_versions().contains(&v) => Ok(v.to_string()),
        Some(v) => Err(MarketDataError::InvalidArgument(format!(
            "{} streaming does not support {} (supported: {}).",
            product.as_str(),
            v,
            product.supported_versions().join(", ")
        ))),
    }
}

/// 組裝串流 URL：`{base_url}/{version}/{product}/streaming`。
pub fn build_streaming_url(base_url: &str, product: Product, version: &str) -> String {
    format!(
        "{}/{}/{}/streaming",
        base_url.trim_end_matches('/'),
        version,
        product.as_str()
    )
}

/// percent-encode query 參數值（unreserved 字元不編碼，其餘 %XX 大寫）。
pub(crate) fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// 組裝 query string：跳過 None 值，依傳入順序。
pub(crate) fn build_query(params: &[(&str, Option<String>)]) -> String {
    let parts: Vec<String> = params
        .iter()
        .filter_map(|(k, v)| {
            v.as_ref().map(|v| {
                let encoded = percent_encode(v);
                // C# fields 旗標以未編碼逗號連接（fields=high,low）
                let encoded = if *k == "fields" {
                    encoded.replace("%2C", ",")
                } else {
                    encoded
                };
                format!("{k}={encoded}")
            })
        })
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!("?{}", parts.join("&"))
    }
}

impl crate::FubonSDK {
    /// 初始化行情用戶端（對齊 C# `InitRealtime()` 無參數形式，Speed 模式）。
    pub fn init_realtime_default(&mut self) -> Result<(), MarketDataError> {
        self.init_realtime(Mode::Speed, None, None)
    }

    /// 初始化行情用戶端（對齊 C# `InitRealtime`）。
    ///
    /// 以 core 交換 SDK token 並取得串流主機，建立 `market_data`。
    /// `base_url` 給定時無條件使用（仍驗證格式），省略時用
    /// core 依 mode 建議的主機。必須在登入後呼叫（token 交換需要登入狀態）。
    pub fn init_realtime(
        &mut self,
        mode: Mode,
        version_options: Option<WebsocketVersionOptions>,
        base_url: Option<&str>,
    ) -> Result<(), MarketDataError> {
        if let Some(url) = base_url {
            validate_base_url(url)?;
        }
        let stock_version = resolve_version(Product::Stock, version_options.as_ref())?;
        let futopt_version = resolve_version(Product::FutureOption, version_options.as_ref())?;
        let token = self.core().exchange_realtime_token()?;
        let ws_base = match base_url {
            Some(url) => url.to_string(),
            None => self.core().realtime_ws_url(mode.as_str())?,
        };
        let rest_base = crate::FugleRealtime::new()?.realtime_rest_url()?;
        self.market_data = Some(MarketData {
            websocket_client: WebSocketClient {
                stock: StockWebSocketClient::new(
                    build_streaming_url(&ws_base, Product::Stock, &stock_version),
                    token.clone(),
                    mode == Mode::Speed,
                ),
                future_option: FutureOptionWebSocketClient::new(
                    build_streaming_url(&ws_base, Product::FutureOption, &futopt_version),
                    token.clone(),
                    mode == Mode::Speed,
                ),
            },
            rest_client: RestClient::new(rest_base, token),
        });
        Ok(())
    }
}

impl MarketData {
    /// 直接以 SDK token 建立（對齊 C# `MarketData(apiKey, mode, versions, baseUrl)`；
    /// 一般使用請經 `FubonSDK::init_realtime` 交換 token）。
    pub fn new(
        api_key: &str,
        mode: Mode,
        version_options: Option<WebsocketVersionOptions>,
        base_url: Option<&str>,
    ) -> Result<Self, MarketDataError> {
        if let Some(url) = base_url {
            validate_base_url(url)?;
        }
        let stock_version = resolve_version(Product::Stock, version_options.as_ref())?;
        let futopt_version = resolve_version(Product::FutureOption, version_options.as_ref())?;
        let rt = crate::FugleRealtime::new()?;
        let ws_base = match base_url {
            Some(url) => url.to_string(),
            None => match mode {
                Mode::Speed => rt.realtime_ws_speed_url()?,
                Mode::Normal => rt.realtime_ws_normal_url()?,
            },
        };
        Ok(Self {
            websocket_client: WebSocketClient {
                stock: StockWebSocketClient::new(
                    build_streaming_url(&ws_base, Product::Stock, &stock_version),
                    api_key.to_string(),
                    mode == Mode::Speed,
                ),
                future_option: FutureOptionWebSocketClient::new(
                    build_streaming_url(&ws_base, Product::FutureOption, &futopt_version),
                    api_key.to_string(),
                    mode == Mode::Speed,
                ),
            },
            rest_client: RestClient::new(rt.realtime_rest_url()?, api_key.to_string()),
        })
    }
}

//! REST 行情用戶端（對齊 C# `FugleMarketData.HttpClient`）。
//!
//! 認證 header `X-SDK-TOKEN: <sdk token>`；回傳原始回應
//! （對齊 C# `HttpResponseMessage`，範例以 `Content.ReadAsStringAsync` 讀取）。
//! 傳輸用 ureq（同步、rustls），async 方法以 `spawn_blocking` 包裝，
//! 對齊 C# `async Task` 表面且不阻塞 tokio runtime。

use std::sync::Arc;

use super::query;
use super::MarketDataError;

/// 原始 HTTP 回應（對齊 C# `HttpResponseMessage` 語意）。
#[derive(Debug, Clone)]
pub struct RestResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl RestResponse {
    /// body 以 UTF-8 解讀（對齊 C# `Content.ReadAsStringAsync`）。
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// body 解析為 JSON（便利 helper，非 C# 原始語意）。
    pub fn json(&self) -> Result<serde_json::Value, MarketDataError> {
        serde_json::from_slice(&self.body)
            .map_err(|e| MarketDataError::Http(format!("json parse: {e}")))
    }

    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

#[derive(Debug)]
pub(crate) struct RestInner {
    base_url: String,
    token: String,
}

impl RestInner {
    fn new(base_url: String, token: String) -> Self {
        Self { base_url, token }
    }

    /// GET `{base_url}/{path}`，path 含版本段與 query string。
    pub(crate) async fn get(
        self: &Arc<Self>,
        path: String,
    ) -> Result<RestResponse, MarketDataError> {
        let inner = Arc::clone(self);
        tokio::task::spawn_blocking(move || inner.get_blocking(&path))
            .await
            .map_err(|e| MarketDataError::Http(e.to_string()))?
    }

    fn get_blocking(&self, path: &str) -> Result<RestResponse, MarketDataError> {
        let url = format!("{}/{}", self.base_url.trim_end_matches('/'), path);
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build();
        let agent: ureq::Agent = config.into();
        let mut resp = agent
            .get(&url)
            .header("X-SDK-TOKEN", &self.token)
            .call()
            .map_err(|e| MarketDataError::Http(e.to_string()))?;
        let status = resp.status().as_u16();
        let headers = resp
            .headers()
            .iter()
            .filter_map(|(k, v)| {
                v.to_str()
                    .ok()
                    .map(|v| (k.as_str().to_string(), v.to_string()))
            })
            .collect();
        let body = resp
            .body_mut()
            .read_to_vec()
            .map_err(|e| MarketDataError::Http(e.to_string()))?;
        Ok(RestResponse {
            status,
            headers,
            body,
        })
    }
}

/// REST 用戶端集合（對齊 C# `MarketData.RestClient`）。
#[derive(Debug)]
pub struct RestClient {
    pub stock: StockRestClient,
    pub future_option: FutureOptionRestClient,
}

impl RestClient {
    pub(crate) fn new(base_url: String, token: String) -> Self {
        let inner = Arc::new(RestInner::new(base_url, token));
        Self {
            stock: StockRestClient::new(Arc::clone(&inner)),
            future_option: FutureOptionRestClient::new(inner),
        }
    }

    /// 以自訂 base_url / token 建立（測試 mock server 用；
    /// 正式使用請經 `FubonSDK::init_realtime`）。
    pub fn with_base_url(base_url: impl Into<String>, token: impl Into<String>) -> Self {
        Self::new(base_url.into(), token.into())
    }
}

/// 股票 REST 用戶端（對齊 C# `RestClient.Stock`），命名空間欄位對齊 C#。
#[derive(Debug)]
pub struct StockRestClient {
    pub intraday: query::stock::IntradayClient,
    pub snapshot: query::stock::SnapshotClient,
    pub history: query::stock::HistoryClient,
    pub corporate_actions: query::stock::CorporateActionsClient,
    pub ownership: query::stock::OwnershipClient,
    pub technical: query::stock::TechnicalClient,
}

impl StockRestClient {
    fn new(inner: Arc<RestInner>) -> Self {
        Self {
            intraday: query::stock::IntradayClient::new(Arc::clone(&inner)),
            snapshot: query::stock::SnapshotClient::new(Arc::clone(&inner)),
            history: query::stock::HistoryClient::new(Arc::clone(&inner)),
            corporate_actions: query::stock::CorporateActionsClient::new(Arc::clone(&inner)),
            ownership: query::stock::OwnershipClient::new(Arc::clone(&inner)),
            technical: query::stock::TechnicalClient::new(inner),
        }
    }
}

/// 期貨/選擇權 REST 用戶端（對齊 C# `RestClient.FutureOption`）。
#[derive(Debug)]
pub struct FutureOptionRestClient {
    pub intraday: query::futopt::IntradayClient,
    pub historical: query::futopt::HistoricalClient,
}

impl FutureOptionRestClient {
    fn new(inner: Arc<RestInner>) -> Self {
        Self {
            intraday: query::futopt::IntradayClient::new(Arc::clone(&inner)),
            historical: query::futopt::HistoricalClient::new(inner),
        }
    }
}

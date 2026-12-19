//! Query models 與 REST endpoint（對齊 C# `FugleMarketData.QueryModels` /
//! `FugleMarketData.HttpClient`）。
//!
//! 每個 Request struct 對齊 C# 同名型別欄位，`to_query_string()` 對齊
//! C# `ToQueryString(uri)`；日期欄位為 `yyyy-MM-dd` 字串（C# `DateTime`
//! 以此格式輸出），decimal 欄位以 f64 表示並以最短形式輸出。
//! Query 參數順序與編碼經 C# harness 攔截比對（tools/csharp-parity）。

use std::sync::Arc;

use super::rest::{RestInner, RestResponse};
use super::{build_query, percent_encode, MarketDataError};

fn fmt_decimal(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        let s = format!("{v:.10}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn fmt_bool(v: bool) -> String {
    if v { "true" } else { "false" }.to_string()
}

/// 對齊 C# `IQueryModel.ToQueryString`。
pub trait QueryModel {
    fn to_query_string(&self) -> String;
    fn to_query_string_with_uri(&self, uri: &str) -> String {
        let q = self.to_query_string();
        if q.is_empty() {
            uri.to_string()
        } else if uri.contains('?') {
            format!("{uri}&{}", &q[1..])
        } else {
            format!("{uri}{q}")
        }
    }
}

macro_rules! query_enum {
    ($name:ident, $(($variant:ident, $value:expr)),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name { $($variant),+ }
        impl $name {
            pub fn as_query_value(self) -> &'static str {
                match self { $($name::$variant => $value),+ }
            }
        }
    };
}

query_enum!(
    MarketType,
    (Tse, "TSE"),
    (Otc, "OTC"),
    (Esb, "ESB"),
    (Tib, "TIB"),
    (Psb, "PSB")
);
query_enum!(DirectionType, (Up, "up"), (Down, "down"));
query_enum!(ChangeType, (Percent, "percent"), (Value, "value"));
query_enum!(TradeType, (Volume, "volume"), (Value, "value"));
query_enum!(TickerType, (OddLot, "oddlot"));

/// 欄位旗標（對齊 C# `FieldsType`，可組合）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FieldsType(pub u32);
impl FieldsType {
    pub const OPEN: Self = Self(1);
    pub const HIGH: Self = Self(2);
    pub const LOW: Self = Self(4);
    pub const CLOSE: Self = Self(8);
    pub const VOLUME: Self = Self(16);
    pub const TURNOVER: Self = Self(32);
    pub const CHANGE: Self = Self(64);
    pub const AVERAGE: Self = Self(128);
    pub const ALL: Self = Self(255);
    pub fn as_query_value(self) -> String {
        let names = [
            (Self::OPEN, "open"),
            (Self::HIGH, "high"),
            (Self::LOW, "low"),
            (Self::CLOSE, "close"),
            (Self::VOLUME, "volume"),
            (Self::TURNOVER, "turnover"),
            (Self::CHANGE, "change"),
            (Self::AVERAGE, "average"),
        ];
        names
            .iter()
            .filter(|(f, _)| self.0 & f.0 != 0)
            .map(|(_, n)| *n)
            .collect::<Vec<_>>()
            .join(",")
    }
}
impl std::ops::BitOr for FieldsType {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

pub mod stock {
    use super::*;

    query_enum!(ExchangeType, (Twse, "TWSE"), (Tpex, "TPEx"));
    query_enum!(
        TickersType,
        (Equity, "EQUITY"),
        (Index, "INDEX"),
        (Warrant, "WARRANT"),
        (OddLot, "ODDLOT")
    );
    query_enum!(
        IntradayTimeFrame,
        (OneMin, "1"),
        (FiveMin, "5"),
        (TenMin, "10"),
        (FifteenMin, "15"),
        (ThirtyMin, "30"),
        (SixtyMin, "60")
    );
    query_enum!(
        HistoryTimeFrame,
        (Day, "D"),
        (Week, "W"),
        (Month, "M"),
        (OneMin, "1"),
        (ThreeMin, "3"),
        (FiveMin, "5"),
        (TenMin, "10"),
        (FifteenMin, "15"),
        (ThirtyMin, "30"),
        (SixtyMin, "60")
    );
    query_enum!(SortType, (Asc, "asc"), (Desc, "desc"));
    query_enum!(
        OperationType,
        (GreaterThan, "gt"),
        (GreaterThanOrEqual, "gte"),
        (LessThan, "lt"),
        (LessThanOrEqual, "lte"),
        (Equal, "eq")
    );

    // ---- Request models ----

    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct TickersRequest {
        pub exchange: Option<ExchangeType>,
        pub market: Option<MarketType>,
        pub industry: Option<String>,
        pub is_normal: Option<bool>,
        pub is_attention: Option<bool>,
        pub is_disposition: Option<bool>,
        pub is_halted: Option<bool>,
    }
    impl QueryModel for TickersRequest {
        fn to_query_string(&self) -> String {
            build_query(&[
                ("exchange", self.exchange.map(|v| v.as_query_value().into())),
                ("market", self.market.map(|v| v.as_query_value().into())),
                ("industry", self.industry.clone()),
                ("isNormal", self.is_normal.map(fmt_bool)),
                ("isAttention", self.is_attention.map(fmt_bool)),
                ("isDisposition", self.is_disposition.map(fmt_bool)),
                ("isHalted", self.is_halted.map(fmt_bool)),
            ])
        }
    }

    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct TickerRequest {
        pub ticker_type: Option<TickerType>,
    }
    impl QueryModel for TickerRequest {
        fn to_query_string(&self) -> String {
            build_query(&[("type", self.ticker_type.map(|v| v.as_query_value().into()))])
        }
    }

    pub type QuoteRequest = TickerRequest;
    pub type VolumeRequest = TickerRequest;

    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct IntradayCandlesRequest {
        pub ticker_type: Option<TickerType>,
        pub time_frame: Option<IntradayTimeFrame>,
    }
    impl QueryModel for IntradayCandlesRequest {
        fn to_query_string(&self) -> String {
            build_query(&[
                ("type", self.ticker_type.map(|v| v.as_query_value().into())),
                (
                    "timeframe",
                    self.time_frame.map(|v| v.as_query_value().into()),
                ),
            ])
        }
    }

    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct TradeRequest {
        pub ticker_type: Option<TickerType>,
        pub offset: Option<i32>,
        pub limit: Option<i32>,
    }
    impl QueryModel for TradeRequest {
        fn to_query_string(&self) -> String {
            build_query(&[
                ("type", self.ticker_type.map(|v| v.as_query_value().into())),
                ("offset", self.offset.map(|v| v.to_string())),
                ("limit", self.limit.map(|v| v.to_string())),
            ])
        }
    }

    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct MoverRequest {
        pub operation: Option<OperationType>,
        pub price: Option<f64>,
    }
    impl QueryModel for MoverRequest {
        fn to_query_string(&self) -> String {
            match (self.operation, self.price) {
                (Some(op), Some(price)) => {
                    format!("?{}={}", op.as_query_value(), fmt_decimal(price))
                }
                _ => String::new(),
            }
        }
    }

    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct HistoryCandlesRequest {
        pub from: Option<String>,
        pub to: Option<String>,
        pub time_frame: Option<HistoryTimeFrame>,
        pub fields: Option<FieldsType>,
        pub adjusted: Option<bool>,
        pub sort: Option<SortType>,
    }
    impl QueryModel for HistoryCandlesRequest {
        fn to_query_string(&self) -> String {
            build_query(&[
                ("from", self.from.clone()),
                ("to", self.to.clone()),
                (
                    "timeframe",
                    self.time_frame.map(|v| v.as_query_value().into()),
                ),
                ("fields", self.fields.map(|v| v.as_query_value())),
                ("adjusted", self.adjusted.map(fmt_bool)),
                ("sort", self.sort.map(|v| v.as_query_value().into())),
            ])
        }
    }

    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct CorporateActionsRequest {
        pub start_date: Option<String>,
        pub end_date: Option<String>,
        pub sort: Option<SortType>,
    }
    impl QueryModel for CorporateActionsRequest {
        fn to_query_string(&self) -> String {
            build_query(&[
                ("start_date", self.start_date.clone()),
                ("end_date", self.end_date.clone()),
                ("sort", self.sort.map(|v| v.as_query_value().into())),
            ])
        }
    }

    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct OwnershipRequest {
        pub from: Option<String>,
        pub to: Option<String>,
        pub sort: Option<SortType>,
    }
    impl QueryModel for OwnershipRequest {
        fn to_query_string(&self) -> String {
            build_query(&[
                ("from", self.from.clone()),
                ("to", self.to.clone()),
                ("sort", self.sort.map(|v| v.as_query_value().into())),
            ])
        }
    }
    pub type DirectorHoldingsRequest = OwnershipRequest;
    pub type EtfHoldingsRequest = OwnershipRequest;
    pub type InstitutionalTradesRequest = OwnershipRequest;
    pub type TdccDistributionRequest = OwnershipRequest;

    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct TechnicalRequest {
        pub from: Option<String>,
        pub to: Option<String>,
        pub time_frame: Option<HistoryTimeFrame>,
    }
    impl TechnicalRequest {
        fn base_params(&self) -> Vec<(&'static str, Option<String>)> {
            vec![
                ("from", self.from.clone()),
                ("to", self.to.clone()),
                (
                    "timeframe",
                    self.time_frame.map(|v| v.as_query_value().into()),
                ),
            ]
        }
    }

    macro_rules! technical_request {
        ($name:ident, $(($field:ident, $param:expr)),+) => {
            #[derive(Debug, Clone, Default, PartialEq)]
            pub struct $name {
                pub base: TechnicalRequest,
                $(pub $field: i32),+
            }
            impl QueryModel for $name {
                fn to_query_string(&self) -> String {
                    let mut params = self.base.base_params();
                    $(params.push(($param, Some(self.$field.to_string())));)+
                    build_query(&params)
                }
            }
        };
    }
    technical_request!(SmaRequest, (period, "period"));
    technical_request!(RsiRequest, (period, "period"));
    technical_request!(BbRequest, (period, "period"));
    technical_request!(
        KdjRequest,
        (r_period, "rPeriod"),
        (k_period, "kPeriod"),
        (d_period, "dPeriod")
    );
    technical_request!(
        MacdRequest,
        (fast, "fast"),
        (slow, "slow"),
        (signal, "signal")
    );

    // ---- Endpoint clients ----

    fn sym(symbol: &str) -> String {
        percent_encode(symbol)
    }
    fn q<T: QueryModel>(request: Option<&T>) -> String {
        request.map(|r| r.to_query_string()).unwrap_or_default()
    }

    #[derive(Debug)]
    pub struct IntradayClient {
        inner: Arc<RestInner>,
    }
    impl IntradayClient {
        pub(crate) fn new(inner: Arc<RestInner>) -> Self {
            Self { inner }
        }
        pub async fn tickers(
            &self,
            type_: TickersType,
            request: Option<&TickersRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            let extra = q(request);
            let sep = if extra.is_empty() { "" } else { "&" };
            self.inner
                .get(format!(
                    "v1.0/stock/intraday/tickers?type={}{}{}",
                    type_.as_query_value(),
                    sep,
                    extra.trim_start_matches('?')
                ))
                .await
        }
        pub async fn ticker(
            &self,
            symbol: &str,
            request: Option<&TickerRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/intraday/ticker/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
        pub async fn quote(
            &self,
            symbol: &str,
            request: Option<&QuoteRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/intraday/quote/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
        pub async fn trades(
            &self,
            symbol: &str,
            request: Option<&TradeRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/intraday/trades/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
        pub async fn volume(
            &self,
            symbol: &str,
            request: Option<&VolumeRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/intraday/volumes/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
        pub async fn candles(
            &self,
            symbol: &str,
            request: Option<&IntradayCandlesRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/intraday/candles/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
    }

    #[derive(Debug)]
    pub struct SnapshotClient {
        inner: Arc<RestInner>,
    }
    impl SnapshotClient {
        pub(crate) fn new(inner: Arc<RestInner>) -> Self {
            Self { inner }
        }
        pub async fn quotes(&self, market: MarketType) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/snapshot/quotes/{}",
                    market.as_query_value()
                ))
                .await
        }
        pub async fn movers(
            &self,
            market: MarketType,
            direction: DirectionType,
            change: ChangeType,
            request: Option<&MoverRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            let extra = q(request);
            self.inner
                .get(format!(
                    "v1.0/stock/snapshot/movers/{}?direction={}&change={}{}",
                    market.as_query_value(),
                    direction.as_query_value(),
                    change.as_query_value(),
                    if extra.is_empty() {
                        String::new()
                    } else {
                        format!("&{}", extra.trim_start_matches('?'))
                    }
                ))
                .await
        }
        pub async fn actives(
            &self,
            market: MarketType,
            trade: TradeType,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/snapshot/actives/{}?trade={}",
                    market.as_query_value(),
                    trade.as_query_value()
                ))
                .await
        }
    }

    #[derive(Debug)]
    pub struct HistoryClient {
        inner: Arc<RestInner>,
    }
    impl HistoryClient {
        pub(crate) fn new(inner: Arc<RestInner>) -> Self {
            Self { inner }
        }
        pub async fn candles(
            &self,
            symbol: &str,
            request: Option<&HistoryCandlesRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/historical/candles/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
        pub async fn stats(&self, symbol: &str) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!("v1.0/stock/historical/stats/{}", sym(symbol)))
                .await
        }
    }

    #[derive(Debug)]
    pub struct CorporateActionsClient {
        inner: Arc<RestInner>,
    }
    impl CorporateActionsClient {
        pub(crate) fn new(inner: Arc<RestInner>) -> Self {
            Self { inner }
        }
        pub async fn capital_changes(
            &self,
            request: Option<&CorporateActionsRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/corporate-actions/capital-changes{}",
                    q(request)
                ))
                .await
        }
        pub async fn dividends(
            &self,
            request: Option<&CorporateActionsRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/corporate-actions/dividends{}",
                    q(request)
                ))
                .await
        }
        pub async fn listing_applicants(
            &self,
            request: Option<&CorporateActionsRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/corporate-actions/listing-applicants{}",
                    q(request)
                ))
                .await
        }
    }

    #[derive(Debug)]
    pub struct OwnershipClient {
        inner: Arc<RestInner>,
    }
    impl OwnershipClient {
        pub(crate) fn new(inner: Arc<RestInner>) -> Self {
            Self { inner }
        }
        pub async fn director_holdings(
            &self,
            symbol: &str,
            request: Option<&DirectorHoldingsRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/ownership/director-holdings/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
        pub async fn etf_holdings(
            &self,
            symbol: &str,
            request: Option<&EtfHoldingsRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/ownership/etf-holdings/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
        pub async fn institutional_trades(
            &self,
            symbol: &str,
            request: Option<&InstitutionalTradesRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/ownership/institutional-trades/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
        pub async fn tdcc_distribution(
            &self,
            symbol: &str,
            request: Option<&TdccDistributionRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/ownership/tdcc-distribution/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
    }

    #[derive(Debug)]
    pub struct TechnicalClient {
        inner: Arc<RestInner>,
    }
    impl TechnicalClient {
        pub(crate) fn new(inner: Arc<RestInner>) -> Self {
            Self { inner }
        }
        pub async fn sma(
            &self,
            symbol: &str,
            request: Option<&SmaRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/technical/sma/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
        pub async fn rsi(
            &self,
            symbol: &str,
            request: Option<&RsiRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/technical/rsi/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
        pub async fn bb(
            &self,
            symbol: &str,
            request: Option<&BbRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/technical/bb/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
        pub async fn kdj(
            &self,
            symbol: &str,
            request: Option<&KdjRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/technical/kdj/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
        pub async fn macd(
            &self,
            symbol: &str,
            request: Option<&MacdRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/stock/technical/macd/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
    }
}

pub mod futopt {
    use super::*;

    query_enum!(FutOptType, (Future, "FUTURE"), (Option, "OPTION"));
    query_enum!(FutOptExchangeType, (TaiFex, "TAIFEX"));
    query_enum!(
        SessionType,
        (Regular, "REGULAR"),
        (AfterHours, "AFTERHOURS")
    );
    query_enum!(TradeSession, (AfterHours, "afterhours"));
    query_enum!(
        ContractType,
        (I, "I"),
        (R, "R"),
        (B, "B"),
        (C, "C"),
        (S, "S"),
        (E, "E")
    );
    query_enum!(ProductStatus, (N, "N"), (P, "P"), (U, "U"));
    query_enum!(FutOptCallPut, (Call, "CALL"), (Put, "PUT"));
    query_enum!(
        CandlesTimeFrame,
        (OneMin, "1"),
        (FiveMin, "5"),
        (TenMin, "10"),
        (FifteenMin, "15"),
        (ThirtyMin, "30"),
        (SixtyMin, "60")
    );
    query_enum!(
        HistoricalTimeFrame,
        (Day, "D"),
        (Week, "W"),
        (Month, "M"),
        (OneMin, "1"),
        (FiveMin, "5"),
        (TenMin, "10"),
        (FifteenMin, "15"),
        (ThirtyMin, "30"),
        (SixtyMin, "60")
    );
    query_enum!(HistoricalSortType, (Asc, "asc"), (Desc, "desc"));

    /// 期貨欄位旗標（對齊 C# `HistoricalFieldsType`）。
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct HistoricalFieldsType(pub u32);
    impl HistoricalFieldsType {
        pub const OPEN: Self = Self(1);
        pub const HIGH: Self = Self(2);
        pub const LOW: Self = Self(4);
        pub const CLOSE: Self = Self(8);
        pub const VOLUME: Self = Self(16);
        pub const AVERAGE: Self = Self(32);
        pub const TRANSACTION: Self = Self(64);
        pub const CHANGE: Self = Self(128);
        pub const ALL: Self = Self(255);
        pub fn as_query_value(self) -> String {
            let names = [
                (Self::OPEN, "open"),
                (Self::HIGH, "high"),
                (Self::LOW, "low"),
                (Self::CLOSE, "close"),
                (Self::VOLUME, "volume"),
                (Self::AVERAGE, "average"),
                (Self::TRANSACTION, "transaction"),
                (Self::CHANGE, "change"),
            ];
            names
                .iter()
                .filter(|(f, _)| self.0 & f.0 != 0)
                .map(|(_, n)| *n)
                .collect::<Vec<_>>()
                .join(",")
        }
    }
    impl std::ops::BitOr for HistoricalFieldsType {
        type Output = Self;
        fn bitor(self, rhs: Self) -> Self {
            Self(self.0 | rhs.0)
        }
    }

    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct ProductsRequest {
        pub exchange: Option<FutOptExchangeType>,
        pub session: Option<SessionType>,
        pub contract_type: Option<ContractType>,
        pub product_status: Option<ProductStatus>,
    }
    impl QueryModel for ProductsRequest {
        fn to_query_string(&self) -> String {
            build_query(&[
                ("exchange", self.exchange.map(|v| v.as_query_value().into())),
                ("session", self.session.map(|v| v.as_query_value().into())),
                (
                    "contractType",
                    self.contract_type.map(|v| v.as_query_value().into()),
                ),
                (
                    "status",
                    self.product_status.map(|v| v.as_query_value().into()),
                ),
            ])
        }
    }

    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct TickersRequest {
        pub is_spread: Option<bool>,
        pub exchange: Option<FutOptExchangeType>,
        pub session: Option<SessionType>,
        pub product: Option<String>,
        pub contract_type: Option<ContractType>,
    }
    impl QueryModel for TickersRequest {
        fn to_query_string(&self) -> String {
            build_query(&[
                ("isSpread", self.is_spread.map(fmt_bool)),
                ("exchange", self.exchange.map(|v| v.as_query_value().into())),
                ("session", self.session.map(|v| v.as_query_value().into())),
                ("product", self.product.clone()),
                (
                    "contractType",
                    self.contract_type.map(|v| v.as_query_value().into()),
                ),
            ])
        }
    }

    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct TickerVolumeRequest {
        pub session: Option<TradeSession>,
    }
    impl QueryModel for TickerVolumeRequest {
        fn to_query_string(&self) -> String {
            build_query(&[("session", self.session.map(|v| v.as_query_value().into()))])
        }
    }

    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct CandlesRequest {
        pub session: Option<TradeSession>,
        pub time_frame: Option<CandlesTimeFrame>,
    }
    impl QueryModel for CandlesRequest {
        fn to_query_string(&self) -> String {
            build_query(&[
                ("session", self.session.map(|v| v.as_query_value().into())),
                (
                    "timeframe",
                    self.time_frame.map(|v| v.as_query_value().into()),
                ),
            ])
        }
    }

    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct TradesRequest {
        pub is_trial: Option<bool>,
        pub session: Option<TradeSession>,
        pub offset: Option<i32>,
        pub limit: Option<i32>,
    }
    impl QueryModel for TradesRequest {
        fn to_query_string(&self) -> String {
            build_query(&[
                ("isTrial", self.is_trial.map(fmt_bool)),
                ("session", self.session.map(|v| v.as_query_value().into())),
                ("offset", self.offset.map(|v| v.to_string())),
                ("limit", self.limit.map(|v| v.to_string())),
            ])
        }
    }

    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct DailyRequest {
        pub date: Option<String>,
        pub session: Option<TradeSession>,
        pub contract_month: Option<String>,
    }
    impl QueryModel for DailyRequest {
        fn to_query_string(&self) -> String {
            build_query(&[
                ("date", self.date.clone()),
                ("session", self.session.map(|v| v.as_query_value().into())),
                ("contractMonth", self.contract_month.clone()),
            ])
        }
    }

    #[derive(Debug, Clone, Default, PartialEq)]
    pub struct HistoricalCandlesRequest {
        pub from: Option<String>,
        pub to: Option<String>,
        pub time_frame: Option<HistoricalTimeFrame>,
        pub fields: Option<HistoricalFieldsType>,
        pub contract_month: Option<String>,
        pub sort: Option<HistoricalSortType>,
        pub session: Option<TradeSession>,
        pub strike_price: Option<f64>,
        pub call_put: Option<FutOptCallPut>,
    }
    impl QueryModel for HistoricalCandlesRequest {
        fn to_query_string(&self) -> String {
            build_query(&[
                ("from", self.from.clone()),
                ("to", self.to.clone()),
                (
                    "timeframe",
                    self.time_frame.map(|v| v.as_query_value().into()),
                ),
                ("fields", self.fields.map(|v| v.as_query_value())),
                ("contractMonth", self.contract_month.clone()),
                ("sort", self.sort.map(|v| v.as_query_value().into())),
                ("session", self.session.map(|v| v.as_query_value().into())),
                ("strikePrice", self.strike_price.map(fmt_decimal)),
                ("callPut", self.call_put.map(|v| v.as_query_value().into())),
            ])
        }
    }

    fn sym(symbol: &str) -> String {
        percent_encode(symbol)
    }
    fn q<T: QueryModel>(request: Option<&T>) -> String {
        request.map(|r| r.to_query_string()).unwrap_or_default()
    }
    fn with_type(type_: FutOptType, request_query: String) -> String {
        if request_query.is_empty() {
            format!("?type={}", type_.as_query_value())
        } else {
            format!(
                "?type={}&{}",
                type_.as_query_value(),
                request_query.trim_start_matches('?')
            )
        }
    }

    #[derive(Debug)]
    pub struct IntradayClient {
        inner: Arc<RestInner>,
    }
    impl IntradayClient {
        pub(crate) fn new(inner: Arc<RestInner>) -> Self {
            Self { inner }
        }
        pub async fn products(
            &self,
            type_: FutOptType,
            request: Option<&ProductsRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/futopt/intraday/products{}",
                    with_type(type_, q(request))
                ))
                .await
        }
        pub async fn tickers(
            &self,
            type_: FutOptType,
            request: Option<&TickersRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/futopt/intraday/tickers{}",
                    with_type(type_, q(request))
                ))
                .await
        }
        pub async fn ticker(
            &self,
            symbol: &str,
            request: Option<&TickerVolumeRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/futopt/intraday/ticker/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
        pub async fn quote(
            &self,
            symbol: &str,
            request: Option<&TickerVolumeRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/futopt/intraday/quote/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
        pub async fn trades(
            &self,
            symbol: &str,
            request: Option<&TradesRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/futopt/intraday/trades/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
        pub async fn volumes(
            &self,
            symbol: &str,
            request: Option<&TickerVolumeRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/futopt/intraday/volumes/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
        pub async fn candles(
            &self,
            symbol: &str,
            request: Option<&CandlesRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/futopt/intraday/candles/{}{}",
                    sym(symbol),
                    q(request)
                ))
                .await
        }
    }

    #[derive(Debug)]
    pub struct HistoricalClient {
        inner: Arc<RestInner>,
    }
    impl HistoricalClient {
        pub(crate) fn new(inner: Arc<RestInner>) -> Self {
            Self { inner }
        }
        pub async fn candles(
            &self,
            product: &str,
            request: Option<&HistoricalCandlesRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/futopt/historical/candles/{}{}",
                    sym(product),
                    q(request)
                ))
                .await
        }
        pub async fn daily(
            &self,
            product: &str,
            request: Option<&DailyRequest>,
        ) -> Result<RestResponse, MarketDataError> {
            self.inner
                .get(format!(
                    "v1.0/futopt/historical/daily/{}{}",
                    sym(product),
                    q(request)
                ))
                .await
        }
    }
}

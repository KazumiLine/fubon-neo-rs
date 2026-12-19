//! WebSocket 行情用戶端（對齊 C# `FugleMarketData.WebsocketClient`）。
//!
//! 協定：連線後送 `{"event":"auth","data":{"sdkToken":...}}`，
//! 收到 `{"event":"authenticated"}` 後才算連線完成；訂閱
//! `{"event":"subscribe","data":{"channel":...,"symbols":[...]}}`；
//! health check 每 30 秒送 `{"event":"ping"}`，連續 2 次未收到
//! pong/任何訊息即斷線（對齊官方 Python/JS 版 HealthCheckConfig
//! ping_interval=30000、max_missed_pongs=2 與 C# PingPongRoutine）。
//! 訊息保持原始 String。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;

use super::{MarketDataError, Mode};

/// 股票串流 channel（對齊 C# `StockChannel`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StockChannel {
    Trades,
    Books,
    Candles,
    Aggregates,
    Indices,
}

impl StockChannel {
    pub fn as_str(self) -> &'static str {
        match self {
            StockChannel::Trades => "trades",
            StockChannel::Books => "books",
            StockChannel::Candles => "candles",
            StockChannel::Aggregates => "aggregates",
            StockChannel::Indices => "indices",
        }
    }
}

/// 期貨/選擇權串流 channel（對齊 C# `FutureOptionChannel`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FutureOptionChannel {
    Trades,
    Books,
    Candles,
    Aggregates,
}

impl FutureOptionChannel {
    pub fn as_str(self) -> &'static str {
        match self {
            FutureOptionChannel::Trades => "trades",
            FutureOptionChannel::Books => "books",
            FutureOptionChannel::Candles => "candles",
            FutureOptionChannel::Aggregates => "aggregates",
        }
    }
}

/// 期貨訂閱參數（對齊 C# `FutureOptionParams` + `BaseParams`）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FutureOptionSubscribeParams {
    pub symbol: Option<String>,
    pub symbols: Vec<String>,
    pub after_hours: bool,
}

/// 股票訂閱參數（對齊 C# `StockSubscribeParams` + `BaseParams`）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StockSubscribeParams {
    pub symbol: Option<String>,
    pub symbols: Vec<String>,
    pub intraday_odd_lot: bool,
}

/// 取消訂閱參數（對齊 C# `UnsubscribeParams`）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnsubscribeParams {
    pub channel_id: Option<String>,
    pub channel_ids: Vec<String>,
}

type MessageCallback = Arc<dyn Fn(String) + Send + Sync>;
type DisconnectCallback = Arc<dyn Fn(String) + Send + Sync>;

enum Command {
    Send(String),
    Disconnect,
}

#[derive(Default)]
struct Callbacks {
    on_message: Option<MessageCallback>,
    on_disconnected: Option<DisconnectCallback>,
    on_connected: Option<MessageCallback>,
    on_close: Option<MessageCallback>,
    on_error: Option<MessageCallback>,
    on_exception: Option<Arc<dyn Fn(String) + Send + Sync>>,
    subscribers: Vec<mpsc::UnboundedSender<String>>,
}

/// 通用串流用戶端核心。
pub struct WsClientCore {
    url: String,
    token: String,
    mode: Mode,
    callbacks: Arc<Mutex<Callbacks>>,
    connected: Arc<AtomicBool>,
    commands: Mutex<Option<mpsc::UnboundedSender<Command>>>,
}

impl std::fmt::Debug for WsClientCore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WsClientCore")
            .field("url", &self.url)
            .field("mode", &self.mode)
            .field("connected", &self.is_connected())
            .finish_non_exhaustive()
    }
}

impl WsClientCore {
    pub(crate) fn new(url: String, token: String, mode: Mode) -> Self {
        Self {
            url,
            token,
            mode,
            callbacks: Arc::new(Mutex::new(Callbacks::default())),
            connected: Arc::new(AtomicBool::new(false)),
            commands: Mutex::new(None),
        }
    }

    /// 串流 URL（組裝結果）。
    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::SeqCst)
    }

    /// 註冊訊息 callback（對齊 C# `OnMessage += ...`；重複註冊取代前者）。
    pub fn set_on_message<F: Fn(String) + Send + Sync + 'static>(&self, f: F) {
        self.callbacks.lock().unwrap().on_message = Some(Arc::new(f));
    }

    /// 註冊斷線 callback（對齊 C# `OnDisconnected += ...`；參數為原因字串）。
    pub fn set_on_disconnected<F: Fn(String) + Send + Sync + 'static>(&self, f: F) {
        self.callbacks.lock().unwrap().on_disconnected = Some(Arc::new(f));
    }

    pub fn set_on_connected<F: Fn(String) + Send + Sync + 'static>(&self, f: F) {
        self.callbacks.lock().unwrap().on_connected = Some(Arc::new(f));
    }
    pub fn set_on_close<F: Fn(String) + Send + Sync + 'static>(&self, f: F) {
        self.callbacks.lock().unwrap().on_close = Some(Arc::new(f));
    }
    pub fn set_on_error<F: Fn(String) + Send + Sync + 'static>(&self, f: F) {
        self.callbacks.lock().unwrap().on_error = Some(Arc::new(f));
    }
    /// 對齊 C# `OnException`（參數為錯誤訊息字串）。
    pub fn set_on_exception<F: Fn(String) + Send + Sync + 'static>(&self, f: F) {
        self.callbacks.lock().unwrap().on_exception = Some(Arc::new(f));
    }

    /// 以 mpsc channel 訂閱訊息（callback 之外的 Rust 慣用介面）。
    pub fn subscribe_messages(&self) -> mpsc::UnboundedReceiver<String> {
        let (tx, rx) = mpsc::unbounded_channel();
        self.callbacks.lock().unwrap().subscribers.push(tx);
        rx
    }

    /// 連線並完成認證（對齊 C# `Connect()` 預設值 timeout 3000ms）。
    pub async fn connect(&self) -> Result<(), MarketDataError> {
        self.connect_with(3000, false).await
    }

    /// 連線（對齊 C# `Connect(timeoutMilliseconds, enablePingPong)`）。
    /// timeout 為認證等待上限；enable_ping_pong 開啟 30 秒 health check。
    pub async fn connect_with(
        &self,
        timeout_milliseconds: u64,
        enable_ping_pong: bool,
    ) -> Result<(), MarketDataError> {
        if self.is_connected() {
            return Ok(());
        }
        let (ws, _) = tokio_tungstenite::connect_async(&self.url)
            .await
            .map_err(|e| MarketDataError::WebSocket(e.to_string()))?;
        let (mut write, mut read) = ws.split();
        write
            .send(Message::Text(auth_payload(&self.token).into()))
            .await
            .map_err(|e| MarketDataError::WebSocket(e.to_string()))?;
        // 等待 authenticated（期間其他訊息照常分派）
        let auth_deadline = tokio::time::sleep(Duration::from_millis(timeout_milliseconds.max(1)));
        tokio::pin!(auth_deadline);
        loop {
            tokio::select! {
                _ = &mut auth_deadline => {
                    return Err(MarketDataError::Auth(
                        "Authenticated timeout, disconnected!".to_string(),
                    ));
                }
                msg = read.next() => {
                    match msg {
                        Some(Ok(Message::Text(text))) => {
                            let text = text.to_string();
                            if is_authenticated(&text) {
                                self.dispatch(text);
                                break;
                            }
                            if is_auth_error(&text) {
                                self.dispatch(text.clone());
                                return Err(MarketDataError::Auth(
                                    "Authenticate Failed, client disconnected".to_string(),
                                ));
                            }
                            self.dispatch(text);
                        }
                        Some(Ok(Message::Ping(p))) => {
                            let _ = write.send(Message::Pong(p)).await;
                        }
                        Some(Ok(Message::Close(_))) | None => {
                            return Err(MarketDataError::Auth(
                                "Authenticate Failed, client disconnected".to_string(),
                            ));
                        }
                        Some(Ok(_)) => {}
                        Some(Err(e)) => {
                            return Err(MarketDataError::WebSocket(e.to_string()));
                        }
                    }
                }
            }
        }
        self.connected.store(true, Ordering::SeqCst);
        if let Some(cb) = self.callbacks.lock().unwrap().on_connected.clone() {
            cb("Connected".to_string());
        }
        let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<Command>();
        *self.commands.lock().unwrap() = Some(cmd_tx);
        let callbacks = Arc::clone(&self.callbacks);
        let connected = Arc::clone(&self.connected);
        tokio::spawn(async move {
            let mut ping_timer = tokio::time::interval(if enable_ping_pong {
                Duration::from_secs(30)
            } else {
                Duration::from_secs(86400)
            });
            ping_timer.tick().await; // 跳過立即觸發
            let mut missed: u32 = 0;
            let reason;
            loop {
                tokio::select! {
                    cmd = cmd_rx.recv() => {
                        match cmd {
                            Some(Command::Send(text)) => {
                                if write.send(Message::Text(text.into())).await.is_err() {
                                    reason = "Server Disconnected".to_string();
                                    break;
                                }
                            }
                            Some(Command::Disconnect) | None => {
                                let _ = write.send(Message::Close(None)).await;
                                reason = "Disconnect".to_string();
                                break;
                            }
                        }
                    }
                    _ = ping_timer.tick() => {
                        missed += 1;
                        if missed > 2 {
                            reason = "health-check-timeout".to_string();
                            let _ = write.send(Message::Close(None)).await;
                            break;
                        }
                        if write
                            .send(Message::Text(r#"{"event":"ping"}"#.to_string().into()))
                            .await
                            .is_err()
                        {
                            reason = "Server Disconnected".to_string();
                            break;
                        }
                    }
                    msg = read.next() => {
                        match msg {
                            Some(Ok(Message::Text(text))) => {
                                missed = 0;
                                dispatch(&callbacks, text.to_string());
                            }
                            Some(Ok(Message::Ping(p))) => {
                                missed = 0;
                                let _ = write.send(Message::Pong(p)).await;
                            }
                            Some(Ok(Message::Pong(_))) => {
                                missed = 0;
                            }
                            Some(Ok(Message::Close(_))) => {
                                reason = "Received close message".to_string();
                                break;
                            }
                            Some(Ok(_)) => {}
                            Some(Err(e)) => {
                                reason = e.to_string();
                                break;
                            }
                            None => {
                                reason = "Server Disconnected".to_string();
                                break;
                            }
                        }
                    }
                }
            }
            connected.store(false, Ordering::SeqCst);
            let cb = callbacks.lock().unwrap().on_disconnected.clone();
            if let Some(cb) = cb {
                cb(reason);
            }
        });
        Ok(())
    }

    /// 斷線（對齊 C# `Disconnect(msg = "Disconnect")`）。
    pub async fn disconnect(&self) {
        self.disconnect_with("Disconnect").await
    }

    pub async fn disconnect_with(&self, _msg: &str) {
        if let Some(tx) = self.commands.lock().unwrap().take() {
            let _ = tx.send(Command::Disconnect);
        }
        self.connected.store(false, Ordering::SeqCst);
    }

    /// 送 ping（對齊 C# `Ping(pingMsg = "ping")`）。
    pub async fn ping(&self, ping_msg: &str) -> Result<(), MarketDataError> {
        self.send_json(
            serde_json::json!({"event": "ping", "data": {"message": ping_msg}}).to_string(),
        )
    }

    fn dispatch(&self, text: String) {
        dispatch(&self.callbacks, text);
    }

    fn send_json(&self, payload: String) -> Result<(), MarketDataError> {
        let guard = self.commands.lock().unwrap();
        match guard.as_ref() {
            Some(tx) => tx
                .send(Command::Send(payload))
                .map_err(|_| MarketDataError::WebSocket("not connected".to_string())),
            None => Err(MarketDataError::WebSocket("not connected".to_string())),
        }
    }

    /// 取消訂閱（對齊 C# `Unsubscribe(string[] channelIds)`）。
    pub async fn unsubscribe(&self, ids: &[&str]) -> Result<(), MarketDataError> {
        self.send_json(unsubscribe_payload(ids))
    }

    /// 取消單一訂閱（對齊 C# `Unsubscribe(string channelId)`）。
    pub async fn unsubscribe_one(&self, channel_id: &str) -> Result<(), MarketDataError> {
        self.unsubscribe(&[channel_id]).await
    }

    /// 以參數取消訂閱（對齊 C# `Unsubscribe(UnsubscribeParams)`）。
    pub async fn unsubscribe_params(
        &self,
        params: &UnsubscribeParams,
    ) -> Result<(), MarketDataError> {
        let mut ids: Vec<&str> = params.channel_ids.iter().map(|s| s.as_str()).collect();
        if let Some(id) = &params.channel_id {
            ids.push(id.as_str());
        }
        self.unsubscribe(&ids).await
    }

    fn check_speed_channel(&self, channel: &str) -> Result<(), MarketDataError> {
        if self.mode == Mode::Speed && (channel == "aggregates" || channel == "candles") {
            return Err(MarketDataError::InvalidArgument(
                "Not allow to subscribe aggregates and candles in speed mode".to_string(),
            ));
        }
        Ok(())
    }
}

fn dispatch(callbacks: &Arc<Mutex<Callbacks>>, text: String) {
    let (cb, subs) = {
        let mut guard = callbacks.lock().unwrap();
        guard.subscribers.retain(|tx| !tx.is_closed());
        (guard.on_message.clone(), guard.subscribers.clone())
    };
    if let Some(cb) = cb {
        cb(text.clone());
    }
    for tx in subs {
        let _ = tx.send(text.clone());
    }
}

/// 認證 payload（純函數，供測試對照）。
pub fn auth_payload(token: &str) -> String {
    serde_json::json!({"event": "auth", "data": {"sdkToken": token}}).to_string()
}

/// 取消訂閱 payload（純函數）。
pub fn unsubscribe_payload(ids: &[&str]) -> String {
    serde_json::json!({"event": "unsubscribe", "data": {"ids": ids}}).to_string()
}

/// 股票訂閱 payload（純函數）。
pub fn stock_subscribe_payload(channel: StockChannel, params: &StockSubscribeParams) -> String {
    let mut data = serde_json::Map::new();
    data.insert("channel".into(), channel.as_str().into());
    if let Some(symbol) = &params.symbol {
        data.insert("symbol".into(), symbol.clone().into());
    }
    if !params.symbols.is_empty() {
        data.insert("symbols".into(), serde_json::json!(params.symbols));
    }
    if params.intraday_odd_lot {
        data.insert("intradayOddLot".into(), true.into());
    }
    serde_json::json!({"event": "subscribe", "data": data}).to_string()
}

/// 期貨訂閱 payload（純函數）。
pub fn futopt_subscribe_payload(
    channel: FutureOptionChannel,
    params: &FutureOptionSubscribeParams,
) -> String {
    let mut data = serde_json::Map::new();
    data.insert("channel".into(), channel.as_str().into());
    if let Some(symbol) = &params.symbol {
        data.insert("symbol".into(), symbol.clone().into());
    }
    if !params.symbols.is_empty() {
        data.insert("symbols".into(), serde_json::json!(params.symbols));
    }
    if params.after_hours {
        data.insert("afterHours".into(), true.into());
    }
    serde_json::json!({"event": "subscribe", "data": data}).to_string()
}

fn is_authenticated(text: &str) -> bool {
    text.contains(r#"{"event":"authenticated""#)
        || serde_json::from_str::<serde_json::Value>(text)
            .ok()
            .and_then(|v| v.get("event")?.as_str().map(|s| s == "authenticated"))
            .unwrap_or(false)
}

fn is_auth_error(text: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .and_then(|v| v.get("event")?.as_str().map(|s| s == "error"))
        .unwrap_or(false)
}

/// 股票 WebSocket 用戶端（對齊 C# `WebSocketClient.Stock`）。
#[derive(Debug)]
pub struct StockWebSocketClient {
    core: WsClientCore,
}

impl StockWebSocketClient {
    /// 對齊 C# 建構子 `(url, token, isSpeedMode)`。
    pub fn new(url: String, token: String, is_speed_mode: bool) -> Self {
        Self {
            core: WsClientCore::new(
                url,
                token,
                if is_speed_mode {
                    Mode::Speed
                } else {
                    Mode::Normal
                },
            ),
        }
    }

    pub fn url(&self) -> &str {
        self.core.url()
    }
    pub fn is_connected(&self) -> bool {
        self.core.is_connected()
    }
    pub fn set_on_message<F: Fn(String) + Send + Sync + 'static>(&self, f: F) {
        self.core.set_on_message(f)
    }
    pub fn set_on_disconnected<F: Fn(String) + Send + Sync + 'static>(&self, f: F) {
        self.core.set_on_disconnected(f)
    }
    pub fn subscribe_messages(&self) -> mpsc::UnboundedReceiver<String> {
        self.core.subscribe_messages()
    }
    pub async fn connect(&self) -> Result<(), MarketDataError> {
        self.core.connect().await
    }
    pub async fn connect_with(
        &self,
        timeout_milliseconds: u64,
        enable_ping_pong: bool,
    ) -> Result<(), MarketDataError> {
        self.core
            .connect_with(timeout_milliseconds, enable_ping_pong)
            .await
    }
    pub async fn disconnect(&self) {
        self.core.disconnect().await
    }
    pub async fn disconnect_with(&self, msg: &str) {
        self.core.disconnect_with(msg).await
    }
    pub async fn ping(&self, ping_msg: &str) -> Result<(), MarketDataError> {
        self.core.ping(ping_msg).await
    }
    pub async fn unsubscribe(&self, ids: &[&str]) -> Result<(), MarketDataError> {
        self.core.unsubscribe(ids).await
    }
    pub async fn unsubscribe_one(&self, channel_id: &str) -> Result<(), MarketDataError> {
        self.core.unsubscribe_one(channel_id).await
    }
    pub async fn unsubscribe_params(
        &self,
        params: &UnsubscribeParams,
    ) -> Result<(), MarketDataError> {
        self.core.unsubscribe_params(params).await
    }
    pub fn set_on_connected<F: Fn(String) + Send + Sync + 'static>(&self, f: F) {
        self.core.set_on_connected(f)
    }
    pub fn set_on_close<F: Fn(String) + Send + Sync + 'static>(&self, f: F) {
        self.core.set_on_close(f)
    }
    pub fn set_on_error<F: Fn(String) + Send + Sync + 'static>(&self, f: F) {
        self.core.set_on_error(f)
    }
    pub fn set_on_exception<F: Fn(String) + Send + Sync + 'static>(&self, f: F) {
        self.core.set_on_exception(f)
    }

    /// 訂閱（對齊 C# `Subscribe(StockChannel, string[])`）。
    pub async fn subscribe(
        &self,
        channel: StockChannel,
        symbols: &[&str],
    ) -> Result<(), MarketDataError> {
        self.subscribe_params(
            channel,
            &StockSubscribeParams {
                symbol: None,
                symbols: symbols.iter().map(|s| s.to_string()).collect(),
                intraday_odd_lot: false,
            },
        )
        .await
    }

    /// 訂閱單一商品（對齊 C# `Subscribe(StockChannel, string)`）。
    pub async fn subscribe_one(
        &self,
        channel: StockChannel,
        symbol: &str,
    ) -> Result<(), MarketDataError> {
        self.subscribe_params(
            channel,
            &StockSubscribeParams {
                symbol: Some(symbol.to_string()),
                symbols: Vec::new(),
                intraday_odd_lot: false,
            },
        )
        .await
    }

    /// 以參數物件訂閱（對齊 C# `Subscribe(StockChannel, StockSubscribeParams)`）。
    pub async fn subscribe_params(
        &self,
        channel: StockChannel,
        params: &StockSubscribeParams,
    ) -> Result<(), MarketDataError> {
        self.core.check_speed_channel(channel.as_str())?;
        self.core
            .send_json(stock_subscribe_payload(channel, params))
    }
}

/// 期貨/選擇權 WebSocket 用戶端（對齊 C# `WebSocketClient.FutureOption`）。
#[derive(Debug)]
pub struct FutureOptionWebSocketClient {
    core: WsClientCore,
}

impl FutureOptionWebSocketClient {
    /// 對齊 C# 建構子 `(url, token, isSpeedMode)`。
    pub fn new(url: String, token: String, is_speed_mode: bool) -> Self {
        Self {
            core: WsClientCore::new(
                url,
                token,
                if is_speed_mode {
                    Mode::Speed
                } else {
                    Mode::Normal
                },
            ),
        }
    }

    pub fn url(&self) -> &str {
        self.core.url()
    }
    pub fn is_connected(&self) -> bool {
        self.core.is_connected()
    }
    pub fn set_on_message<F: Fn(String) + Send + Sync + 'static>(&self, f: F) {
        self.core.set_on_message(f)
    }
    pub fn set_on_disconnected<F: Fn(String) + Send + Sync + 'static>(&self, f: F) {
        self.core.set_on_disconnected(f)
    }
    pub fn subscribe_messages(&self) -> mpsc::UnboundedReceiver<String> {
        self.core.subscribe_messages()
    }
    pub async fn connect(&self) -> Result<(), MarketDataError> {
        self.core.connect().await
    }
    pub async fn connect_with(
        &self,
        timeout_milliseconds: u64,
        enable_ping_pong: bool,
    ) -> Result<(), MarketDataError> {
        self.core
            .connect_with(timeout_milliseconds, enable_ping_pong)
            .await
    }
    pub async fn disconnect(&self) {
        self.core.disconnect().await
    }
    pub async fn disconnect_with(&self, msg: &str) {
        self.core.disconnect_with(msg).await
    }
    pub async fn ping(&self, ping_msg: &str) -> Result<(), MarketDataError> {
        self.core.ping(ping_msg).await
    }
    pub async fn unsubscribe(&self, ids: &[&str]) -> Result<(), MarketDataError> {
        self.core.unsubscribe(ids).await
    }
    pub async fn unsubscribe_one(&self, channel_id: &str) -> Result<(), MarketDataError> {
        self.core.unsubscribe_one(channel_id).await
    }
    pub async fn unsubscribe_params(
        &self,
        params: &UnsubscribeParams,
    ) -> Result<(), MarketDataError> {
        self.core.unsubscribe_params(params).await
    }
    pub fn set_on_connected<F: Fn(String) + Send + Sync + 'static>(&self, f: F) {
        self.core.set_on_connected(f)
    }
    pub fn set_on_close<F: Fn(String) + Send + Sync + 'static>(&self, f: F) {
        self.core.set_on_close(f)
    }
    pub fn set_on_error<F: Fn(String) + Send + Sync + 'static>(&self, f: F) {
        self.core.set_on_error(f)
    }
    pub fn set_on_exception<F: Fn(String) + Send + Sync + 'static>(&self, f: F) {
        self.core.set_on_exception(f)
    }

    /// 訂閱（對齊 C# `Subscribe(FutureOptionChannel, string[])`）。
    pub async fn subscribe(
        &self,
        channel: FutureOptionChannel,
        symbols: &[&str],
    ) -> Result<(), MarketDataError> {
        self.subscribe_params(
            channel,
            &FutureOptionSubscribeParams {
                symbol: None,
                symbols: symbols.iter().map(|s| s.to_string()).collect(),
                after_hours: false,
            },
        )
        .await
    }

    /// 訂閱單一商品（對齊 C# `Subscribe(FutureOptionChannel, string)`）。
    pub async fn subscribe_one(
        &self,
        channel: FutureOptionChannel,
        symbol: &str,
    ) -> Result<(), MarketDataError> {
        self.subscribe_params(
            channel,
            &FutureOptionSubscribeParams {
                symbol: Some(symbol.to_string()),
                symbols: Vec::new(),
                after_hours: false,
            },
        )
        .await
    }

    /// 以參數物件訂閱（對齊 C# `Subscribe(FutureOptionChannel, FutureOptionParams)`）。
    pub async fn subscribe_params(
        &self,
        channel: FutureOptionChannel,
        params: &FutureOptionSubscribeParams,
    ) -> Result<(), MarketDataError> {
        self.core.check_speed_channel(channel.as_str())?;
        self.core
            .send_json(futopt_subscribe_payload(channel, params))
    }
}

/// WebSocket 用戶端集合（對齊 C# `MarketData.WebSocketClient`）。
#[derive(Debug)]
pub struct WebSocketClient {
    pub stock: StockWebSocketClient,
    pub future_option: FutureOptionWebSocketClient,
}

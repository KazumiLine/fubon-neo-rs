//! 行情層測試：純函數與 C# harness 同輸入比對（tools/csharp-parity/
//! marketdata-pure.json），REST/WS 以本機 mock server 驗證協定。
//! 不連正式行情主機、不用真實 token。
#![cfg(feature = "marketdata")]

use fubon_neo::marketdata::query::futopt as fq;
use fubon_neo::marketdata::query::stock as sq;
use fubon_neo::marketdata::query::*;
use fubon_neo::marketdata::websocket::*;
use fubon_neo::marketdata::*;

#[test]
fn validate_base_url_matches_csharp() {
    assert!(validate_base_url("wss://express.fugle.tw/marketdata").is_ok());
    assert!(validate_base_url("wss://express.fugle.tw/marketdata/").is_ok());
    assert!(validate_base_url("wss://127.0.0.1:9/marketdata").is_ok());
    for bad in [
        "wss://express.fugle.tw/marketdata/v1.0",
        "wss://express.fugle.tw/v1.0/marketdata",
        "ws://127.0.0.1:9/marketdata",
        "https://api.fugle.tw/marketdata",
        "WSS://express.fugle.tw/marketdata",
        "express.fugle.tw/marketdata",
        "",
    ] {
        assert!(validate_base_url(bad).is_err(), "{bad}");
    }
    let err = validate_base_url("ws://127.0.0.1:9/marketdata").unwrap_err();
    assert_eq!(
        err.to_string(),
        "baseUrl must be a wss:// URL, got: 'ws://127.0.0.1:9/marketdata'"
    );
}

#[test]
fn resolve_version_matches_csharp() {
    assert_eq!(resolve_version(Product::Stock, None).unwrap(), "v1.0");
    assert_eq!(
        resolve_version(Product::FutureOption, None).unwrap(),
        "v1.1"
    );
    let opts = WebsocketVersionOptions {
        stock: Some("v1.0".into()),
        futopt: Some("v1.0".into()),
    };
    assert_eq!(
        resolve_version(Product::FutureOption, Some(&opts)).unwrap(),
        "v1.0"
    );
    let bad = WebsocketVersionOptions {
        stock: Some("bogus".into()),
        futopt: None,
    };
    assert_eq!(
        resolve_version(Product::Stock, Some(&bad))
            .unwrap_err()
            .to_string(),
        "stock streaming does not support bogus (supported: v1.0)."
    );
    let bad = WebsocketVersionOptions {
        stock: None,
        futopt: Some("latest".into()),
    };
    assert_eq!(
        resolve_version(Product::FutureOption, Some(&bad))
            .unwrap_err()
            .to_string(),
        "futopt streaming does not support latest (supported: v1.0, v1.1)."
    );
}

#[test]
fn build_streaming_url_matches_csharp() {
    assert_eq!(
        build_streaming_url("wss://express.fugle.tw/marketdata", Product::Stock, "v1.0"),
        "wss://express.fugle.tw/marketdata/v1.0/stock/streaming"
    );
    assert_eq!(
        build_streaming_url(
            "wss://express.fugle.tw/marketdata/",
            Product::FutureOption,
            "v1.1"
        ),
        "wss://express.fugle.tw/marketdata/v1.1/futopt/streaming"
    );
}

#[test]
fn market_data_construction_urls_match_csharp() {
    let md = MarketData::new("PARITY-TOKEN", Mode::Speed, None, None).unwrap();
    assert_eq!(
        md.websocket_client.stock.url(),
        "wss://express.fugle.tw/marketdata/v1.0/stock/streaming"
    );
    assert_eq!(
        md.websocket_client.future_option.url(),
        "wss://express.fugle.tw/marketdata/v1.1/futopt/streaming"
    );
    let md = MarketData::new("PARITY-TOKEN", Mode::Normal, None, None).unwrap();
    assert_eq!(
        md.websocket_client.stock.url(),
        "wss://fubon-api.fugle.tw/marketdata/v1.0/stock/streaming"
    );
}

#[test]
fn query_strings_match_csharp() {
    // 固定輸入與 C# harness queryStringCases 相同（日期 2026-12-01 等）
    let d = Some("2026-12-01".to_string());
    assert_eq!(
        fq::DailyRequest {
            date: d.clone(),
            session: Some(fq::TradeSession::AfterHours),
            contract_month: Some("parity".into()),
        }
        .to_query_string(),
        "?date=2026-12-01&session=afterhours&contractMonth=parity"
    );
    assert_eq!(
        fq::HistoricalCandlesRequest {
            from: d.clone(),
            to: d.clone(),
            time_frame: Some(fq::HistoricalTimeFrame::Week),
            fields: Some(fq::HistoricalFieldsType::OPEN),
            contract_month: Some("parity".into()),
            sort: Some(fq::HistoricalSortType::Desc),
            session: Some(fq::TradeSession::AfterHours),
            strike_price: Some(12.5),
            call_put: Some(fq::FutOptCallPut::Put),
        }
        .to_query_string(),
        "?from=2026-12-01&to=2026-12-01&timeframe=W&fields=open&contractMonth=parity&sort=desc&session=afterhours&strikePrice=12.5&callPut=PUT"
    );
    assert_eq!(
        fq::ProductsRequest {
            exchange: Some(fq::FutOptExchangeType::TaiFex),
            session: Some(fq::SessionType::AfterHours),
            contract_type: Some(fq::ContractType::R),
            product_status: Some(fq::ProductStatus::P),
        }
        .to_query_string(),
        "?exchange=TAIFEX&session=AFTERHOURS&contractType=R&status=P"
    );
    assert_eq!(
        fq::TickersRequest {
            is_spread: Some(true),
            exchange: Some(fq::FutOptExchangeType::TaiFex),
            session: Some(fq::SessionType::AfterHours),
            product: Some("TXF".into()),
            contract_type: Some(fq::ContractType::R),
        }
        .to_query_string(),
        "?isSpread=true&exchange=TAIFEX&session=AFTERHOURS&product=TXF&contractType=R"
    );
    assert_eq!(
        sq::TickersRequest {
            exchange: Some(sq::ExchangeType::Tpex),
            market: Some(MarketType::Otc),
            industry: Some("a b&c=d".into()),
            is_normal: Some(true),
            is_attention: Some(false),
            is_disposition: Some(false),
            is_halted: Some(true),
        }
        .to_query_string(),
        "?exchange=TPEx&market=OTC&industry=a%20b%26c%3Dd&isNormal=true&isAttention=false&isDisposition=false&isHalted=true"
    );
    assert_eq!(
        sq::HistoryCandlesRequest {
            from: d.clone(),
            to: d.clone(),
            time_frame: Some(sq::HistoryTimeFrame::OneMin),
            fields: Some(FieldsType::OPEN),
            adjusted: Some(true),
            sort: Some(sq::SortType::Desc),
        }
        .to_query_string(),
        "?from=2026-12-01&to=2026-12-01&timeframe=1&fields=open&adjusted=true&sort=desc"
    );
    assert_eq!(
        sq::MoverRequest {
            operation: Some(sq::OperationType::GreaterThanOrEqual),
            price: Some(12.5),
        }
        .to_query_string(),
        "?gte=12.5"
    );
    assert_eq!(
        sq::IntradayCandlesRequest {
            ticker_type: Some(TickerType::OddLot),
            time_frame: Some(sq::IntradayTimeFrame::OneMin),
        }
        .to_query_string(),
        "?type=oddlot&timeframe=1"
    );
    assert_eq!(sq::TickersRequest::default().to_query_string(), "");
}

#[test]
fn websocket_payloads() {
    assert_eq!(
        auth_payload("PARITY-TOKEN"),
        r#"{"data":{"sdkToken":"PARITY-TOKEN"},"event":"auth"}"#
    );
    assert_eq!(
        stock_subscribe_payload(
            StockChannel::Trades,
            &StockSubscribeParams {
                symbol: None,
                symbols: vec!["2330".into(), "2317".into()],
                intraday_odd_lot: false,
            }
        ),
        r#"{"data":{"channel":"trades","symbols":["2330","2317"]},"event":"subscribe"}"#
    );
    assert_eq!(
        futopt_subscribe_payload(
            FutureOptionChannel::Books,
            &FutureOptionSubscribeParams {
                symbol: None,
                symbols: vec!["TXF202612".into()],
                after_hours: true,
            }
        ),
        r#"{"data":{"afterHours":true,"channel":"books","symbols":["TXF202612"]},"event":"subscribe"}"#
    );
    assert_eq!(
        unsubscribe_payload(&["id1", "id2"]),
        r#"{"data":{"ids":["id1","id2"]},"event":"unsubscribe"}"#
    );
}

/// 本機 mock HTTP server：捕捉請求並回固定 JSON。
async fn mock_http() -> (String, tokio::sync::mpsc::Receiver<String>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = tokio::sync::mpsc::channel(16);
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let tx = tx.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                let _ = tx.send(req).await;
                let body = r#"{"data":"ok"}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            });
        }
    });
    (format!("http://{addr}/marketdata"), rx)
}

#[tokio::test]
async fn rest_requests_match_csharp_capture() {
    let (base, mut rx) = mock_http().await;
    let rest = RestClient::with_base_url(base, "PARITY-TOKEN");
    let d = Some("2026-12-01".to_string());

    let resp = rest
        .stock
        .intraday
        .tickers(
            sq::TickersType::Equity,
            Some(&sq::TickersRequest {
                exchange: Some(sq::ExchangeType::Tpex),
                market: Some(MarketType::Otc),
                industry: Some("a b&c=d".into()),
                is_normal: Some(true),
                is_attention: Some(false),
                is_disposition: Some(false),
                is_halted: Some(true),
            }),
        )
        .await
        .unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(resp.text(), r#"{"data":"ok"}"#);
    let req = rx.recv().await.unwrap();
    assert!(
        req.starts_with(
            "GET /marketdata/v1.0/stock/intraday/tickers?type=EQUITY&exchange=TPEx&market=OTC&industry=a%20b%26c%3Dd&isNormal=true&isAttention=false&isDisposition=false&isHalted=true "
        ),
        "{req}"
    );
    assert!(
        req.to_lowercase().contains("x-sdk-token: parity-token"),
        "{req}"
    );

    rest.stock
        .snapshot
        .movers(
            MarketType::Tse,
            DirectionType::Up,
            ChangeType::Percent,
            Some(&sq::MoverRequest {
                operation: Some(sq::OperationType::GreaterThanOrEqual),
                price: Some(12.5),
            }),
        )
        .await
        .unwrap();
    let req = rx.recv().await.unwrap();
    assert!(
        req.starts_with(
            "GET /marketdata/v1.0/stock/snapshot/movers/TSE?direction=up&change=percent&gte=12.5 "
        ),
        "{req}"
    );

    rest.future_option
        .historical
        .candles(
            "TXF",
            Some(&fq::HistoricalCandlesRequest {
                from: d.clone(),
                to: d,
                time_frame: Some(fq::HistoricalTimeFrame::Week),
                fields: Some(fq::HistoricalFieldsType::OPEN),
                contract_month: Some("parity".into()),
                sort: Some(fq::HistoricalSortType::Desc),
                session: Some(fq::TradeSession::AfterHours),
                strike_price: Some(12.5),
                call_put: Some(fq::FutOptCallPut::Put),
            }),
        )
        .await
        .unwrap();
    let req = rx.recv().await.unwrap();
    assert!(
        req.starts_with(
            "GET /marketdata/v1.0/futopt/historical/candles/TXF?from=2026-12-01&to=2026-12-01&timeframe=W&fields=open&contractMonth=parity&sort=desc&session=afterhours&strikePrice=12.5&callPut=PUT "
        ),
        "{req}"
    );
}

#[tokio::test]
async fn websocket_against_mock_server() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(16);
    tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut ws = tokio_tungstenite::accept_async(socket).await.unwrap();
        while let Some(Ok(msg)) = ws.next().await {
            if let Message::Text(text) = msg {
                let text = text.to_string();
                let _ = tx.send(text.clone()).await;
                if text.contains(r#""auth""#) {
                    let _ = ws
                        .send(Message::Text(r#"{"event":"authenticated"}"#.into()))
                        .await;
                } else if text.contains("subscribe") && !text.contains("unsubscribe") {
                    let _ = ws
                        .send(Message::Text(
                            r#"{"event":"subscribed","data":{"id":"id1","channel":"trades"}}"#
                                .into(),
                        ))
                        .await;
                    let _ = ws
                        .send(Message::Text(
                            r#"{"event":"data","data":{"symbol":"2330","price":1000}}"#.into(),
                        ))
                        .await;
                }
            }
        }
    });

    let client = StockWebSocketClient::new(
        format!("ws://{addr}/marketdata/v1.0/stock/streaming"),
        "PARITY-TOKEN".to_string(),
        true,
    );
    let mut messages = client.subscribe_messages();
    client.connect().await.unwrap();
    assert!(client.is_connected());
    let auth = rx.recv().await.unwrap();
    assert!(auth.contains(r#""sdkToken":"PARITY-TOKEN""#), "{auth}");
    // authenticated 訊息分派給訂閱者
    let first = messages.recv().await.unwrap();
    assert!(first.contains("authenticated"), "{first}");

    client
        .subscribe(StockChannel::Trades, &["2330"])
        .await
        .unwrap();
    let sub = rx.recv().await.unwrap();
    assert!(sub.contains(r#""channel":"trades""#), "{sub}");
    assert!(sub.contains(r#""symbols":["2330"]"#), "{sub}");
    let subscribed = messages.recv().await.unwrap();
    assert!(subscribed.contains("subscribed"), "{subscribed}");
    let data = messages.recv().await.unwrap();
    assert!(data.contains(r#""symbol":"2330""#), "{data}");

    // Speed 模式拒絕 aggregates/candles（對齊 C# SpeedModeGuard）
    assert!(client
        .subscribe(StockChannel::Aggregates, &["2330"])
        .await
        .is_err());
    assert!(client
        .subscribe(StockChannel::Candles, &["2330"])
        .await
        .is_err());

    client.unsubscribe(&["id1"]).await.unwrap();
    let unsub = rx.recv().await.unwrap();
    assert!(unsub.contains("unsubscribe"), "{unsub}");
    client.disconnect().await;
}

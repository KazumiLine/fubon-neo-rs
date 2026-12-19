//! 與 C# 版同輸入輸出對照（tools/csharp-parity/parity-values.json）。
//! FubonSDK 建構時即連線，故指向本機 mock TCP listener，不連交易主機、
//! 不登入；只呼叫純函數（make_modify_*、convert_symbol、realtime_ws_url）
//! 與 callback 註冊。

use std::net::TcpListener;
use std::sync::Arc;

use fubon_neo::codec::{Encode, Writer};
use fubon_neo::*;

fn mock_sdk() -> FubonSDK {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    std::thread::spawn(move || {
        // 完成 WebSocket handshake 後持有連線（core 建構需要 handshake 成功）
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(async move {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            if let Ok((socket, _)) = listener.accept().await {
                if let Ok(mut ws) = tokio_tungstenite::accept_async(socket).await {
                    use futures_util::StreamExt;
                    let _ = tokio::time::timeout(std::time::Duration::from_secs(30), async {
                        while ws.next().await.is_some() {}
                    })
                    .await;
                }
            }
        });
    });
    FubonSDK::with_config(30, 3, &format!("ws://{addr}/TASP/XCPXWS"))
        .expect("construct against local mock")
}

fn stock_order() -> OrderResult {
    OrderResult {
        function_type: Some(1),
        date: "2026-12-19".into(),
        seq_no: "SEQ001".into(),
        branch_no: "6460".into(),
        account: "1234567".into(),
        order_no: Some("A0001".into()),
        asset_type: Some(0),
        market: Some("TSE".into()),
        market_type: MarketType::Common,
        stock_no: Some("2330".into()),
        buy_sell: Some(BsAction::Buy),
        price_type: Some(PriceType::Limit),
        price: Some(1000.0),
        quantity: Some(2000),
        time_in_force: Some(TimeInForce::Rod),
        order_type: Some(OrderType::Stock),
        is_pre_order: false,
        status: Some(10),
        after_price_type: Some(PriceType::Limit),
        after_price: Some(1005.0),
        unit: Some(1),
        after_qty: Some(1000),
        filled_qty: Some(1000),
        filled_money: Some(1000000),
        before_qty: Some(2000),
        before_price: Some(999.0),
        user_def: Some("parity".into()),
        last_time: "09:30:00".into(),
        error_message: None,
        details: Some(vec![OrderDetail {
            function_type: Some(1),
            modified_time: "09:31:00".into(),
            before_qty: Some(2000),
            after_qty: Some(1000),
            before_price: Some(999.0),
            after_price: Some(1000.0),
            filled_money: Some(1000000.0),
            status: Some(10),
            err_msg: None,
        }]),
    }
}

fn futopt_order() -> FutOptOrderResult {
    FutOptOrderResult {
        function_type: Some(1),
        date: "2026-12-19".into(),
        seq_no: "FSEQ01".into(),
        branch_no: "6460".into(),
        account: "7654321".into(),
        order_no: Some("F0001".into()),
        asset_type: Some(0),
        market: Some("TAIFEX".into()),
        market_type: FutOptMarketType::Future,
        symbol: Some("TXF202612".into()),
        unit: Some(1),
        currency: Some("TWD".into()),
        expiry_date: Some("202612".into()),
        strike_price: Some(23000.0),
        call_put: Some(CallPut::Call),
        buy_sell: Some(BsAction::Buy),
        symbol_leg2: None,
        expiry_date_leg2: None,
        strike_price_leg2: None,
        call_put_leg2: None,
        buy_sell_leg2: None,
        price_type: Some(FutOptPriceType::Limit),
        price: Some(100.5),
        after_price: Some(101.0),
        lot: Some(3),
        after_lot: Some(2),
        time_in_force: Some(TimeInForce::Rod),
        order_type: Some(FutOptOrderType::New),
        status: Some(10),
        is_pre_order: false,
        after_price_type: Some(FutOptPriceType::Limit),
        filled_lot: Some(1),
        filled_money: Some(100500.0),
        before_lot: Some(3),
        before_price: Some(100.0),
        user_def: Some("parity-fo".into()),
        last_time: "09:30:00".into(),
        error_message: None,
        details: Some(vec![FutOptOrderDetail {
            function_type: Some(1),
            modified_time: "09:31:00".into(),
            before_lot: Some(3),
            after_lot: Some(2),
            before_price: Some(100.0),
            after_price: Some(100.5),
            filled_money: Some(201000.0),
            error_message: None,
            status: Some(10),
            err_msg: None,
        }]),
    }
}

#[test]
fn make_modify_matches_csharp() {
    let sdk = mock_sdk();
    let order = stock_order();
    let out = sdk
        .stock
        .make_modify_price_obj(&order, Some("1010"), Some(PriceType::Limit))
        .unwrap();
    assert_eq!(
        out,
        ModifyPrice {
            txse: "SEQ001".into(),
            order_no: "A0001".into(),
            date: "2026-12-19".into(),
            asty: "1".into(),
            price_type: PriceType::Limit,
            stock_no: "2330".into(),
            new_price: Some("1010".into()),
            new_price_type: Some(PriceType::Limit),
            market_type: MarketType::Common,
        }
    );
    let out = sdk
        .stock
        .make_modify_price_obj(&order, None, Some(PriceType::Market))
        .unwrap();
    assert_eq!(out.new_price, None);
    assert_eq!(out.new_price_type, Some(PriceType::Market));
    let out = sdk
        .stock
        .make_modify_price_obj(&order, Some("1010"), None)
        .unwrap();
    assert_eq!(out.new_price_type, Some(PriceType::Limit));
    let out = sdk.stock.make_modify_quantity_obj(&order, 500).unwrap();
    assert_eq!(
        out,
        ModifyQuantity {
            txse: "SEQ001".into(),
            order_no: "A0001".into(),
            date: "2026-12-19".into(),
            market_type: MarketType::Common,
            asty: "1".into(),
            stock_no: "2330".into(),
            new_quantity: 500,
        }
    );

    let fo = futopt_order();
    let out = sdk
        .futopt
        .make_modify_price_obj(&fo, Some("101.5"), Some(FutOptPriceType::Limit))
        .unwrap();
    assert_eq!(
        out,
        FutOptModifyPrice {
            txse: "FSEQ01".into(),
            order_no: "F0001".into(),
            date: "2026-12-19".into(),
            asty: "1".into(),
            market_type: FutOptMarketType::Future,
            price_type: FutOptPriceType::Limit,
            stock_no: "TXF202612".into(),
            new_price: Some("101.5".into()),
            new_price_type: Some(FutOptPriceType::Limit),
        }
    );
    let out = sdk
        .futopt
        .make_modify_price_obj(&fo, None, Some(FutOptPriceType::Market))
        .unwrap();
    assert_eq!(out.new_price, None);
    assert_eq!(out.new_price_type, Some(FutOptPriceType::Market));
    let out = sdk.futopt.make_modify_lot_obj(&fo, 2).unwrap();
    assert_eq!(
        out,
        FutOptModifyLot {
            txse: "FSEQ01".into(),
            order_no: "F0001".into(),
            date: "2026-12-19".into(),
            market_type: FutOptMarketType::Future,
            asty: "1".into(),
            symbol: "TXF202612".into(),
            new_quantity: 2,
        }
    );
}

#[test]
fn realtime_ws_url_and_convert_symbol_match_csharp() {
    let sdk = mock_sdk();
    assert_eq!(
        sdk.core().realtime_ws_url("speed").unwrap(),
        "wss://express.fugle.tw/marketdata"
    );
    assert_eq!(
        sdk.core().realtime_ws_url("normal").unwrap(),
        "wss://fubon-api.fugle.tw/marketdata"
    );
    for bad in ["Speed", "Normal", "", "bogus"] {
        let err = sdk.core().realtime_ws_url(bad).unwrap_err();
        assert!(
            matches!(&err, FubonError::RealtimeError(m) if m.contains("invalid mode")),
            "{bad}: {err:?}"
        );
    }
    // C# 同輸入皆 OtherException "Symbol Name error" / expiry 格式錯誤
    let err = sdk
        .futopt
        .convert_symbol("TXF", "202612", None, None)
        .unwrap_err();
    assert!(
        matches!(&err, FubonError::OtherError(m) if m.contains("Symbol Name error")),
        "{err:?}"
    );
    let err = sdk.futopt.convert_symbol("", "", None, None).unwrap_err();
    assert!(
        matches!(&err, FubonError::OtherError(m) if m.contains("expiry_date format error")),
        "{err:?}"
    );
}

struct NoopCallback;
impl Callback for NoopCallback {
    fn on_order(&self, _err: Option<String>, _data: OrderResult) {}
    fn on_order_changed(&self, _err: Option<String>, _data: OrderResult) {}
    fn on_filled(&self, _err: Option<String>, _data: FilledData) {}
    fn on_futopt_order(&self, _err: Option<String>, _data: FutOptOrderResult) {}
    fn on_futopt_order_changed(&self, _err: Option<String>, _data: FutOptOrderResult) {}
    fn on_futopt_filled(&self, _err: Option<String>, _data: FutOptFilledData) {}
    fn on_event(&self, _code: String, _data: String) {}
}

#[test]
fn register_callback_smoke_no_login() {
    let sdk = mock_sdk();
    sdk.register_callback(Arc::new(NoopCallback)).unwrap();
    sdk.set_on_event(|_code, _data| {}).unwrap();
    // drop 不崩（handle free 路徑）
}

fn hex<T: Encode>(v: &T) -> String {
    let mut w = Writer::new();
    v.encode(&mut w);
    w.into_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn golden_bytes_match_csharp_converter() {
    // bytes 來自 C# FfiConverter*.Write reflection（parity-values.json）
    assert_eq!(
        hex(&"hello-2330-富邦".to_string()),
        "0000001168656c6c6f2d323333302de5af8ce982a6"
    );
    assert_eq!(hex(&String::new()), "00000000");
    assert_eq!(
        hex(&Account {
            name: "parity-name".into(),
            branch_no: "6460".into(),
            account: "1234567".into(),
            account_type: "S".into(),
        }),
        "0000000b7061726974792d6e616d65000000043634363000000007313233343536370000000153"
    );
    assert_eq!(hex(&PriceType::Limit), "00000001");
    assert_eq!(hex(&Some(42i64)), "01000000000000002a");
    assert_eq!(hex(&None::<i64>), "00");
    assert_eq!(
        hex(&vec![
            Account {
                name: "parity-name".into(),
                branch_no: "6460".into(),
                account: "1234567".into(),
                account_type: "S".into(),
            },
            Account {
                name: "second".into(),
                branch_no: "6461".into(),
                account: "7654321".into(),
                account_type: "F".into(),
            },
        ]),
        "000000020000000b7061726974792d6e616d65000000043634363000000007313233343536370000000153000000067365636f6e64000000043634363100000007373635343332310000000146"
    );
    assert_eq!(
        hex(&stock_order()),
        "01000000010000000a323032362d31322d313900000006534551303031000000043634363000000007313233343536370100000005413030303101000000000100000003545345000000010100000004323333300100000001010000000101408f4000000000000100000000000007d00100000001010000000100010000000a010000000101408f680000000000010000000101000003e801000003e80100000000000f424001000007d001408f38000000000001000000067061726974790000000830393a33303a303000010000000101000000010000000830393a33313a30300100000000000007d00100000000000003e801408f38000000000001408f40000000000001412e848000000000010000000a00"
    );
    assert_eq!(
        hex(&futopt_order()),
        "01000000010000000a323032362d31322d3139000000064653455130310000000436343630000000073736353433323101000000054630303031010000000001000000065441494645580000000101000000095458463230323631320100000001010000000354574401000000063230323631320140d67600000000000100000001010000000100000000000100000001014059200000000000014059400000000000010000000000000003010000000201000000010100000001010000000a00010000000101000000010140f8894000000000010000000301405900000000000001000000097061726974792d666f0000000830393a33303a303000010000000101000000010000000830393a33313a303001000000000000000301000000000000000201405900000000000001405920000000000001410889400000000000010000000a00"
    );
    assert_eq!(
        hex(&ModifyPrice {
            txse: "SEQ001".into(),
            order_no: "A0001".into(),
            date: "2026-12-19".into(),
            asty: "1".into(),
            price_type: PriceType::Limit,
            stock_no: "2330".into(),
            new_price: Some("1010".into()),
            new_price_type: Some(PriceType::Limit),
            market_type: MarketType::Common,
        }),
        "000000065345513030310000000541303030310000000a323032362d31322d31390000000131000000010000000432333330010000000431303130010000000100000001"
    );
}

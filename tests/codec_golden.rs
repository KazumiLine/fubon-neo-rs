//! Codec golden-vector 測試。
//!
//! 期望 bytes 依官方 C++ 生成綁定 converter 邏輯（`fubon.cpp`
//! `FfiConverter*::write`：big-endian、i32 長度前綴、optional 1 byte 標記、
//! enum i32 discriminant）以獨立 Python 實作手算產生；
//! C# converter golden bytes 對照見 tools/csharp-parity（若取得）。

use fubon_neo::codec::{Decode, Encode, Reader, Writer};
use fubon_neo::*;

fn encode<T: Encode>(v: &T) -> Vec<u8> {
    let mut w = Writer::new();
    v.encode(&mut w);
    w.into_bytes()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn order_golden_bytes() {
    let order = Order {
        buy_sell: BsAction::Buy,
        symbol: "2330".to_string(),
        price: Some("100.50".to_string()),
        quantity: 1000,
        market_type: MarketType::Common,
        price_type: PriceType::Limit,
        time_in_force: TimeInForce::Rod,
        order_type: OrderType::Stock,
        user_def: None,
    };
    assert_eq!(
        hex(&encode(&order)),
        "00000001\
         00000004\
         32333330\
         01\
         00000006\
         3130302e3530\
         00000000000003e8\
         00000001\
         00000001\
         00000001\
         00000001\
         00"
        .replace([' ', '\n'], "")
    );
    // 反向解碼一致
    let bytes = encode(&order);
    let mut r = Reader::new(&bytes);
    assert_eq!(Order::decode(&mut r).unwrap(), order);
    assert!(r.is_exhausted());
}

#[test]
fn primitives_golden_bytes() {
    assert_eq!(hex(&encode(&42i32)), "0000002a");
    assert_eq!(hex(&encode(&-1i64)), "ffffffffffffffff");
    assert_eq!(hex(&encode(&42u64)), "000000000000002a");
    assert_eq!(hex(&encode(&42.5f64)), "4045400000000000");
    assert_eq!(hex(&encode(&true)), "01");
    assert_eq!(hex(&encode(&false)), "00");
    // 巢狀 string：i32 長度前綴
    assert_eq!(hex(&encode(&"abc".to_string())), "00000003616263");
    // optional
    assert_eq!(hex(&encode(&None::<String>)), "00");
    assert_eq!(hex(&encode(&Some("abc".to_string()))), "0100000003616263");
    // sequence：i32 count + 元素
    assert_eq!(hex(&encode(&vec![1i32, 2])), "000000020000000100000002");
    // enum discriminant（官方值）
    assert_eq!(hex(&encode(&BsAction::Sell)), "00000002");
    assert_eq!(hex(&encode(&MarketType::IntradayOdd)), "00000004");
}

#[test]
fn fubon_error_golden_bytes() {
    // NotLoginError = variant 5，message "not login"
    let err = FubonError::NotLoginError("not login".to_string());
    assert_eq!(
        hex(&encode(&err)),
        "00000005\
         00000009\
         6e6f74206c6f67696e"
            .replace([' ', '\n'], "")
    );
    let bytes = encode(&err);
    let mut r = Reader::new(&bytes);
    assert_eq!(FubonError::decode(&mut r).unwrap(), err);
}

#[test]
fn decode_rejects_garbage() {
    // enum 未知 discriminant
    let mut r = Reader::new(&[0, 0, 0, 99]);
    assert!(BsAction::decode(&mut r).is_err());
    // string 長度超過 buffer
    let mut r = Reader::new(&[0, 0, 0, 5, b'a']);
    assert!(String::decode(&mut r).is_err());
    // 負 sequence 長度
    let mut r = Reader::new(&[0xff, 0xff, 0xff, 0xff]);
    assert!(Vec::<i32>::decode(&mut r).is_err());
    // error 未知 variant
    let mut w = Writer::new();
    w.put_i32(99);
    w.put_string("x");
    let bytes = w.into_bytes();
    let mut r = Reader::new(&bytes);
    assert!(FubonError::decode(&mut r).is_err());
}

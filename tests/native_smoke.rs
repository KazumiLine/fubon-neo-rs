//! 原生庫純函數 smoke test：不登入、不連交易主機。
//! 注意：`FubonCore`/`FubonSDK` 建構時就會連線（官方 Go smoke test 證實），
//! 故本檔不建構它們；只測 contract/checksum 與 FugleRealtime URL 純函數。

use fubon_neo::ffi;
use fubon_neo::FugleRealtime;

#[test]
fn contract_version_is_26() {
    assert_eq!(ffi::contract_version(), 26);
}

#[test]
fn all_checksums_match_official_generated_bindings() {
    let sums = ffi::checksums();
    assert_eq!(sums.len(), 106);
    for (name, expected, actual) in sums {
        assert_eq!(expected, actual, "checksum mismatch: {name}");
    }
}

#[test]
fn ensure_initialized_ok() {
    ffi::ensure_initialized().unwrap();
}

#[test]
fn fugle_realtime_urls() {
    let rt = FugleRealtime::new().unwrap();
    // 期望值與 C# 版對照（tools/csharp-parity/parity-values.json）。
    assert_eq!(rt.fubon_ws_url().unwrap(), FUBON_WS_URL);
    assert_eq!(rt.realtime_rest_url().unwrap(), REALTIME_REST_URL);
    assert_eq!(rt.realtime_ws_normal_url().unwrap(), REALTIME_WS_NORMAL_URL);
    assert_eq!(rt.realtime_ws_speed_url().unwrap(), REALTIME_WS_SPEED_URL);
}

// 以下常數為本機實測值，待 C# harness 同值對照（見 docs/api-parity.md）。
const FUBON_WS_URL: &str = "wss://neoapi.fbs.com.tw/TASP/XCPXWS";
const REALTIME_REST_URL: &str = "https://api.fugle.tw/marketdata";
const REALTIME_WS_NORMAL_URL: &str = "wss://fubon-api.fugle.tw/marketdata";
const REALTIME_WS_SPEED_URL: &str = "wss://express.fugle.tw/marketdata";

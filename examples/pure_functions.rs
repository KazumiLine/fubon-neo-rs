fn main() {
    println!("contract={}", fubon_neo::ffi::contract_version());
    let rt = fubon_neo::FugleRealtime::new().unwrap();
    println!("fubon_ws_url={:?}", rt.fubon_ws_url());
    println!("realtime_rest_url={:?}", rt.realtime_rest_url());
    println!("realtime_ws_normal_url={:?}", rt.realtime_ws_normal_url());
    println!("realtime_ws_speed_url={:?}", rt.realtime_ws_speed_url());
}

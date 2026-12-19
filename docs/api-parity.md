# API 對照（C# 官方版 vs Rust 版）

C# 表面以 reflection 盤點（`tools/csharp-parity/api-surface.txt`）：
public 型別 295（FubonNeo.Sdk 213、FugleMarketData.* 82）。
Rust 版對應範圍如下，缺漏逐項列明。

## Core（libfubon UniFFI）

| 項目 | C# | Rust | 狀態 |
|---|---|---|---|
| 物件方法 | 97 | 97 | 全數實現（下表） |
| Constructor | FubonCore / FugleRealtime | `FubonCore::new` / `FugleRealtime::new`（另 `init` alias） | 完成 |
| clone/free | Dispose/Destroy | `Clone` / `try_clone` / `Drop` | 完成 |
| Callback | `Callback` interface 7 方法 | `Callback` trait 7 方法 | 完成 |
| Record 型別 | 96 | 96（官方名、欄位 snake_case） | 完成 |
| Enum | 25 | 25（variant PascalCase，wire discriminant 對齊） | 完成 |
| 錯誤 | `FubonException` 27 子型別 | `FubonError` 27 variant + 4 Rust 側 variant（Panic/UnexpectedStatus/Codec/ContractMismatch） | 完成 |
| 高階封裝 | `FubonSDK`（繼承 FubonCore） | `FubonSDK`（組合 + 轉發方法） | 完成 |
| On* Action 欄位 | 7 | `set_on_*` setter 7 | 完成 |
| checksum/contract 驗證 | 載入時 | 首次呼叫時（106 checksum + contract 26） | 完成 |

### FubonCore（10）

`apikey_dma_login`、`apikey_login`、`dma_login`、`exchange_realtime_token`、`get_ref`、`inner_register_callback`、`login`、`logout`、`realtime_ws_url`、`recover_event_data`

### StockFunctions（43）

`batch_cancel_order`、`batch_modify_price`、`batch_modify_quantity`、`batch_order_detail`、`batch_order_lists`、`batch_place_order`、`cancel_condition_orders`、`cancel_order`、`daytrade_and_stock_info`、`filled_history`、`get_condition_daytrade_by_id`、`get_condition_history`、`get_condition_order`、`get_condition_order_by_id`、`get_order_results`、`get_order_results_detail`、`get_time_slice_order`、`get_trail_history`、`get_trail_order`、`make_modify_price_obj`、`make_modify_quantity_obj`、`margin_quota`、`modify_price`、`modify_quantity`、`multi_condition`、`multi_condition_day_trade`、`multi_condition_stop`、`order_history`、`place_order`、`query_reserved_stocks`、`query_reserves`、`query_symbol_quote`、`query_symbol_snapshot`、`query_transfer_inventory`、`query_transfers`、`reserve_cash`、`reserve_stock`、`single_condition`、`single_condition_day_trade`、`single_condition_stop`、`time_slice_order`、`trail_profit`、`transfer_stock`

### Accounting（7）

`bank_remain`、`inventories`、`maintenance`、`query_settlement`、`realized_gains_and_loses`、`realized_gains_and_loses_summary`、`unrealized_gains_and_loses`

### FutOptFunctions（29）

`batch_cancel_order`、`batch_modify_lot`、`batch_modify_price`、`batch_order_detail`、`batch_order_lists`、`batch_place_order`、`cancel_condition_orders`、`cancel_order`、`convert_symbol`、`filled_history`、`get_condition_history`、`get_condition_order`、`get_condition_order_by_id`、`get_order_results`、`get_order_results_detail`、`get_time_slice_order`、`get_trail_history`、`get_trail_order`、`make_modify_lot_obj`、`make_modify_price_obj`、`modify_lot`、`modify_price`、`multi_condition`、`order_history`、`place_order`、`query_estimate_margin`、`single_condition`、`time_slice_order`、`trail_profit`

### FutOptAccounting（4）

`close_position_record`、`query_hybrid_position`、`query_margin_equity`、`query_single_position`

### FugleRealtime（4）

`fubon_ws_url`、`realtime_rest_url`、`realtime_ws_normal_url`、`realtime_ws_speed_url`

## 行情層（Fugle marketdata）

C# public 方法：REST endpoint 32、WebSocket 宣告方法 12
（base 6 + stock subscribe 3 + futopt subscribe 3）、QueryModels 型別 54。

| 項目 | C# | Rust | 狀態 |
|---|---|---|---|
| `InitRealtime` | 1 | `init_realtime` + `init_realtime_default` | 完成（真實 token 未驗證） |
| `MarketData` 建構 | `(apiKey, mode, versions, baseUrl)` | `MarketData::new` 同參數 | 完成 |
| REST endpoint | 32 | 32（stock 23 + futopt 9） | 完成，請求形狀與 C# 攔截逐項一致 |
| REST 回傳 | `Task<HttpResponseMessage>` | `async RestResponse` | 完成 |
| 認證 header | `X-SDK-TOKEN` | `X-SDK-TOKEN` | C# 攔截證實 |
| QueryModels | 54 型別 | request struct/enum 全數對應（alias 合併同形狀者） | 完成，query string 同輸入比對 |
| WS Connect/Disconnect/Ping | 3 | `connect(_with)` / `disconnect(_with)` / `ping` | 完成（mock 驗證） |
| WS Subscribe | stock 3 + futopt 3 overload | `subscribe` / `subscribe_one` / `subscribe_params` ×2 | 完成（mock 驗證） |
| WS Unsubscribe | 3 overload | `unsubscribe` / `unsubscribe_one` / `unsubscribe_params` | 完成（mock 驗證） |
| WS 事件欄位 | OnMessage/OnDisconnected/OnConnected/OnClose/OnError/OnException | `set_on_*` 6 個 + mpsc channel | 完成 |
| Mode/版本/baseUrl 驗證 | ValidateBaseUrl/ResolveVersion/BuildStreamingUrl | `validate_base_url` / `resolve_version` / `build_streaming_url` | 同輸入比對一致 |
| Speed 模式 channel 限制 | aggregates/candles 拒絕 | 同 | 比對一致 |

REST endpoint 清單（32）：stock intraday tickers/ticker/quote/trades/volume/candles（6）、
snapshot quotes/movers/actives（3）、history candles/stats（2）、
corporate-actions capital-changes/dividends/listing-applicants（3）、
ownership director-holdings/etf-holdings/institutional-trades/tdcc-distribution（4）、
technical sma/rsi/bb/kdj/macd（5）；futopt intraday
products/tickers/ticker/quote/trades/volumes/candles（7）、
historical candles/daily（2）。

## 未對應 / 差異（誠實清單）

- C# `FugleMarketData.Lib.ArrayBufferWriterTool`（內部工具型別）未實現，與行情功能無關。
- C# 物件的 `Dispose/Destroy` 對應 Rust `Drop`，無顯式方法。
- C# enum 值為 0-based managed 值，wire discriminant 為 +1；Rust enum 直接以
  wire 值為 discriminant（序列化一致，數值標籤不同）。
- C# `On*` 欄位 err 為 string（null 表無錯誤）；Rust setter 為 `Option<String>`。
- 日期參數 C# 為 `DateTime`，Rust query model 為 `yyyy-MM-dd` 字串；
  decimal 參數 Rust 為 f64。
- 真實帳號登入/下單/callback 觸發/真實 token 行情連線未驗證（見 README）。
- WS subscribe/auth/ping wire JSON 未與正式主機比對（IL 常數 + mock 驗證）。

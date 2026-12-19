# Codegen

`generate.py` 從官方 C++ UniFFI 生成綁定產生 Rust 生成碼（checked-in，勿手改）：

- 輸入：`fubon.hpp`（型別/enum/方法/Callback/FubonError）、
  `fubon_scaffolding.hpp`（FFI 簽名）、`fubon.cpp`（checksum 期望值）
- 輸出：`src/generated/{types,ffi,objects,mod}.rs`（經 rustfmt 格式化）

```sh
python3 codegen/generate.py          # 重新產生
python3 codegen/generate.py --check  # 驗證生成碼與官方綁定一致
```

預設輸入目錄為本機研究解包路徑；其他環境用環境變數指定：

```sh
FUBON_CPP_BINDINGS=/path/to/cpp/bindings python3 codegen/generate.py
```

升級 SDK 版本時：換上新版官方 C++ 綁定與 `vendor/` 原生庫，重跑 codegen，
再跑 `cargo test`（checksum 測試會驗證生成碼與原生庫成對）。

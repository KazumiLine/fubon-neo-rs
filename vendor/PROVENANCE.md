# 原生庫來源（PROVENANCE）

本目錄的 `libfubon` 原生庫取自富邦證券官方下載頁的 **C# SDK 套件 v2.5.0**
（`FubonNeo.2.5.0.nupkg` 內的 `runtimes/<rid>/native/`），下載頁：
https://www.fbs.com.tw/TradeAPI/docs/download/download-sdk

| 目錄 | 檔案 | 來源 |
|---|---|---|
| `linux-x64/` | `libfubon.so` | C# 套件 `runtimes/linux-x64/native/` |
| `linux-arm64/` | `libfubon.so` | C# 套件 `runtimes/linux-arm64/native/` |
| `osx-x64/` | `libfubon.dylib` | C# 套件 `runtimes/osx-x64/native/` |
| `osx-arm64/` | `libfubon.dylib` | C# 套件 `runtimes/osx-arm64/native/` |
| `win-x64/` | `fubon.dll` | C# 套件 `runtimes/win-x64/native/` |
| `win-x64/` | `fubon.lib` | 官方 C++ SDK 套件 v2.5.0 `bindings/`（MSVC import library，匯出符號與 DLL 相同） |
| `win-x86/` | `fubon.dll` | C# 套件 `runtimes/win-x86/native/` |

雜湊見 `SHA256SUMS`（`sha256sum -c vendor/SHA256SUMS` 可驗證）。

## 授權 caveat

官方套件內**沒有 LICENSE 檔**；C++/Go README 僅寫「請參考主專案的授權條款」。
本 package 為個人使用而抽取原生庫；若要隨產品散布（例如多用戶服務），
請先向富邦證券確認授權範圍。本目錄檔案的權利屬於富邦證券。

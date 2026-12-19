# C# parity harness (Fubon Neo API v2.5.0)

Reflection dump + pure-function parity values from the **official C# package**,
for the Rust port in `~/workspace/projects/fubon-neo-rs/`. The C# binding is a
UniFFI-generated wrapper over the same native `libfubon.so` core, so its
public API surface, checksums, serialization bytes and pure-function outputs
are the reference the Rust package must match 1:1.

## How to rerun

Requires `dotnet-sdk-8.0` (installed via apt) and network access to nuget.org
for the three dependencies declared in the official `FubonNeo` nuspec
(`Microsoft.AspNetCore.WebUtilities`, `StandardSocketsHttpHandler`,
`System.Threading.Channels`). The SDK itself is **not** downloaded: the
project references the already-unpacked official package under
`~/workspace/research/fubon-neo-2.5.0/extracted/csharp/FubonNeo.2.5.0_unpacked/`
(`lib/net6.0/FubonNeo.dll` + `runtimes/linux-x64/native/libfubon.so`, copied
to the output directory).

```sh
cd ~/workspace/projects/fubon-neo-rs/tools/csharp-parity
dotnet run --project CsharpParity.csproj -- .
```

The argument is the output directory (default: current directory). Outputs
are written next to the sources when run as above. `bin/` and `obj/` are
build artifacts; the native core also writes a `log/` directory in the
current working directory when `FubonSDK` is constructed.

Environment knobs:

- `FUBON_PARITY_SKIP_SDK=1` — skip constructing `FubonSDK` (and the
  make_modify / convert_symbol / realtime_ws_url cases that need it);
  reflection, checksums, market-data and golden-bytes output still run.

## Safety

- **No login, no orders, no credentials, no connection to any trading or
  market-data host.**
- `FubonCore`/`FubonSDK` **connect at construction time** (verified: the
  native core sends a WebSocket handshake to the constructor URL and panics
  with `WebSocket protocol error: Handshake not finished` if it fails).
  The harness therefore constructs `new FubonSDK(30UL, 3L, "ws://127.0.0.1:<port>/TASP/XCPXWS")`
  against an in-process mock WebSocket server on loopback, records the
  handshake/frames the core sends, and only calls locally-computed pure
  functions (`MakeModify*Obj`, `ConvertSymbol`, `RealtimeWsUrl`) on it.
  The default constructor is never executed (it would connect to the real
  host); its defaults are read from IL instead.
- REST endpoint shapes are captured with an intercepting
  `HttpMessageHandler` that answers locally; requests never leave the
  process. The dummy literal `"PARITY-TOKEN"` is used only to satisfy
  non-empty-token validation and to reveal the auth header form.
- The market-data WebSocket client is only constructed, never `Connect()`ed
  to a real host. A loopback capture is attempted, but in this VM managed
  TCP connections are intercepted by network policy
  (`muse: Other TCP connections is turned off...`), so exact WS wire JSON
  is **unverified** here; IL string constants + `EventName` constants are
  recorded as structural evidence instead. On an unrestricted machine the
  same harness records the exact frames.
- Ambient `*_proxy` environment variables are cleared in-process so nothing
  can be rerouted off-machine.

## Outputs

| File | Contents |
|---|---|
| `api-surface.json` / `.txt` | Every public type of `FubonNeo.dll` (namespace, kind, base, interfaces), declared public constructors/methods/properties/fields/events with parameter types and default values, inherited public members (e.g. `FubonSDK.Login` from `FubonCore`), enum variants with numeric values. |
| `marketdata-api.json` / `.txt` | Market-data subset: `FugleMarketData.*` + `FubonSDK`/`MarketData`/`FugleRealtime`, REST endpoint counts per namespace, WebSocket method list, QueryModels type count, default-constructed query-model instances. |
| `marketdata-pure.json` | Pure-function cases: `WebsocketVersion` (supported versions, latest/resolve incl. errors), `WebsocketBaseUrl.ValidateBaseUrl`/`WithVersion`, internal `BuildStreamingUrl`, factory/`MarketData` construction URIs per mode/version/baseUrl, query-string encoding for every concrete query model (default + fixed values) and every query-enum variant, REST endpoint capture (method + URI + headers for all 32 endpoints), `SpeedModeGuard` probes, `EventName` constants, IL string constants, WS loopback capture attempt, auth evidence, `FubonSDK` IL probe (constructor defaults, `RegisterCallback`/`InitRealtime` wiring, `SDKCallback` adapter), unverified list. |
| `parity-values.json` | Native-core pure functions: `FugleRealtime` URLs, `FubonSDK` construction against the local mock (handshake frames, sub-object types, `On*` delegate targets), `MakeModifyPriceObj`/`MakeModifyQuantityObj`/`MakeModifyLotObj` with full fixed inputs and outputs, `ConvertSymbol` attempts, `RealtimeWsUrl` modes, golden serialization bytes via internal `FfiConverter*.Write` (input, allocation size, hex, read-back). |
| `checksums.json` | `ffi_fubon_uniffi_contract_version` and every `uniffi_fubon_checksum_*` value, P/Invoked directly from `libfubon.so` (export list copied from the official C++ `fubon_scaffolding.hpp`). |
| `internal-inventory.txt` | Non-public types of interest: UniFFI converters, `BigEndianStream`, non-public members of market-data types, all non-public top-level type names. |

## Key findings (v2.5.0, this run)

- Public API: 295 public types (incl. nested), 234 constructors, 929 declared
  public methods, 802 properties, 348 fields.
- `FubonSDK` constructors: `()`, `(string url)`,
  `(ulong pongInteval, long missedCount, string url)` — no parameter
  defaults. IL shows `()` and `(url)` pass `null` pong/missed (and `null`
  url for `()`) to `FubonCore(ulong?, long?, string?)`; the core picks
  defaults. (The C++ `sdk.hpp` wrapper instead passes `30, 3`.)
- `Stock`/`Accounting`/`FutOpt`/`FutOptAccounting` are get-only properties
  populated from `FubonCore.GetRef()` in every constructor; `MarketData` is
  a public field, `null` until `InitRealtime`. `OnOrder`/`OnOrderChanged`/
  `OnFilled`/`OnFutoptOrder`/`OnFutoptOrderChanged`/`OnFutoptFilled`/
  `OnEvent` are public `Action<...>` fields pre-initialized to no-op
  delegates. Each constructor registers an internal `SDKCallback(this)`
  adapter (implements the public `Callback` interface) via
  `InnerRegisterCallback`; the adapter forwards to the `On*` fields.
  `RegisterCallback(Callback)` does **not** re-register with the core — it
  `Delegate.Combine`s the callback's methods onto the `On*` fields.
- `InitRealtime(Mode mode = Mode.Speed, WebsocketVersionOptions versions = null, string baseUrl = null)`:
  IL shows it validates `baseUrl`, calls `ExchangeRealtimeToken()`, derives
  the streaming base URL via `RealtimeWsUrl("speed"|"normal")`, and sets
  `MarketData = new MarketData(token, mode, versions, baseUrl)`. Not called
  here (needs login/token exchange).
- UniFFI contract version **26**; **106** checksum exports, none missing.
- Market data: 85 public types in the subset; **32 REST endpoint methods**
  (Stock: Intraday 6, Technical 5, Ownership 4, CorporateActions 3,
  Snapshot 3, History 2; FutureOption: Intraday 7, Historical 2);
  **12 declared WebSocket methods** (base `Connect`/`Disconnect`/`Ping`/
  `Unsubscribe`×3, `Subscribe`×3 per client); **54 QueryModels types**.
- REST auth: header `X-SDK-TOKEN: <token>` on every request, base
  `https://api.fugle.tw/marketdata/`, paths under `v1.0/stock/...` and
  `v1.0/futopt/...` (full list in `marketdata-pure.json`).
- WS versions: stock `v1.0` only; futopt `v1.0`, `v1.1` (latest `v1.1`).
  Speed base `wss://express.fugle.tw/marketdata`, Normal base
  `wss://fubon-api.fugle.tw/marketdata`; streaming URL is
  `<base>/<version>/<stock|futopt>/streaming`. `ValidateBaseUrl` requires
  `wss://` and rejects any `/vX.Y` version segment; note the factory path
  does not validate the scheme (an `https://` baseUrl is accepted verbatim)
  but does reject version segments via `WithVersion`.
- WS auth is a message, not a header: `{"event":"auth","data":{"sdkToken":...}}`
  per IL strings; subscribe/unsubscribe/ping use `{"event":...,"data":{...}}`
  with `channel`/`symbol(s)`/`intradayOddLot`/`afterHours`/`id(s)`/`state`
  keys. Exact wire JSON unverified (loopback blocked, see Safety).
- `SpeedModeGuard`: subscribing `Candles` or `Aggregates` in speed mode
  throws `Not allow to subscribe aggregates and candles in speed mode`
  (both stock and futopt clients).
- Golden bytes are obtainable: internal `FfiConverter*` types expose public
  `Write(value, BigEndianStream)` / `Read` / `AllocationSize` and a static
  `INSTANCE`; see `parity-values.json` (string, `Account`, `OrderResult`,
  `FutOptOrderResult`, enum, optional, sequence, `ModifyPrice`).

## Unverified / not called

- Login family (`Login`/`DmaLogin`/`ApikeyLogin`/`ApikeyDmaLogin`),
  `Logout`, `ExchangeRealtimeToken`, `RecoverEventData`, `InitRealtime`,
  and every trading/accounting method other than `MakeModify*Obj` /
  `ConvertSymbol` / `RealtimeWsUrl` — all need login and/or a real host.
- `ConvertSymbol` success path: every tried input (stock codes, `TXF`,
  Chinese product names, `TXFL6`, …) returned `Symbol Name error` (or
  `expiry_date format error, should be YYYYMM` for bad dates); the valid
  accounting-symbol format is still unknown. Attempts and errors are
  recorded in `parity-values.json`.
- Exact WebSocket wire JSON and server responses beyond the
  `{"event":"authenticated"` marker (loopback capture blocked by VM network
  policy for managed TCP; native-core loopback works).
- REST behavior against a real host (only request shape captured locally).
- Default-constructor runtime behavior against the real host (by design).

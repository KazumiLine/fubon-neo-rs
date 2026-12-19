// Market-data (Fugle) layer inventory + pure-function parity.
//
// Safety: no login, no real token, no connection to any market-data or
// trading host. REST endpoint shapes are captured with an intercepting
// HttpMessageHandler that answers locally, so requests never leave the
// process. WebSocket clients are only constructed (never Connect()ed)
// with loopback URLs and an empty token, except where noted.

using System.Net;
using System.Reflection;
using System.Text;
using System.Text.Json;

internal static partial class Program
{
    private static bool IsMarketDataType(Type t) =>
        (t.Namespace ?? "").StartsWith("FugleMarketData")
        || t.FullName == "FubonNeo.Sdk.MarketData"
        || t.FullName == "FubonNeo.Sdk.FubonSDK"
        || t.FullName == "FubonNeo.Sdk.FugleRealtime";

    // ------------------------------------------------------------ API dump

    private static void DumpMarketDataApi(Assembly asm, string outDir)
    {
        var subset = ApiEntries.Where(e => IsMarketDataType(e.Type)).ToList();

        // REST endpoint methods: Task<HttpResponseMessage> methods declared on
        // HttpClient sub-clients, counted per namespace.
        var restByNs = new Dictionary<string, object>();
        int restTotal = 0;
        foreach (var g in subset.Where(e => (e.Type.Namespace ?? "").StartsWith("FugleMarketData.HttpClient"))
                     .GroupBy(e => e.Type.Namespace).OrderBy(g => g.Key, StringComparer.Ordinal))
        {
            var methods = g.SelectMany(e => e.Type.GetMethods(DeclaredPublic)
                    .Where(m => !m.IsSpecialName
                                && m.ReturnType == typeof(Task<HttpResponseMessage>))
                    .Select(m => e.Type.FullName + "." + m.Name))
                .OrderBy(s => s, StringComparer.Ordinal).ToList();
            if (methods.Count == 0) continue;
            restByNs[g.Key] = new Dictionary<string, object>
            {
                ["count"] = methods.Count, ["methods"] = methods,
            };
            restTotal += methods.Count;
        }

        // WebSocket methods declared on the WS client types.
        var wsMethods = subset
            .Where(e => e.Type.Namespace == "FugleMarketData.WebsocketClient"
                        && e.Type.Name.Contains("Client") && !e.Type.Name.Contains("Factory"))
            .SelectMany(e => e.Type.GetMethods(DeclaredPublic)
                .Where(m => !m.IsSpecialName)
                .Select(m => (object)new Dictionary<string, object>
                {
                    ["declaringType"] = e.Type.FullName,
                    ["name"] = m.Name,
                    ["returnType"] = TypeName(m.ReturnType),
                    ["parameters"] = m.GetParameters().Select(ParamJson).ToList(),
                }))
            .ToList();

        var queryModels = subset
            .Where(e => (e.Type.Namespace ?? "").StartsWith("FugleMarketData.QueryModels"))
            .ToList();

        // Default-constructed query-model instances (property defaults).
        var defaults = new Dictionary<string, object>();
        foreach (var e in queryModels.Where(e => !e.Type.IsAbstract && !e.Type.IsEnum && !e.Type.IsInterface))
        {
            defaults[e.Type.FullName] = Case(e.Type.FullName, () =>
            {
                object inst = ConstructDefault(e.Type);
                return new Dictionary<string, object>
                {
                    ["constructedVia"] = "parameterless or all-defaults constructor",
                    ["properties"] = ValueJson(inst),
                    ["toQueryStringEmpty"] = CallToQueryString(inst, ""),
                };
            });
        }

        var root = new Dictionary<string, object>
        {
            ["assembly"] = asm.FullName,
            ["summary"] = new Dictionary<string, object>
            {
                ["marketDataPublicTypes"] = subset.Count,
                ["restEndpointMethodsTotal"] = restTotal,
                ["restEndpointMethodsByNamespace"] = restByNs,
                ["websocketMethodsDeclared"] = wsMethods.Count,
                ["websocketMethods"] = wsMethods,
                ["queryModelTypesTotal"] = queryModels.Count,
                ["queryModelTypesByNamespace"] = queryModels
                    .GroupBy(e => e.Type.Namespace).OrderBy(g => g.Key, StringComparer.Ordinal)
                    .ToDictionary(g => g.Key, g => (object)g.Count()),
                ["structure"] = new Dictionary<string, object>
                {
                    ["FubonNeo.Sdk.FubonSDK.MarketData"] = "field FubonNeo.Sdk.MarketData (null until InitRealtime)",
                    ["FubonNeo.Sdk.MarketData.RestClient"] = "FugleMarketData.HttpClient.FugleHttpClientFactory { Stock: FugleStockHttpClient, FutureOption: FugleFutOptHttpClient }",
                    ["FubonNeo.Sdk.MarketData.WebSocketClient"] = "FugleMarketData.WebsocketClient.FugleWebsocketClientFactory { Stock: FugleWebsocketStockClient, FutureOption: FugleWebsocketFutOptClient }",
                },
            },
            ["queryModelDefaultInstances"] = defaults,
            ["types"] = subset.Select(e => e.Entry).ToList(),
        };
        File.WriteAllText(Path.Combine(outDir, "marketdata-api.json"),
            JsonSerializer.Serialize(root, JsonOpts));

        var txt = new StringBuilder();
        txt.AppendLine("Fugle market-data public API (subset of api-surface, incl. FubonSDK/MarketData/FugleRealtime)");
        txt.AppendLine($"Types: {subset.Count}; REST endpoint methods: {restTotal}; WS declared methods: {wsMethods.Count}; QueryModels types: {queryModels.Count}");
        txt.AppendLine();
        foreach (var e in subset) txt.Append(e.Text);
        File.WriteAllText(Path.Combine(outDir, "marketdata-api.txt"), txt.ToString());
        Console.WriteLine($"marketdata-api: types={subset.Count} rest={restTotal} ws={wsMethods.Count} queryModels={queryModels.Count}");
    }

    private static object ConstructDefault(Type t)
    {
        var ctor = t.GetConstructors()
            .Where(c => c.GetParameters().All(p => p.HasDefaultValue))
            .OrderBy(c => c.GetParameters().Length).FirstOrDefault()
            ?? throw new Exception("no parameterless/all-defaults ctor on " + t.FullName);
        return ctor.Invoke(ctor.GetParameters().Select(p =>
            p.DefaultValue is DBNull or Missing ? null : p.DefaultValue).ToArray());
    }

    private static object CallToQueryString(object inst, string uri)
    {
        var m = inst.GetType().GetMethods(BindingFlags.Public | BindingFlags.Instance)
            .FirstOrDefault(x => x.Name == "ToQueryString" && x.GetParameters().Length == 1);
        if (m == null) return "<no ToQueryString method>";
        try { return m.Invoke(inst, new object[] { uri }); }
        catch (Exception ex) { return "<error: " + (ex.InnerException ?? ex).GetType().Name + ": " + (ex.InnerException ?? ex).Message + ">"; }
    }

    // --------------------------------------------------------- pure values

    private sealed class CaptureHandler : HttpMessageHandler
    {
        public readonly List<Dictionary<string, object>> Requests = new();
        protected override async Task<HttpResponseMessage> SendAsync(
            HttpRequestMessage request, CancellationToken cancellationToken)
        {
            var headers = new Dictionary<string, object>();
            foreach (var h in request.Headers) headers[h.Key] = string.Join(", ", h.Value);
            if (request.Content != null)
                foreach (var h in request.Content.Headers) headers[h.Key] = string.Join(", ", h.Value);
            Requests.Add(new Dictionary<string, object>
            {
                ["httpMethod"] = request.Method.Method,
                ["absoluteUri"] = request.RequestUri?.AbsoluteUri,
                ["headers"] = headers,
                ["body"] = request.Content == null ? null
                    : await request.Content.ReadAsStringAsync(cancellationToken),
            });
            // Answered locally; nothing leaves the process.
            return new HttpResponseMessage(HttpStatusCode.OK)
            {
                Content = new StringContent("{}", Encoding.UTF8, "application/json"),
                RequestMessage = request,
            };
        }
    }

    private static object SampleValue(Type t, string paramName)
    {
        var underlying = Nullable.GetUnderlyingType(t) ?? t;
        if (underlying == typeof(string))
            return paramName switch
            {
                "symbol" => "2330",
                "product" => "TXF",
                "industry" => "a b&c=d",
                "contractMonth" => "202612",
                _ => "parity",
            };
        if (underlying == typeof(bool)) return true;
        if (underlying == typeof(int)) return 5;
        if (underlying == typeof(long)) return 5L;
        if (underlying == typeof(decimal)) return 12.5m;
        if (underlying == typeof(double)) return 12.5;
        if (underlying == typeof(DateTime)) return new DateTime(2026, 12, 1);
        if (underlying.IsEnum)
        {
            var values = Enum.GetValues(underlying).Cast<object>().ToList();
            // Prefer a non-zero variant so encoding is visible, else first.
            return values.FirstOrDefault(v => Convert.ToInt64(v) != 0) ?? values[0];
        }
        return null;
    }

    // Fixed-value query-model instance: default ctor + every writable
    // property set to a fixed sample (recorded by caller via ValueJson).
    private static object FixedQueryModel(Type t)
    {
        object inst = ConstructDefault(t);
        foreach (var p in t.GetProperties(BindingFlags.Public | BindingFlags.Instance)
                     .Where(p => p.CanWrite && p.GetIndexParameters().Length == 0))
        {
            object v = SampleValue(p.PropertyType, p.Name.ToLowerInvariant());
            if (v != null) p.SetValue(inst, v);
        }
        return inst;
    }

    private static MethodInfo FindMethod(Type t, string name, int paramCount = -1) =>
        t.GetMethods(BindingFlags.Public | BindingFlags.NonPublic
                     | BindingFlags.Instance | BindingFlags.Static)
         .FirstOrDefault(m => m.Name == name && (paramCount < 0 || m.GetParameters().Length == paramCount));

    private static object InvokeStatic(MethodInfo m, params object[] args)
    {
        try { return m.Invoke(null, args); }
        catch (TargetInvocationException tie) when (tie.InnerException != null)
        {
            throw tie.InnerException;
        }
    }

    private static Dictionary<string, object> PureCase(string name, Func<object> body) => Case(name, body);

    private static void DumpMarketDataPure(Assembly asm, string outDir)
    {
        var cases = new List<object>();
        var notes = new List<string>
        {
            "No login, no real token, no connection to any market-data/trading host.",
            "REST shapes captured via an intercepting HttpMessageHandler with the dummy token string \"PARITY-TOKEN\"; requests never leave the process.",
            "WebSocket clients are constructed only (never Connect) with loopback URLs and empty token, except SpeedModeGuard probes which also use loopback + empty token.",
            "InitRealtime is NOT called: it exchanges a realtime token (network + login state).",
        };

        Type T(string full) => asm.GetType(full) ?? throw new Exception("type not found: " + full);
        var versionType = T("FugleMarketData.WebsocketClient.WebsocketVersion");
        var baseUrlType = T("FugleMarketData.WebsocketClient.WebsocketBaseUrl");
        var wsFactoryType = T("FugleMarketData.WebsocketClient.FugleWebsocketClientFactory");
        var httpFactoryType = T("FugleMarketData.HttpClient.FugleHttpClientFactory");
        var modeType = T("FugleMarketData.WebsocketModels.Mode");
        var versionsType = T("FugleMarketData.WebsocketClient.WebsocketVersionOptions");

        // SupportedVersions private static dictionary (evidence for product keys).
        Dictionary<string, string[]> supported = null;
        cases.Add(PureCase("WebsocketVersion.SupportedVersions (private static field)", () =>
        {
            var f = versionType.GetField("SupportedVersions",
                BindingFlags.NonPublic | BindingFlags.Static);
            supported = (Dictionary<string, string[]>)f.GetValue(null);
            return supported.ToDictionary(kv => kv.Key, kv => (object)kv.Value);
        }));
        var products = supported?.Keys.OrderBy(k => k, StringComparer.Ordinal).ToList()
                       ?? new List<string> { "stock", "futopt" };

        var latest = FindMethod(versionType, "LatestVersion", 1);
        var resolve = FindMethod(versionType, "ResolveVersion", 2);
        foreach (var product in products.Concat(new[] { "bogus", "", null }))
        {
            cases.Add(PureCase($"WebsocketVersion.LatestVersion({product ?? "null"}) [public static]", () =>
                InvokeStatic(latest, product)));
            foreach (var req in new string[] { null, "", "latest", "v0.0.0", "bogus" }
                         .Concat(supported != null && product != null && supported.TryGetValue(product, out var vs)
                             ? vs : Array.Empty<string>()))
            {
                cases.Add(PureCase($"WebsocketVersion.ResolveVersion({product ?? "null"}, {req ?? "null"}) [public static]", () =>
                    InvokeStatic(resolve, product, req)));
            }
        }

        var validate = FindMethod(baseUrlType, "ValidateBaseUrl", 1);
        var withVersion = FindMethod(baseUrlType, "WithVersion", 2);
        string[] baseUrls =
        {
            "wss://express.fugle.tw/marketdata",
            "wss://express.fugle.tw/marketdata/",
            "wss://fubon-api.fugle.tw/marketdata",
            "wss://express.fugle.tw/marketdata/v1.0",
            "wss://express.fugle.tw/v1.0/marketdata",
            "wss://127.0.0.1:9/marketdata",
            "ws://127.0.0.1:9/marketdata",
            "https://api.fugle.tw/marketdata",
            "http://example.com/marketdata",
            "WSS://express.fugle.tw/marketdata",
            "wss://express.fugle.tw",
            "wss://express.fugle.tw/marketdata?x=1",
            "express.fugle.tw/marketdata",
            "", null, "not a url",
        };
        foreach (var u in baseUrls)
        {
            cases.Add(PureCase($"WebsocketBaseUrl.ValidateBaseUrl({u ?? "null"}) [public static]", () =>
            {
                InvokeStatic(validate, u);
                return "<no exception>";
            }));
            cases.Add(PureCase($"WebsocketBaseUrl.WithVersion({u ?? "null"}, \"v1.0\") [public static]", () =>
                InvokeStatic(withVersion, u, "v1.0")));
        }
        foreach (var v in new string[] { null, "", "1.0", "v1", "bogus" })
        {
            cases.Add(PureCase($"WebsocketBaseUrl.WithVersion(\"wss://express.fugle.tw/marketdata\", {v ?? "null"})", () =>
                InvokeStatic(withVersion, "wss://express.fugle.tw/marketdata", v)));
        }

        // BuildStreamingUrl: internal static on the WS factory.
        var buildUrl = FindMethod(wsFactoryType, "BuildStreamingUrl", 3);
        notes.Add($"BuildStreamingUrl visibility: {(buildUrl == null ? "not found" : buildUrl.IsPublic ? "public" : buildUrl.IsAssembly ? "internal" : "private")} static {wsFactoryType.FullName}.BuildStreamingUrl(string baseUrl, string product, string requested)");
        if (buildUrl != null)
        {
            foreach (var product in products)
            foreach (var (baseUrl, req) in new (string, string)[]
            {
                (null, null), (null, "bogus"),
                ("wss://express.fugle.tw/marketdata", null),
                ("wss://express.fugle.tw/marketdata/", null),
                ("wss://express.fugle.tw/marketdata/v9.9", null),
                ("ws://127.0.0.1:9/marketdata", null),
                ("https://api.fugle.tw/marketdata", null),
            }.Concat(supported != null && supported.TryGetValue(product, out var vs)
                ? vs.Select(v => ((string)null, v)) : Enumerable.Empty<(string, string)>()))
            {
                cases.Add(PureCase(
                    $"BuildStreamingUrl({baseUrl ?? "null"}, {product}, {req ?? "null"}) [internal static]",
                    () => InvokeStatic(buildUrl, baseUrl, product, req)));
            }
        }

        // Factory construction (no Connect): resulting client URIs per mode.
        object Versions(string stock, string futopt)
        {
            object o = Activator.CreateInstance(versionsType);
            versionsType.GetProperty("Stock").SetValue(o, stock);
            versionsType.GetProperty("FutOpt").SetValue(o, futopt);
            return o;
        }
        var wsCreate = FindMethod(wsFactoryType, "Create", 4);
        foreach (var modeName in new[] { "Speed", "Normal" })
        foreach (var (label, versions, baseUrl) in new (string, object, string)[]
        {
            ("versions=null, baseUrl=null", null, null),
            ("versions={Stock=null,FutOpt=null}, baseUrl=null", Versions(null, null), null),
            ("versions={Stock=bogus,FutOpt=bogus}, baseUrl=null", Versions("bogus", "bogus"), null),
            ("versions=null, baseUrl=loopback", null, "wss://127.0.0.1:9/marketdata"),
            ("versions=null, baseUrl=versioned", null, "wss://express.fugle.tw/marketdata/v1.0"),
            ("versions=null, baseUrl=https", null, "https://api.fugle.tw/marketdata"),
        })
        {
            cases.Add(PureCase($"FugleWebsocketClientFactory.Create(\"PARITY-TOKEN\" (dummy, never connected), Mode.{modeName}, {label}) [public static, construct only]", () =>
            {
                object factory = InvokeStatic(wsCreate, "PARITY-TOKEN", Enum.Parse(modeType, modeName), versions, baseUrl);
                object stock = GetMember(factory, "Stock");
                object futopt = GetMember(factory, "FutureOption");
                return new Dictionary<string, object>
                {
                    ["stockUri"] = GetMember(stock, "Uri")?.ToString(),
                    ["stockToken"] = GetMember(stock, "Token"),
                    ["stockIsConnected"] = GetMember(stock, "IsConnected"),
                    ["futoptUri"] = GetMember(futopt, "Uri")?.ToString(),
                    ["futoptToken"] = GetMember(futopt, "Token"),
                    ["futoptIsConnected"] = GetMember(futopt, "IsConnected"),
                };
            }));
        }
        // Explicit supported-version combos.
        if (supported != null && products.Count >= 2)
        {
            foreach (var sv in supported["stock"])
            foreach (var fv in supported["futopt"])
            {
                cases.Add(PureCase(
                    $"FugleWebsocketClientFactory.Create(\"PARITY-TOKEN\" (dummy, never connected), Mode.Speed, versions={{Stock={sv},FutOpt={fv}}}, null) [construct only]",
                    () =>
                    {
                        object factory = InvokeStatic(wsCreate, "PARITY-TOKEN", Enum.Parse(modeType, "Speed"),
                            Versions(sv, fv), null);
                        return new Dictionary<string, object>
                        {
                            ["stockUri"] = GetMember(GetMember(factory, "Stock"), "Uri")?.ToString(),
                            ["futoptUri"] = GetMember(GetMember(factory, "FutureOption"), "Uri")?.ToString(),
                        };
                    }));
            }
        }

        // MarketData direct construction (empty api key, no InitRealtime).
        var marketDataType = T("FubonNeo.Sdk.MarketData");
        foreach (var modeName in new[] { "Speed", "Normal" })
        {
            cases.Add(PureCase($"new MarketData(\"PARITY-TOKEN\" dummy, Mode.{modeName}, null, null) [construct only]", () =>
            {
                object md = Activator.CreateInstance(marketDataType, "PARITY-TOKEN",
                    Enum.Parse(modeType, modeName), null, null);
                object rest = GetMember(md, "RestClient");
                object ws = GetMember(md, "WebSocketClient");
                return new Dictionary<string, object>
                {
                    ["restStockUri"] = GetMember(GetMember(rest, "Stock"), "Uri")?.ToString(),
                    ["restFutOptUri"] = GetMember(GetMember(rest, "FutureOption"), "Uri")?.ToString(),
                    ["wsStockUri"] = GetMember(GetMember(ws, "Stock"), "Uri")?.ToString(),
                    ["wsFutOptUri"] = GetMember(GetMember(ws, "FutureOption"), "Uri")?.ToString(),
                };
            }));
        }

        // Query-string encoding for every concrete query model.
        var queryCases = new List<object>();
        foreach (var t in PublicTypes(asm)
                     .Where(t => (t.Namespace ?? "").StartsWith("FugleMarketData.QueryModels")
                                 && !t.IsAbstract && !t.IsEnum && !t.IsInterface)
                     .OrderBy(t => t.FullName, StringComparer.Ordinal))
        {
            queryCases.Add(Case(t.FullName, () =>
            {
                object def = ConstructDefault(t);
                object fixedInst = FixedQueryModel(t);
                return new Dictionary<string, object>
                {
                    ["defaultProperties"] = ValueJson(def),
                    ["defaultToQueryString"] = CallToQueryString(def, ""),
                    ["fixedProperties"] = ValueJson(fixedInst),
                    ["fixedToQueryString"] = CallToQueryString(fixedInst, ""),
                    ["fixedToQueryStringWithUri"] = CallToQueryString(fixedInst, "https://example.invalid/path"),
                    ["fixedToQueryStringWithUriAndQuery"] = CallToQueryString(fixedInst, "https://example.invalid/path?x=1"),
                };
            }));
        }

        // REST endpoint capture via intercepting handler.
        var restCapture = new List<object>();
        foreach (var clientTypeName in new[]
                 {
                     "FugleMarketData.HttpClient.FugleStockHttpClient",
                     "FugleMarketData.HttpClient.FugleFutOptHttpClient",
                 })
        {
            var clientType = T(clientTypeName);
            var handler = new CaptureHandler();
            object client = Activator.CreateInstance(clientType, "PARITY-TOKEN", handler);
            restCapture.Add(new Dictionary<string, object>
            {
                ["client"] = clientTypeName,
                ["uri"] = GetMember(client, "Uri")?.ToString(),
                ["tokenProperty"] = GetMember(client, "Token"),
            });
            foreach (var field in clientType.GetFields(BindingFlags.Public | BindingFlags.Instance)
                         .OrderBy(f => f.Name, StringComparer.Ordinal))
            {
                object sub = field.GetValue(client);
                foreach (var m in sub.GetType().GetMethods(DeclaredPublic)
                             .Where(m => !m.IsSpecialName
                                         && m.ReturnType == typeof(Task<HttpResponseMessage>))
                             .OrderBy(m => m.Name, StringComparer.Ordinal))
                {
                    int before = handler.Requests.Count;
                    var entry = Case($"{clientType.Name}.{field.Name}.{m.Name}", () =>
                    {
                        var args = m.GetParameters().Select(p =>
                        {
                            if (p.ParameterType == typeof(string))
                                return SampleValue(typeof(string), p.Name);
                            if (p.ParameterType.IsEnum)
                                return Enum.GetValues(p.ParameterType).GetValue(0);
                            if ((p.ParameterType.Namespace ?? "").StartsWith("FugleMarketData.QueryModels"))
                                return FixedQueryModel(p.ParameterType);
                            return p.HasDefaultValue ? p.DefaultValue : null;
                        }).ToArray();
                        var task = (Task<HttpResponseMessage>)m.Invoke(sub, args);
                        using var resp = task.GetAwaiter().GetResult();
                        return new Dictionary<string, object>
                        {
                            ["arguments"] = m.GetParameters()
                                .Select((p, i) => new Dictionary<string, object>
                                {
                                    ["name"] = p.Name, ["type"] = TypeName(p.ParameterType),
                                    ["value"] = ValueJson(args[i]),
                                }).ToList(),
                            ["capturedRequest"] = handler.Requests.Skip(before).ToList(),
                            ["responseStatus"] = (int)resp.StatusCode,
                        };
                    });
                    restCapture.Add(entry);
                }
            }
        }

        // SpeedModeGuard probes (private; loopback URL, empty token, no Connect).
        var guardCases = new List<object>();
        foreach (var (clientName, channelName) in new[]
                 {
                     ("FugleMarketData.WebsocketClient.FugleWebsocketStockClient",
                      "FugleMarketData.WebsocketModels.StockChannel"),
                     ("FugleMarketData.WebsocketClient.FugleWebsocketFutOptClient",
                      "FugleMarketData.WebsocketModels.FutureOptionChannel"),
                 })
        {
            var ct = T(clientName);
            var channelType = T(channelName);
            var guard = FindMethod(ct, "SpeedModeGuard", 1);
            foreach (bool speed in new[] { true, false })
            foreach (var ch in Enum.GetValues(channelType))
            {
                guardCases.Add(Case(
                    $"{ct.Name}.SpeedModeGuard({channelType.Name}.{ch}) isSpeedMode={speed} [private]",
                    () =>
                    {
                        object inst = Activator.CreateInstance(ct,
                            "wss://127.0.0.1:9/marketdata", "", speed);
                        try { guard.Invoke(inst, new[] { ch }); }
                        catch (TargetInvocationException tie) when (tie.InnerException != null)
                        {
                            throw tie.InnerException;
                        }
                        return "<no exception>";
                    }));
            }
        }

        // EventName constants (internal static class).
        object eventNames = null;
        var eventNameType = asm.GetTypes().FirstOrDefault(
            t => t.FullName == "FugleMarketData.Constants.EventName");
        if (eventNameType != null)
        {
            eventNames = eventNameType
                .GetFields(BindingFlags.Public | BindingFlags.NonPublic
                           | BindingFlags.Static | BindingFlags.DeclaredOnly)
                .ToDictionary(f => f.Name, f => (object)new Dictionary<string, object>
                {
                    ["type"] = TypeName(f.FieldType),
                    ["visibility"] = f.IsPublic ? "public" : f.IsAssembly ? "internal" : "private",
                    ["value"] = f.IsLiteral ? f.GetRawConstantValue() : ValueJson(f.GetValue(null)),
                });
        }

        var root = new Dictionary<string, object>
        {
            ["safety"] = "Reflection + pure functions + intercepting-handler REST capture only. No login, no real token, no external connection.",
            ["notes"] = notes,
            ["pureFunctionCases"] = cases,
            ["queryStringCases"] = queryCases,
            ["restEndpointCapture"] = restCapture,
            ["speedModeGuardCases"] = guardCases,
            ["eventNameConstants"] = eventNames,
            ["websocketLoopbackCapture"] = WsLoopbackCapture(asm),
            ["authEvidence"] = new Dictionary<string, object>
            {
                ["rest"] = "Header X-SDK-TOKEN: <token> on every captured REST request (see restEndpointCapture); no Authorization header.",
                ["websocket"] = "Auth is a WS message, not a header: IL strings show event=auth with data key sdkToken (FugleWebsocketClient.<Authenticated>b__36_0); exact frame in websocketLoopbackCapture when ok. Server success marker string: {\"event\":\"authenticated\"; auth failure marker: {\"event\":\"error\" with \"code\":1000.",
            },
            ["ilStringConstants"] = IlStringConstants(asm),
            ["enumVariantQueryCases"] = EnumVariantQueryCases(asm),
            ["fubonSdkIlProbe"] = FubonSdkIlProbe(asm),
            ["unverified"] = new List<string>
            {
                "WebSocket subscribe/auth exact wire JSON against a real host: not captured (would require connecting with a token). websocketLoopbackCapture records the exact frames the client sends to a 127.0.0.1 mock server with a dummy token; server-side responses beyond the authenticated marker are unverified.",
                "InitRealtime runtime behavior (token exchange + client construction with a real token): not called.",
                "REST behavior against a real host (status handling, response parsing): endpoints return raw HttpResponseMessage; only request shape was captured locally.",
            },
        };
        File.WriteAllText(Path.Combine(outDir, "marketdata-pure.json"),
            JsonSerializer.Serialize(root, JsonOpts));
        Console.WriteLine($"marketdata-pure: pure={cases.Count} query={queryCases.Count} rest={restCapture.Count} guard={guardCases.Count}");
    }



    // Minimal RFC6455 server on a TcpListener (HttpListener websockets are
    // not supported on Linux). Records handshake + every text frame;
    // replies the authenticated marker to the auth frame.
    private static void WsMockServer(System.Net.Sockets.TcpListener tcp, List<object> frames, bool replyAuthenticated = true)
    {
        using var client = tcp.AcceptTcpClient();
        using var stream = client.GetStream();
        // --- handshake ---
        var headerBytes = new List<byte>();
        var one = new byte[1];
        while (true)
        {
            int n = stream.Read(one, 0, 1);
            if (n == 0) return;
            headerBytes.Add(one[0]);
            int c = headerBytes.Count;
            if (c >= 4 && headerBytes[c - 4] == '\r' && headerBytes[c - 3] == '\n'
                && headerBytes[c - 2] == '\r' && headerBytes[c - 1] == '\n') break;
        }
        string headers = Encoding.ASCII.GetString(headerBytes.ToArray());
        lock (frames) frames.Add(new Dictionary<string, object> { ["handshakeRequest"] = headers });
        string key = headers.Split("\r\n")
            .FirstOrDefault(l => l.StartsWith("Sec-WebSocket-Key:", StringComparison.OrdinalIgnoreCase))
            ?.Split(':', 2)[1].Trim();
        string accept = Convert.ToBase64String(System.Security.Cryptography.SHA1.HashData(
            Encoding.ASCII.GetBytes(key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11")));
        byte[] resp = Encoding.ASCII.GetBytes(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n" +
            $"Sec-WebSocket-Accept: {accept}\r\n\r\n");
        stream.Write(resp, 0, resp.Length);

        byte[] ReadExact(int count)
        {
            var buf = new byte[count];
            int off = 0;
            while (off < count)
            {
                int n = stream.Read(buf, off, count - off);
                if (n == 0) throw new EndOfStreamException();
                off += n;
            }
            return buf;
        }
        void SendFrame(int opcode, byte[] payload)
        {
            using var ms = new MemoryStream();
            ms.WriteByte((byte)(0x80 | opcode));
            if (payload.Length < 126) ms.WriteByte((byte)payload.Length);
            else if (payload.Length <= 0xFFFF)
            {
                ms.WriteByte(126);
                ms.WriteByte((byte)(payload.Length >> 8));
                ms.WriteByte((byte)payload.Length);
            }
            else
            {
                ms.WriteByte(127);
                for (int i = 7; i >= 0; i--) ms.WriteByte((byte)((long)payload.Length >> (8 * i)));
            }
            ms.Write(payload, 0, payload.Length);
            byte[] b = ms.ToArray();
            stream.Write(b, 0, b.Length);
        }

        var message = new List<byte>();
        while (true)
        {
            byte[] h;
            try { h = ReadExact(2); } catch { return; }
            bool fin = (h[0] & 0x80) != 0;
            int opcode = h[0] & 0x0F;
            bool masked = (h[1] & 0x80) != 0;
            long len = h[1] & 0x7F;
            if (len == 126) { var e = ReadExact(2); len = (e[0] << 8) | e[1]; }
            else if (len == 127)
            {
                var e = ReadExact(8); len = 0;
                foreach (byte b in e) len = (len << 8) | b;
            }
            byte[] mask = masked ? ReadExact(4) : null;
            byte[] payload = ReadExact((int)len);
            if (masked)
                for (int i = 0; i < payload.Length; i++) payload[i] ^= mask[i % 4];
            if (opcode == 8) // close
            {
                lock (frames) frames.Add(new Dictionary<string, object>
                {
                    ["closeFramePayloadHex"] = Convert.ToHexString(payload).ToLowerInvariant(),
                    ["closeCode"] = payload.Length >= 2 ? (payload[0] << 8) | payload[1] : (int?)null,
                    ["closeReason"] = payload.Length > 2 ? Encoding.UTF8.GetString(payload, 2, payload.Length - 2) : "",
                });
                try { SendFrame(8, payload); } catch { }
                return;
            }
            if (opcode == 9) { SendFrame(10, payload); continue; } // ping -> pong
            if (opcode == 10) continue; // pong
            message.AddRange(payload);
            if (!fin) continue;
            string text = Encoding.UTF8.GetString(message.ToArray());
            message.Clear();
            lock (frames) frames.Add(new Dictionary<string, object>
                { ["frameOpcode"] = opcode, ["text"] = text });
            if (replyAuthenticated && text.Contains("\"auth\""))
                SendFrame(1, Encoding.UTF8.GetBytes("{\"event\":\"authenticated\",\"data\":{}}"));
        }
    }

    // Exact WS frames captured against a 127.0.0.1 mock server (dummy token,
    // no external connection). Server replies only the authenticated marker
    // the client waits for ({"event":"authenticated",...} per IL strings).
    private static object WsLoopbackCapture(Assembly asm)
    {
        return Case("WS loopback capture (127.0.0.1 mock, dummy token)", () =>
        {
            var frames = new List<object>();
            var events = new List<object>();
            var tcp = new System.Net.Sockets.TcpListener(IPAddress.Loopback, 0);
            tcp.Start();
            int port = ((IPEndPoint)tcp.LocalEndpoint).Port;
            try
            {
                var serverTask = Task.Run(() => WsMockServer(tcp, frames));

                Type T(string full) => asm.GetType(full);
                var stockClientType = T("FugleMarketData.WebsocketClient.FugleWebsocketStockClient");
                var stockChannelType = T("FugleMarketData.WebsocketModels.StockChannel");
                var stockParamsType = T("FugleMarketData.WebsocketModels.StockSubscribeParams");
                object client = Activator.CreateInstance(stockClientType,
                    $"ws://127.0.0.1:{port}/marketdata/v1.0/stock/streaming", "PARITY-TOKEN", false);
                foreach (var ev in new[] { "OnConnected", "OnDisconnected", "OnMessage", "OnError", "OnClose" })
                {
                    var f = client.GetType().GetField(ev,
                        BindingFlags.Public | BindingFlags.Instance)
                        ?? client.GetType().BaseType.GetField(ev, BindingFlags.Public | BindingFlags.Instance);
                    f.SetValue(client, new Action<string>(msg =>
                        events.Add(new Dictionary<string, object> { ["callback"] = ev, ["message"] = msg })));
                }
                async Task RunClient()
                {
                    var connect = (ValueTask)Call(client, "Connect", 5000, false);
                    await connect;
                    await (ValueTask)Call(client, "Subscribe",
                        Enum.Parse(stockChannelType, "Trades"), new[] { "2330", "2317" });
                    await (ValueTask)Call(client, "Subscribe",
                        Enum.Parse(stockChannelType, "Books"), "2330");
                    object param = Activator.CreateInstance(stockParamsType);
                    stockParamsType.GetProperty("Symbols").SetValue(param, new[] { "2330" });
                    stockParamsType.GetProperty("IntradayOddLot").SetValue(param, true);
                    await (ValueTask)Call(client, "Subscribe",
                        Enum.Parse(stockChannelType, "Aggregates"), param);
                    await (ValueTask)Call(client, "Ping", "ping");
                    await (ValueTask)Call(client, "Unsubscribe", "channel-id-1");
                    await (ValueTask)Call(client, "Unsubscribe", new[] { "id-a", "id-b" });
                    object unsub = Activator.CreateInstance(
                        T("FugleMarketData.WebsocketModels.UnsubscribeParams"));
                    unsub.GetType().GetProperty("ChannelId").SetValue(unsub, "channel-id-2");
                    unsub.GetType().GetProperty("ChannelIds").SetValue(unsub, new[] { "id-c" });
                    await (ValueTask)Call(client, "Unsubscribe", unsub);
                    await (Task)Call(client, "Disconnect", "Disconnect");
                }
                var clientTask = RunClient();
                if (!clientTask.Wait(TimeSpan.FromSeconds(20)))
                    throw new TimeoutException("loopback client sequence timed out after 20s");
                clientTask.GetAwaiter().GetResult();
                serverTask.Wait(TimeSpan.FromSeconds(5));
                return new Dictionary<string, object>
                {
                    ["server"] = $"ws://127.0.0.1:{port}/marketdata/v1.0/stock/streaming (mock, this process)",
                    ["framesReceivedByMockServer"] = frames,
                    ["clientCallbacks"] = events,
                };
            }
            finally { tcp.Stop(); }
        });
    }

    // String literals (ldstr) per method for market-data types: evidence for
    // path templates, header names, JSON keys and event names.
    private static object IlStringConstants(Assembly asm)
    {
        var result = new Dictionary<string, object>();
        var types = asm.GetTypes()
            .Where(t => (t.Namespace ?? "").StartsWith("FugleMarketData")
                        || t.FullName == "FubonNeo.Sdk.MarketData"
                        || t.FullName == "FubonNeo.Sdk.FubonSDK")
            .OrderBy(t => t.FullName, StringComparer.Ordinal);
        foreach (var t in types)
        {
            var perMethod = new Dictionary<string, object>();
            var allTypes = new List<Type> { t };
            allTypes.AddRange(t.GetNestedTypes(BindingFlags.Public | BindingFlags.NonPublic));
            foreach (var nt in allTypes)
            foreach (var m in nt.GetMethods(BindingFlags.Public | BindingFlags.NonPublic
                                            | BindingFlags.Instance | BindingFlags.Static
                                            | BindingFlags.DeclaredOnly))
            {
                var body = m.GetMethodBody();
                if (body == null) continue;
                byte[] il = body.GetILAsByteArray();
                if (il == null) continue;
                var strings = new List<string>();
                for (int i = 0; i + 4 < il.Length; i++)
                {
                    if (il[i] != 0x72) continue; // ldstr
                    int token = BitConverter.ToInt32(il, i + 1);
                    try
                    {
                        string s = nt.Module.ResolveString(token);
                        if (!strings.Contains(s)) strings.Add(s);
                    }
                    catch { /* not a string token */ }
                }
                if (strings.Count > 0)
                    perMethod[(nt == t ? "" : nt.Name + ".") + m.Name] = strings;
            }
            if (perMethod.Count > 0) result[t.FullName] = perMethod;
        }
        return result;
    }
}

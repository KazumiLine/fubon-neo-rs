// Pure-function parity cases against the native core (libfubon.so) via the
// official C# binding. No login, no orders, no credentials, no network:
// the single FubonSDK instance is constructed with ws://127.0.0.1:9/ and
// only locally-computed functions (make_modify_*_obj, convert_symbol,
// realtime_ws_url) are called on it.

using System.Reflection;

internal static partial class Program
{
    private static object EnumVal(Assembly asm, string typeName, string variant)
    {
        var t = asm.GetType("FubonNeo.Sdk." + typeName) ?? FindType(asm, typeName)
                ?? throw new Exception("enum not found: " + typeName);
        return Enum.Parse(t, variant);
    }

    // Construct a UniFFI record by constructor-parameter name.
    private static object MakeRecord(Assembly asm, string typeName, Dictionary<string, object> values)
    {
        var t = FindType(asm, typeName) ?? throw new Exception("type not found: " + typeName);
        var ctor = t.GetConstructors().OrderByDescending(c => c.GetParameters().Length).First();
        var args = ctor.GetParameters().Select(p =>
            values.TryGetValue(p.Name, out var v) ? v
            : throw new Exception($"{typeName}: missing fixed value for ctor param '{p.Name}'")).ToArray();
        return ctor.Invoke(args);
    }

    private static object FixedOrderResult(Assembly asm)
    {
        var detail = MakeRecord(asm, "OrderDetail", new()
        {
            ["functionType"] = 1, ["modifiedTime"] = "09:31:00", ["beforeQty"] = 2000L,
            ["afterQty"] = 1000L, ["beforePrice"] = 999.0, ["afterPrice"] = 1000.0,
            ["filledMoney"] = 1000000.0, ["status"] = 10, ["errMsg"] = null,
        });
        var details = (System.Collections.IList)Activator.CreateInstance(
            typeof(List<>).MakeGenericType(FindType(asm, "OrderDetail")));
        details.Add(detail);
        return MakeRecord(asm, "OrderResult", new()
        {
            ["functionType"] = 1, ["date"] = "2026-12-19", ["seqNo"] = "SEQ001",
            ["branchNo"] = "6460", ["account"] = "1234567", ["orderNo"] = "A0001",
            ["assetType"] = 0, ["market"] = "TSE",
            ["marketType"] = EnumVal(asm, "MarketType", "Common"),
            ["stockNo"] = "2330", ["buySell"] = EnumVal(asm, "BsAction", "Buy"),
            ["priceType"] = EnumVal(asm, "PriceType", "Limit"), ["price"] = 1000.0,
            ["quantity"] = 2000L, ["timeInForce"] = EnumVal(asm, "TimeInForce", "Rod"),
            ["orderType"] = EnumVal(asm, "OrderType", "Stock"), ["isPreOrder"] = false,
            ["status"] = 10, ["afterPriceType"] = EnumVal(asm, "PriceType", "Limit"),
            ["afterPrice"] = 1005.0, ["unit"] = 1, ["afterQty"] = 1000,
            ["filledQty"] = 1000, ["filledMoney"] = 1000000L, ["beforeQty"] = 2000,
            ["beforePrice"] = 999.0, ["userDef"] = "parity", ["lastTime"] = "09:30:00",
            ["errorMessage"] = null, ["details"] = details,
        });
    }

    private static object FixedFutOptOrderResult(Assembly asm)
    {
        var detail = MakeRecord(asm, "FutOptOrderDetail", new()
        {
            ["functionType"] = 1, ["modifiedTime"] = "09:31:00", ["beforeLot"] = 3L,
            ["afterLot"] = 2L, ["beforePrice"] = 100.0, ["afterPrice"] = 100.5,
            ["filledMoney"] = 201000.0, ["errorMessage"] = null, ["status"] = 10,
            ["errMsg"] = null,
        });
        var details = (System.Collections.IList)Activator.CreateInstance(
            typeof(List<>).MakeGenericType(FindType(asm, "FutOptOrderDetail")));
        details.Add(detail);
        return MakeRecord(asm, "FutOptOrderResult", new()
        {
            ["functionType"] = 1, ["date"] = "2026-12-19", ["seqNo"] = "FSEQ01",
            ["branchNo"] = "6460", ["account"] = "7654321", ["orderNo"] = "F0001",
            ["assetType"] = 0, ["market"] = "TAIFEX",
            ["marketType"] = EnumVal(asm, "FutOptMarketType", "Future"),
            ["symbol"] = "TXF202612", ["unit"] = 1, ["currency"] = "TWD",
            ["expiryDate"] = "202612", ["strikePrice"] = 23000.0,
            ["callPut"] = EnumVal(asm, "CallPut", "Call"),
            ["buySell"] = EnumVal(asm, "BsAction", "Buy"),
            ["symbolLeg2"] = null, ["expiryDateLeg2"] = null, ["strikePriceLeg2"] = null,
            ["callPutLeg2"] = null, ["buySellLeg2"] = null,
            ["priceType"] = EnumVal(asm, "FutOptPriceType", "Limit"), ["price"] = 100.5,
            ["afterPrice"] = 101.0, ["lot"] = 3L, ["afterLot"] = 2,
            ["timeInForce"] = EnumVal(asm, "TimeInForce", "Rod"),
            ["orderType"] = EnumVal(asm, "FutOptOrderType", "New"), ["status"] = 10,
            ["isPreOrder"] = false,
            ["afterPriceType"] = EnumVal(asm, "FutOptPriceType", "Limit"),
            ["filledLot"] = 1, ["filledMoney"] = 100500.0, ["beforeLot"] = 3,
            ["beforePrice"] = 100.0, ["userDef"] = "parity-fo", ["lastTime"] = "09:30:00",
            ["errorMessage"] = null, ["details"] = details,
        });
    }

    private static object MakeAccountList(Assembly asm, object first)
    {
        var list = (System.Collections.IList)Activator.CreateInstance(
            typeof(List<>).MakeGenericType(FindType(asm, "Account")));
        list.Add(first);
        list.Add(MakeRecord(asm, "Account", new()
        {
            ["name"] = "second", ["branchNo"] = "6461", ["account"] = "7654321", ["accountType"] = "F",
        }));
        return list;
    }

    private static void AddSdkParityCases(Assembly asm, List<object> cases, List<string> notes)
    {
        object sdk = null;
        if (Environment.GetEnvironmentVariable("FUBON_PARITY_SKIP_SDK") == "1")
        {
            notes.Add("FUBON_PARITY_SKIP_SDK=1: FubonSDK construction and dependent cases skipped this run.");
        }
        else
        {
            // FubonCore connects at construction time (verified: it sends a
            // WebSocket handshake to the given URL and panics if the
            // handshake fails). Point it at an in-process 127.0.0.1 mock
            // WS server; never at a real trading host.
            var mockFrames = new List<object>();
            var tcp = new System.Net.Sockets.TcpListener(System.Net.IPAddress.Loopback, 0);
            tcp.Start();
            int port = ((System.Net.IPEndPoint)tcp.LocalEndpoint).Port;
            string url = $"ws://127.0.0.1:{port}/TASP/XCPXWS";
            var serverTask = Task.Run(() => WsMockServer(tcp, mockFrames, replyAuthenticated: false));
            cases.Add(Case($"FubonSDK construction against local mock {url} (no login)", () =>
            {
                var t = FindType(asm, "FubonSDK");
                var sw = System.Diagnostics.Stopwatch.StartNew();
                var ctorTask = Task.Run(() => Activator.CreateInstance(t, 30UL, 3L, url));
                if (!ctorTask.Wait(TimeSpan.FromSeconds(20)))
                    throw new TimeoutException("FubonSDK construction did not finish within 20s against local mock");
                sdk = ctorTask.GetAwaiter().GetResult();
                var d = new Dictionary<string, object>
                {
                    ["constructedVia"] = $"new FubonSDK(30UL, 3L, \"{url}\")",
                    ["elapsedMs"] = sw.ElapsedMilliseconds,
                    ["Stock"] = GetMember(sdk, "Stock")?.GetType().FullName,
                    ["Accounting"] = GetMember(sdk, "Accounting")?.GetType().FullName,
                    ["FutOpt"] = GetMember(sdk, "FutOpt")?.GetType().FullName,
                    ["FutOptAccounting"] = GetMember(sdk, "FutOptAccounting")?.GetType().FullName,
                    ["MarketDataBeforeInitRealtime"] = GetMember(sdk, "MarketData")?.GetType().FullName,
                    ["mockServerFrames"] = mockFrames.ToList(),
                };
                foreach (var f in new[] { "OnOrder", "OnOrderChanged", "OnFilled", "OnFutoptOrder", "OnFutoptOrderChanged", "OnFutoptFilled", "OnEvent" })
                {
                    var del = GetMember(sdk, f) as Delegate;
                    d[f] = del == null ? null : new Dictionary<string, object>
                    {
                        ["delegateType"] = del.GetType().FullName,
                        ["targetType"] = del.Target?.GetType().FullName,
                        ["method"] = del.Method.DeclaringType.FullName + "." + del.Method.Name,
                        ["invocationListLength"] = del.GetInvocationList().Length,
                    };
                }
                return d;
            }));
            // Keep mock + sdk alive for the pure-function cases below; they
            // are torn down after the golden-bytes cases.
            SdkMock = (tcp, serverTask, mockFrames, url);
        }
        if (sdk == null)
        {
            notes.Add("No FubonSDK instance (construction skipped or failed against local mock): make_modify/convert_symbol/realtime_ws_url cases are unverified this run; golden-bytes cases still run.");
            AddGoldenCases(asm, cases, null, null);
            return;
        }

        object stock = GetMember(sdk, "Stock");
        object futopt = GetMember(sdk, "FutOpt");
        object order = FixedOrderResult(asm);
        object foOrder = FixedFutOptOrderResult(asm);

        Dictionary<string, object> Io(object input, object output) => new()
        {
            ["input"] = ValueJson(input), ["output"] = ValueJson(output),
        };

        cases.Add(Case("Stock.MakeModifyPriceObj(order, \"1010\", PriceType.Limit)", () =>
            Io(new Dictionary<string, object> { ["order"] = order, ["price"] = "1010", ["priceType"] = EnumVal(asm, "PriceType", "Limit") },
               Call(stock, "MakeModifyPriceObj", order, "1010", EnumVal(asm, "PriceType", "Limit")))));
        cases.Add(Case("Stock.MakeModifyPriceObj(order, null, PriceType.Market)", () =>
            Io(new Dictionary<string, object> { ["order"] = order, ["price"] = null, ["priceType"] = EnumVal(asm, "PriceType", "Market") },
               Call(stock, "MakeModifyPriceObj", order, null, EnumVal(asm, "PriceType", "Market")))));
        cases.Add(Case("Stock.MakeModifyPriceObj(order, \"1010\", null)", () =>
            Io(new Dictionary<string, object> { ["order"] = order, ["price"] = "1010", ["priceType"] = null },
               Call(stock, "MakeModifyPriceObj", order, "1010", null))));
        cases.Add(Case("Stock.MakeModifyQuantityObj(order, 500)", () =>
            Io(new Dictionary<string, object> { ["order"] = order, ["quantity"] = 500L },
               Call(stock, "MakeModifyQuantityObj", order, 500L))));

        cases.Add(Case("FutOpt.MakeModifyPriceObj(order, \"101.5\", FutOptPriceType.Limit)", () =>
            Io(new Dictionary<string, object> { ["order"] = foOrder, ["price"] = "101.5", ["priceType"] = EnumVal(asm, "FutOptPriceType", "Limit") },
               Call(futopt, "MakeModifyPriceObj", foOrder, "101.5", EnumVal(asm, "FutOptPriceType", "Limit")))));
        cases.Add(Case("FutOpt.MakeModifyPriceObj(order, null, FutOptPriceType.Market)", () =>
            Io(new Dictionary<string, object> { ["order"] = foOrder, ["price"] = null, ["priceType"] = EnumVal(asm, "FutOptPriceType", "Market") },
               Call(futopt, "MakeModifyPriceObj", foOrder, null, EnumVal(asm, "FutOptPriceType", "Market")))));
        cases.Add(Case("FutOpt.MakeModifyLotObj(order, 2)", () =>
            Io(new Dictionary<string, object> { ["order"] = foOrder, ["lot"] = 2L },
               Call(futopt, "MakeModifyLotObj", foOrder, 2L))));

        foreach (var (sym, exp, strike, cp) in new (string, string, double?, string)[]
        {
            ("2330", "202612", 1000.0, "Call"),
            ("2330", "202612", 1000.0, "Put"),
            ("2330", "202612", null, null),
            ("TXF", "202612", 23000.0, "Call"),
            ("", "", null, null),
            ("2330", "bad", -1.0, "Call"),
            ("臺股期貨", "202612", null, null),
            ("台指期", "202612", null, null),
            ("小型臺指期貨", "202612", null, null),
            ("臺指選擇權", "202612", 23000.0, "Call"),
            ("臺指選擇權", "202612", 23000.0, "Put"),
            ("TX", "202612", null, null),
            ("MTX", "202612", null, null),
            ("TXF202612", "202612", null, null),
            ("TXFL6", "202612", null, null),
            ("TXO23000L6", "202612", 23000.0, "Call"),
            ("TXF202612W2", "202612", null, null),
            ("FITX", "202612", null, null),
            ("FIMTX", "202612", null, null),
        })
        {
            cases.Add(Case($"FutOpt.ConvertSymbol(\"{sym}\", \"{exp}\", {strike?.ToString() ?? "null"}, {cp ?? "null"})", () =>
                Io(new Dictionary<string, object>
                   {
                       ["stockSymbol"] = sym, ["expiryDate"] = exp, ["strikePrice"] = strike,
                       ["callPut"] = cp == null ? null : EnumVal(asm, "CallPut", cp),
                   },
                   Call(futopt, "ConvertSymbol", sym, exp, strike,
                        cp == null ? null : EnumVal(asm, "CallPut", cp)))));
        }

        foreach (var mode in new[] { "speed", "normal", "Speed", "Normal", "", "bogus" })
        {
            cases.Add(Case($"FubonSDK.RealtimeWsUrl(\"{mode}\") (no login/token exchange done)", () =>
                Io(new Dictionary<string, object> { ["mode"] = mode }, Call(sdk, "RealtimeWsUrl", mode))));
        }

        AddGoldenCases(asm, cases, stock, order);
        notes.Add("Not called (would connect / need login): Login/DmaLogin/ApikeyLogin/ApikeyDmaLogin/Logout/RegisterCallback/InitRealtime/ExchangeRealtimeToken/RecoverEventData and every Stock/Accounting/FutOpt/FutOptAccounting method other than MakeModify*/ConvertSymbol.");
        notes.Add("ConvertSymbol and RealtimeWsUrl are treated as pure local computations (symbol string conversion / compiled-in default URL before any token exchange); they were called only on the local-mock, never-logged-in instance.");
        if (SdkMock != null)
        {
            var (tcp, serverTask, mockFrames, url) = SdkMock.Value;
            cases.Add(Case("FubonSDK Dispose + mock server final frames", () =>
            {
                try { Call(sdk, "Dispose"); } catch { /* recorded via frames */ }
                serverTask.Wait(TimeSpan.FromSeconds(3));
                tcp.Stop();
                return new Dictionary<string, object>
                {
                    ["mockUrl"] = url,
                    ["mockServerFrames"] = mockFrames.ToList(),
                };
            }));
            SdkMock = null;
        }
    }
    private static (System.Net.Sockets.TcpListener Tcp, Task Server, List<object> Frames, string Url)? SdkMock;

    private static void AddGoldenCases(Assembly asm, List<object> cases, object stock, object orderIn)
    {
        object order = orderIn ?? FixedOrderResult(asm);
        object foOrder = FixedFutOptOrderResult(asm);
    // ---- Golden serialization bytes via internal UniFFI converters ----
    object account = MakeRecord(asm, "Account", new()
    {
        ["name"] = "parity-name", ["branchNo"] = "6460",
        ["account"] = "1234567", ["accountType"] = "S",
    });
    var golden = new (string Converter, object Value, string Label)[]
    {
        ("FfiConverterString", "hello-2330-富邦", "string"),
        ("FfiConverterString", "", "empty string"),
        ("FfiConverterTypeAccount", account, "simple record Account"),
        ("FfiConverterTypeOrderResult", order, "record with optional/sequence/enum OrderResult"),
        ("FfiConverterTypeFutOptOrderResult", foOrder, "record FutOptOrderResult"),
        ("FfiConverterTypePriceType", EnumVal(asm, "PriceType", "Limit"), "enum PriceType.Limit"),
        ("FfiConverterOptionalInt64", 42L, "optional i64 some"),
        ("FfiConverterOptionalInt64", null, "optional i64 none"),
        ("FfiConverterSequenceTypeAccount", MakeAccountList(asm, account), "sequence<Account>"),
        ("FfiConverterTypeModifyPrice",
            Call(stock, "MakeModifyPriceObj", order, "1010", EnumVal(asm, "PriceType", "Limit")),
            "ModifyPrice (make_modify output)"),
    };
    foreach (var (convName, value, label) in golden)
    {
        cases.Add(Case($"golden bytes {label} via {convName}.Write", () =>
        {
            var convType = asm.GetTypes().FirstOrDefault(t => t.Name == convName)
                ?? throw new Exception("converter type not found: " + convName);
            object conv = convType.GetField("INSTANCE",
                BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Static)?.GetValue(null)
                ?? Activator.CreateInstance(convType, true);
            var streamType = asm.GetTypes().First(t => t.Name == "BigEndianStream");
            using var ms = new MemoryStream();
            object bes = Activator.CreateInstance(streamType, ms);
            var write = convType.GetMethods().First(m => m.Name == "Write" && m.GetParameters().Length == 2);
            write.Invoke(conv, new[] { value, bes });
            byte[] bytes = ms.ToArray();
            int? alloc = null;
            try
            {
                var a = convType.GetMethods().FirstOrDefault(m => m.Name == "AllocationSize");
                if (a != null) alloc = (int)a.Invoke(conv, new[] { value });
            }
            catch { /* recorded as null */ }
            // Round-trip read-back for sanity.
            object readBack = null; string readErr = null;
            try
            {
                using var rms = new MemoryStream(bytes);
                object rbes = Activator.CreateInstance(streamType, rms);
                var read = convType.GetMethods().First(m => m.Name == "Read" && m.GetParameters().Length == 1);
                readBack = read.Invoke(conv, new[] { rbes });
            }
            catch (Exception ex) { readErr = (ex.InnerException ?? ex).Message; }
            return new Dictionary<string, object>
            {
                ["converterType"] = convType.FullName,
                ["converterVisibility"] = convType.IsPublic ? "public" : "internal",
                ["valueType"] = value?.GetType().FullName,
                ["input"] = ValueJson(value),
                ["allocationSize"] = alloc,
                ["bytesHex"] = Convert.ToHexString(bytes).ToLowerInvariant(),
                ["bytesLength"] = bytes.Length,
                ["readBack"] = ValueJson(readBack),
                ["readBackError"] = readErr,
            };
        }));
    }

    }
}

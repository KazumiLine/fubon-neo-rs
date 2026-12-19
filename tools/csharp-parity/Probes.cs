// Extra probes: every query-enum variant's query-string encoding, Snapshot
// default-argument URIs, and IL-level evidence for FubonSDK constructors /
// RegisterCallback / InitRealtime (defaults and On* wiring) without ever
// using the default constructor (which would connect to the real host).

using System.Reflection;
using System.Reflection.Emit;

internal static partial class Program
{
    private static object EnumVariantQueryCases(Assembly asm)
    {
        Type T(string full) => asm.GetType(full) ?? throw new Exception("type not found: " + full);
        var cases = new List<object>();

        // (request type, property) -> iterate every variant of the enum type.
        var map = new (string Request, string Property)[]
        {
            ("FugleMarketData.QueryModels.Stock.History.HistoryCandlesRequest", "Fields"),
            ("FugleMarketData.QueryModels.Stock.History.HistoryCandlesRequest", "TimeFrame"),
            ("FugleMarketData.QueryModels.Stock.History.HistoryCandlesRequest", "Sort"),
            ("FugleMarketData.QueryModels.Stock.History.HistoryCandlesRequest", "Adjusted"),
            ("FugleMarketData.QueryModels.FuOpt.Historical.HistoricalCandlesRequest", "Fields"),
            ("FugleMarketData.QueryModels.FuOpt.Historical.HistoricalCandlesRequest", "TimeFrame"),
            ("FugleMarketData.QueryModels.FuOpt.Historical.HistoricalCandlesRequest", "Sort"),
            ("FugleMarketData.QueryModels.FuOpt.Historical.HistoricalCandlesRequest", "Session"),
            ("FugleMarketData.QueryModels.FuOpt.Historical.HistoricalCandlesRequest", "CallPut"),
            ("FugleMarketData.QueryModels.Stock.Intraday.IntradayCandlesRequest", "TimeFrame"),
            ("FugleMarketData.QueryModels.Stock.Intraday.IntradayCandlesRequest", "Type"),
            ("FugleMarketData.QueryModels.Stock.Intraday.QuoteRequest", "Type"),
            ("FugleMarketData.QueryModels.Stock.Intraday.TickersRequest", "Exchange"),
            ("FugleMarketData.QueryModels.Stock.Intraday.TickersRequest", "Market"),
            ("FugleMarketData.QueryModels.FuOpt.Intraday.CandlesRequest", "TimeFrame"),
            ("FugleMarketData.QueryModels.FuOpt.Intraday.CandlesRequest", "Session"),
            ("FugleMarketData.QueryModels.FuOpt.Intraday.ProductsRequest", "Exchange"),
            ("FugleMarketData.QueryModels.FuOpt.Intraday.ProductsRequest", "Session"),
            ("FugleMarketData.QueryModels.FuOpt.Intraday.ProductsRequest", "ContractType"),
            ("FugleMarketData.QueryModels.FuOpt.Intraday.ProductsRequest", "ProductStatus"),
            ("FugleMarketData.QueryModels.FuOpt.Intraday.TickerVolumeRequest", "Session"),
            ("FugleMarketData.QueryModels.Stock.Snapshot.MoverRequest", "Operation"),
            ("FugleMarketData.QueryModels.Stock.CorporateActions.CorporateActionsRequest", "Sort"),
            ("FugleMarketData.QueryModels.Stock.Technical.SmaRequest", "TimeFrame"),
        };
        foreach (var (reqName, propName) in map)
        {
            var reqType = T(reqName);
            var prop = reqType.GetProperty(propName)
                       ?? throw new Exception($"property {propName} not found on {reqName}");
            var enumType = Nullable.GetUnderlyingType(prop.PropertyType) ?? prop.PropertyType;
            var values = new List<object>();
            if (enumType.IsEnum)
                values.AddRange(Enum.GetValues(enumType).Cast<object>());
            else if (enumType == typeof(bool))
                values.AddRange(new object[] { true, false });
            // Flags combos for the two Fields enums.
            if (enumType.Name is "FieldsType" or "HistoricalFieldsType")
            {
                object Combo(params string[] names)
                {
                    long v = 0;
                    foreach (var n in names) v |= Convert.ToInt64(Enum.Parse(enumType, n));
                    return Enum.ToObject(enumType, v);
                }
                values.Add(Combo("High", "Low"));
                values.Add(Combo("Open", "Close", "Volume"));
            }
            foreach (var v in values)
            {
                string label = enumType.IsEnum
                    ? $"{enumType.Name}.{Enum.GetName(enumType, v) ?? v.ToString()} ({Convert.ToInt64(v)})"
                    : v.ToString();
                cases.Add(Case($"{reqType.Name}.{propName} = {label}", () =>
                {
                    object inst = ConstructDefault(reqType);
                    prop.SetValue(inst, v);
                    if (reqType.Name == "MoverRequest")
                        reqType.GetProperty("Price").SetValue(inst, 12.5m);
                    return new Dictionary<string, object>
                    {
                        ["requestType"] = reqName,
                        ["property"] = propName,
                        ["variant"] = label,
                        ["toQueryString"] = CallToQueryString(inst, ""),
                    };
                }));
            }
        }

        // Endpoint-parameter enums, captured via intercepting handler.
        var handler = new CaptureHandler();
        object stock = Activator.CreateInstance(
            T("FugleMarketData.HttpClient.FugleStockHttpClient"), "PARITY-TOKEN", handler);
        object futopt = Activator.CreateInstance(
            T("FugleMarketData.HttpClient.FugleFutOptHttpClient"), "PARITY-TOKEN", handler);
        object Sub(object client, string field) =>
            client.GetType().GetField(field).GetValue(client);

        void Capture(string label, Func<Task<HttpResponseMessage>> call)
        {
            cases.Add(Case(label, () =>
            {
                int before = handler.Requests.Count;
                using var resp = call().GetAwaiter().GetResult();
                return handler.Requests.Skip(before).ToList();
            }));
        }

        var tickersType = T("FugleMarketData.QueryModels.Stock.Intraday.TickersType");
        foreach (var v in Enum.GetValues(tickersType))
            Capture($"Stock.Intraday.Tickers(TickersType.{v}) captured URI",
                () => (Task<HttpResponseMessage>)Call(Sub(stock, "Intraday"), "Tickers", v, null));
        var futOptType = T("FugleMarketData.QueryModels.FuOpt.FutOptType");
        foreach (var v in Enum.GetValues(futOptType))
        {
            Capture($"FutOpt.Intraday.Products(FutOptType.{v}) captured URI",
                () => (Task<HttpResponseMessage>)Call(Sub(futopt, "Intraday"), "Products", v, null));
            Capture($"FutOpt.Intraday.Tickers(FutOptType.{v}) captured URI",
                () => (Task<HttpResponseMessage>)Call(Sub(futopt, "Intraday"), "Tickers", v, null));
        }
        var marketType = T("FugleMarketData.QueryModels.MarketType");
        foreach (var v in Enum.GetValues(marketType))
            Capture($"Stock.Snapshot.Quotes(MarketType.{v}) captured URI",
                () => (Task<HttpResponseMessage>)Call(Sub(stock, "Snapshot"), "Quotes", v));
        var directionType = T("FugleMarketData.QueryModels.DirectionType");
        var changeType = T("FugleMarketData.QueryModels.ChangeType");
        foreach (var d in Enum.GetValues(directionType))
        foreach (var ch in Enum.GetValues(changeType))
            Capture($"Stock.Snapshot.Movers(TSE, DirectionType.{d}, ChangeType.{ch}, null) captured URI",
                () => (Task<HttpResponseMessage>)Call(Sub(stock, "Snapshot"), "Movers",
                    Enum.Parse(marketType, "TSE"), d, ch, null));
        var tradeType = T("FugleMarketData.QueryModels.TradeType");
        foreach (var v in Enum.GetValues(tradeType))
            Capture($"Stock.Snapshot.Actives(TSE, TradeType.{v}) captured URI",
                () => (Task<HttpResponseMessage>)Call(Sub(stock, "Snapshot"), "Actives",
                    Enum.Parse(marketType, "TSE"), v));

        // Snapshot with all-default arguments (no request object passed).
        foreach (var methodName in new[] { "Actives", "Movers", "Quotes" })
        {
            cases.Add(Case($"Stock.Snapshot.{methodName}() all-default arguments captured URI", () =>
            {
                object sub = Sub(stock, "Snapshot");
                var m = sub.GetType().GetMethods(BindingFlags.Public | BindingFlags.Instance)
                    .First(x => x.Name == methodName);
                var args = m.GetParameters().Select(p =>
                    p.HasDefaultValue
                        ? (p.DefaultValue is DBNull or Missing ? null : p.DefaultValue)
                        : throw new Exception("parameter without default: " + p.Name)).ToArray();
                int before = handler.Requests.Count;
                using var resp = ((Task<HttpResponseMessage>)m.Invoke(sub, args))
                    .GetAwaiter().GetResult();
                return new Dictionary<string, object>
                {
                    ["defaultArguments"] = m.GetParameters()
                        .Select((p, i) => new Dictionary<string, object>
                        {
                            ["name"] = p.Name, ["type"] = TypeName(p.ParameterType),
                            ["value"] = ValueJson(args[i]),
                        }).ToList(),
                    ["capturedRequest"] = handler.Requests.Skip(before).ToList(),
                };
            }));
        }
        return cases;
    }

    // ------------------------------------------------------------ IL probe

    private static readonly Dictionary<short, OpCode> OpCodeMap =
        typeof(OpCodes).GetFields(BindingFlags.Public | BindingFlags.Static)
            .Where(f => f.FieldType == typeof(OpCode))
            .Select(f => (OpCode)f.GetValue(null))
            .ToDictionary(o => o.Value);

    private static List<string> IlInterestingInstructions(MethodBase method)
    {
        var result = new List<string>();
        var body = method.GetMethodBody();
        byte[] il = body?.GetILAsByteArray();
        if (il == null) return result;
        var module = method.Module;
        var typeArgs = method.DeclaringType?.IsGenericType == true
            ? method.DeclaringType.GetGenericArguments() : null;
        var methodArgs = method is MethodInfo mi && mi.IsGenericMethod
            ? mi.GetGenericArguments() : null;
        int i = 0;
        while (i < il.Length)
        {
            short code = il[i] == 0xFE ? (short)(0xFE00 | il[i + 1]) : il[i];
            int prefix = il[i] == 0xFE ? 2 : 1;
            if (!OpCodeMap.TryGetValue(code, out var op)) break;
            int operandSize = op.OperandType switch
            {
                OperandType.InlineNone => 0,
                OperandType.ShortInlineI or OperandType.ShortInlineVar
                    or OperandType.ShortInlineBrTarget => 1,
                OperandType.InlineVar => 2,
                OperandType.InlineI or OperandType.InlineBrTarget
                    or OperandType.ShortInlineR or OperandType.InlineField
                    or OperandType.InlineMethod or OperandType.InlineSig
                    or OperandType.InlineTok or OperandType.InlineType
                    or OperandType.InlineString => 4,
                OperandType.InlineI8 or OperandType.InlineR => 8,
                OperandType.InlineSwitch => 4 + 4 * BitConverter.ToInt32(il, i + prefix),
                _ => 0,
            };
            string name = op.Name;
            try
            {
                if (name.StartsWith("ldc."))
                {
                    object val = name switch
                    {
                        "ldc.i4" => BitConverter.ToInt32(il, i + prefix),
                        "ldc.i4.s" => (sbyte)il[i + prefix],
                        "ldc.i8" => BitConverter.ToInt64(il, i + prefix),
                        "ldc.r4" => BitConverter.ToSingle(il, i + prefix),
                        "ldc.r8" => BitConverter.ToDouble(il, i + prefix),
                        _ => name.EndsWith(".m1") ? -1
                            : int.Parse(name.Split('.')[^1]),
                    };
                    result.Add($"{name} {val}");
                }
                else if (name == "ldstr")
                    result.Add("ldstr \"" + module.ResolveString(
                        BitConverter.ToInt32(il, i + prefix)) + "\"");
                else if (name is "call" or "callvirt" or "newobj" or "ldfld" or "stfld"
                         or "ldsfld" or "stsfld" or "castclass" or "isinst"
                         or "ldtoken" or "box" or "unbox.any")
                {
                    int token = BitConverter.ToInt32(il, i + prefix);
                    var member = module.ResolveMember(token, typeArgs, methodArgs);
                    string desc = member switch
                    {
                        MethodBase mb => $"{TypeName(mb.DeclaringType)}.{mb.Name}({string.Join(", ", mb.GetParameters().Select(p => TypeName(p.ParameterType)))})",
                        FieldInfo fi => $"{TypeName(fi.DeclaringType)}.{fi.Name} : {TypeName(fi.FieldType)}",
                        Type ty => TypeName(ty),
                        _ => member?.ToString(),
                    };
                    result.Add($"{name} {desc}");
                }
                else if (name == "ldnull")
                    result.Add("ldnull");
            }
            catch (Exception ex)
            {
                result.Add($"{name} <resolve failed: {ex.GetType().Name}>");
            }
            i += prefix + operandSize;
        }
        return result;
    }

    private static object SdkCallbackProbe(Assembly asm)
    {
        var t = asm.GetTypes().FirstOrDefault(x => x.Name == "SDKCallback");
        if (t == null) return "<SDKCallback type not found>";
        return new Dictionary<string, object>
        {
            ["fullName"] = t.FullName,
            ["kind"] = KindOf(t),
            ["visibility"] = t.IsPublic ? "public" : "internal",
            ["interfaces"] = t.GetInterfaces().Select(TypeName).ToList(),
            ["constructors"] = t.GetConstructors(BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance)
                .Select(c => $"({string.Join(", ", c.GetParameters().Select(ParamText))})").ToList(),
            ["fields"] = t.GetFields(BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.Static)
                .Select(f => $"{TypeName(f.FieldType)} {f.Name}").ToList(),
            ["methodIl"] = t.GetMethods(BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.Static | BindingFlags.DeclaredOnly)
                .Where(m => !m.IsSpecialName)
                .ToDictionary(m => m.Name, m => (object)IlInterestingInstructions(m)),
        };
    }

    private static object FubonSdkIlProbe(Assembly asm)
    {
        var sdkType = asm.GetType("FubonNeo.Sdk.FubonSDK");
        var callbackType = asm.GetType("FubonNeo.Sdk.Callback");
        var methods = new Dictionary<string, object>();
        foreach (var ctor in sdkType.GetConstructors(
                     BindingFlags.Public | BindingFlags.NonPublic
                     | BindingFlags.Instance | BindingFlags.Static | BindingFlags.DeclaredOnly))
        {
            methods[$"ctor({string.Join(", ", ctor.GetParameters().Select(ParamText))})"] =
                IlInterestingInstructions(ctor);
        }
        foreach (var name in new[] { "RegisterCallback", "InitRealtime" })
        {
            var m = sdkType.GetMethod(name, BindingFlags.Public | BindingFlags.NonPublic
                                            | BindingFlags.Instance | BindingFlags.DeclaredOnly);
            if (m != null) methods[name] = IlInterestingInstructions(m);
        }
        // Nested types (possible Callback adapter closures).
        var nested = sdkType.GetNestedTypes(BindingFlags.Public | BindingFlags.NonPublic)
            .Select(t => (object)new Dictionary<string, object>
            {
                ["fullName"] = t.FullName,
                ["kind"] = KindOf(t),
                ["interfaces"] = t.GetInterfaces().Select(TypeName).ToList(),
                ["methods"] = t.GetMethods(BindingFlags.Public | BindingFlags.NonPublic
                                           | BindingFlags.Instance | BindingFlags.Static
                                           | BindingFlags.DeclaredOnly)
                    .Where(m => !m.IsSpecialName)
                    .Select(m => $"{TypeName(m.ReturnType)} {m.Name}({string.Join(", ", m.GetParameters().Select(ParamText))})")
                    .ToList(),
                ["fields"] = t.GetFields(BindingFlags.Public | BindingFlags.NonPublic
                                         | BindingFlags.Instance | BindingFlags.Static
                                         | BindingFlags.DeclaredOnly)
                    .Select(f => $"{TypeName(f.FieldType)} {f.Name}").ToList(),
            }).ToList();
        return new Dictionary<string, object>
        {
            ["callbackType"] = new Dictionary<string, object>
            {
                ["fullName"] = callbackType.FullName,
                ["kind"] = KindOf(callbackType),
                ["methods"] = callbackType.GetMethods()
                    .Select(m => $"{TypeName(m.ReturnType)} {m.Name}({string.Join(", ", m.GetParameters().Select(ParamText))})")
                    .ToList(),
            },
            ["onEventFields"] = sdkType.GetFields(BindingFlags.Public | BindingFlags.Instance
                                                  | BindingFlags.DeclaredOnly)
                .Where(f => f.Name.StartsWith("On"))
                .Select(f => (object)new Dictionary<string, object>
                {
                    ["name"] = f.Name, ["type"] = TypeName(f.FieldType),
                }).ToList(),
            ["nestedTypes"] = nested,
            ["sdkCallbackAdapter"] = SdkCallbackProbe(asm),
            ["il"] = methods,
            ["note"] = "Default constructor NOT executed (it connects to the real host); pong/missed defaults are read from IL constants above. RegisterCallback/InitRealtime IL shows how On* Action fields and the Callback interface relate.",
        };
    }
}

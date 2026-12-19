// C# parity harness for the Rust port of the Fubon Neo SDK (v2.5.0).
//
// What it does (and only this):
//   1. Reflection dump of the official public API surface of FubonNeo.dll
//      -> api-surface.json / api-surface.txt
//   2. Inventory of internal UniFFI converter types (for golden-bytes work)
//      -> internal-inventory.txt
//   3. Direct P/Invoke of ffi_fubon_uniffi_contract_version and every
//      uniffi_fubon_checksum_* export of libfubon.so -> checksums.json
//   4. Pure-function parity values (FugleRealtime URLs, make_modify_*_obj,
//      convert_symbol, golden serialization bytes) -> parity-values.json
//
// Safety: it NEVER logs in, never sends orders, never uses credentials,
// and never connects to a trading/market-data host. FubonSDK connects at
// construction time, so the only instance created points at an in-process
// 127.0.0.1 mock WebSocket server; only locally-computed pure functions
// are called on it. See README.md for the full safety notes.
//
// Usage: dotnet run --project CsharpParity.csproj -- [output-dir]
//        (default output dir: current working directory)

using System.Collections;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;

internal static partial class Program
{
    private static readonly JsonSerializerOptions JsonOpts = new()
    {
        WriteIndented = true,
        Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
    };

    private static int Main(string[] args)
    {
        // Never let ambient proxy settings reroute loopback mock traffic
        // (or anything else) off this machine.
        foreach (var v in new[] { "http_proxy", "https_proxy", "all_proxy",
                                  "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY" })
            Environment.SetEnvironmentVariable(v, null);

        string outDir = args.Length > 0 ? Path.GetFullPath(args[0]) : Directory.GetCurrentDirectory();
        Directory.CreateDirectory(outDir);
        string baseDir = AppContext.BaseDirectory;
        string dllPath = Path.Combine(baseDir, "FubonNeo.dll");
        string soPath = Path.Combine(baseDir, "libfubon.so");
        Console.WriteLine($"outDir={outDir}");
        Console.WriteLine($"dll={dllPath} exists={File.Exists(dllPath)}");
        Console.WriteLine($"so={soPath} exists={File.Exists(soPath)}");

        // Make sure the managed binding's own P/Invoke ("fubon" / "libfubon")
        // resolves to the exact .so shipped next to this harness.
        NativeLibrary.SetDllImportResolver(typeof(Program).Assembly, (name, asm, path) =>
        {
            if (name.Contains("fubon", StringComparison.OrdinalIgnoreCase) && File.Exists(soPath))
                return NativeLibrary.Load(soPath);
            return IntPtr.Zero;
        });

        var asm = Assembly.LoadFrom(dllPath);
        Console.WriteLine($"assembly={asm.FullName}");

        DumpApiSurface(asm, outDir);
        DumpMarketDataApi(asm, outDir);
        DumpMarketDataPure(asm, outDir);
        DumpInternalInventory(asm, outDir);
        DumpChecksums(soPath, outDir);
        DumpParityValues(asm, outDir);
        Console.WriteLine("DONE");
        return 0;
    }

    // ------------------------------------------------------------------ API

    private static string TypeName(Type t)
    {
        if (t == null) return null;
        if (t.IsByRef) return TypeName(t.GetElementType()) + "&";
        if (t.IsPointer) return TypeName(t.GetElementType()) + "*";
        if (t.IsArray) return TypeName(t.GetElementType()) + "[" + new string(',', t.GetArrayRank() - 1) + "]";
        if (t.IsGenericParameter) return t.Name;
        if (t.IsGenericType)
        {
            string def = t.GetGenericTypeDefinition().FullName ?? t.Name;
            int tick = def.IndexOf('`');
            if (tick >= 0) def = def[..tick];
            return def + "<" + string.Join(", ", t.GetGenericArguments().Select(TypeName)) + ">";
        }
        return t.FullName ?? t.Name;
    }

    private static object DefaultValueJson(ParameterInfo p)
    {
        if (!p.HasDefaultValue) return null;
        object v = p.DefaultValue;
        if (v == null || v is DBNull || v is Missing) return new Dictionary<string, object> { ["value"] = null };
        var d = new Dictionary<string, object> { ["value"] = ValueJson(v), ["type"] = TypeName(v.GetType()) };
        return d;
    }

    private static Dictionary<string, object> ParamJson(ParameterInfo p) => new()
    {
        ["name"] = p.Name,
        ["type"] = TypeName(p.ParameterType),
        ["isOptional"] = p.IsOptional,
        ["hasDefaultValue"] = p.HasDefaultValue,
        ["defaultValue"] = DefaultValueJson(p),
        ["isOut"] = p.IsOut,
        ["isIn"] = p.IsIn,
        ["isParams"] = p.GetCustomAttribute<ParamArrayAttribute>() != null,
    };

    private static string ParamText(ParameterInfo p)
    {
        string s = TypeName(p.ParameterType) + " " + p.Name;
        if (p.HasDefaultValue)
        {
            object v = p.DefaultValue;
            s += " = " + (v == null || v is DBNull || v is Missing ? "null"
                : v is string str ? "\"" + str + "\""
                : v is bool b ? (b ? "true" : "false")
                : Convert.ToString(v, System.Globalization.CultureInfo.InvariantCulture));
        }
        return s;
    }

    private static string KindOf(Type t)
    {
        if (t.IsEnum) return "enum";
        if (t.IsInterface) return "interface";
        if (typeof(Delegate).IsAssignableFrom(t)) return "delegate";
        if (t.IsValueType) return "struct";
        if (t.IsAbstract && t.IsSealed) return "static class";
        if (t.IsAbstract) return "abstract class";
        if (t.IsSealed) return "sealed class";
        return "class";
    }

    private static IEnumerable<Type> PublicTypes(Assembly asm)
    {
        foreach (var t in asm.GetTypes())
        {
            if (t.IsPublic) yield return t;
            foreach (var n in NestedPublic(t)) yield return n;
        }
    }

    private static IEnumerable<Type> NestedPublic(Type t)
    {
        foreach (var n in t.GetNestedTypes(BindingFlags.Public))
        {
            yield return n;
            foreach (var nn in NestedPublic(n)) yield return nn;
        }
    }

    private const BindingFlags DeclaredPublic =
        BindingFlags.Public | BindingFlags.Instance | BindingFlags.Static | BindingFlags.DeclaredOnly;

    private static List<(Type Type, Dictionary<string, object> Entry, string Text)> ApiEntries = new();

    private static void DumpApiSurface(Assembly asm, string outDir)
    {
        var types = PublicTypes(asm).OrderBy(t => t.FullName, StringComparer.Ordinal).ToList();
        var typeList = new List<object>();
        var txt = new StringBuilder();
        int totalMethods = 0, totalProps = 0, totalFields = 0, totalCtors = 0;

        txt.AppendLine($"FubonNeo public API surface (reflection dump)");
        txt.AppendLine($"Assembly: {asm.FullName}");
        txt.AppendLine($"Public types: {types.Count}");
        txt.AppendLine();

        foreach (var t in types)
        {
            var ctors = t.GetConstructors(DeclaredPublic)
                .OrderBy(c => c.GetParameters().Length).ThenBy(c => c.ToString(), StringComparer.Ordinal).ToList();
            var methods = t.GetMethods(DeclaredPublic)
                .Where(m => !m.IsSpecialName)
                .OrderBy(m => m.Name, StringComparer.Ordinal).ThenBy(m => m.ToString(), StringComparer.Ordinal).ToList();
            var props = t.GetProperties(DeclaredPublic)
                .OrderBy(p => p.Name, StringComparer.Ordinal).ToList();
            var fields = t.GetFields(DeclaredPublic)
                .OrderBy(f => f.Name, StringComparer.Ordinal).ToList();
            var events = t.GetEvents(DeclaredPublic)
                .OrderBy(e => e.Name, StringComparer.Ordinal).ToList();
            totalCtors += ctors.Count; totalMethods += methods.Count;
            totalProps += props.Count; totalFields += fields.Count;

            var entry = new Dictionary<string, object>
            {
                ["fullName"] = t.FullName,
                ["namespace"] = t.Namespace,
                ["name"] = t.Name,
                ["kind"] = KindOf(t),
                ["isAbstract"] = t.IsAbstract,
                ["isSealed"] = t.IsSealed,
                ["isGeneric"] = t.IsGenericType,
                ["baseType"] = t.BaseType == null ? null : TypeName(t.BaseType),
                ["interfaces"] = t.GetInterfaces().Select(TypeName).OrderBy(s => s, StringComparer.Ordinal).ToList(),
                ["constructors"] = ctors.Select(c => (object)new Dictionary<string, object>
                {
                    ["isStatic"] = c.IsStatic,
                    ["parameters"] = c.GetParameters().Select(ParamJson).ToList(),
                }).ToList(),
                ["methods"] = methods.Select(m => (object)new Dictionary<string, object>
                {
                    ["name"] = m.Name,
                    ["isStatic"] = m.IsStatic,
                    ["isVirtual"] = m.IsVirtual,
                    ["isAbstract"] = m.IsAbstract,
                    ["returnType"] = TypeName(m.ReturnType),
                    ["genericParameters"] = m.IsGenericMethod
                        ? m.GetGenericArguments().Select(a => a.Name).ToList() : new List<string>(),
                    ["parameters"] = m.GetParameters().Select(ParamJson).ToList(),
                }).ToList(),
                ["properties"] = props.Select(p => (object)new Dictionary<string, object>
                {
                    ["name"] = p.Name,
                    ["type"] = TypeName(p.PropertyType),
                    ["canRead"] = p.CanRead,
                    ["canWrite"] = p.CanWrite,
                    ["isStatic"] = (p.GetMethod ?? p.SetMethod)?.IsStatic ?? false,
                    ["indexParameters"] = p.GetIndexParameters().Select(ParamJson).ToList(),
                }).ToList(),
                ["fields"] = fields.Select(f => (object)new Dictionary<string, object>
                {
                    ["name"] = f.Name,
                    ["type"] = TypeName(f.FieldType),
                    ["isStatic"] = f.IsStatic,
                    ["isLiteral"] = f.IsLiteral,
                    ["isInitOnly"] = f.IsInitOnly,
                    ["constantValue"] = f.IsLiteral ? ValueJson(f.GetRawConstantValue()) : null,
                }).ToList(),
                ["events"] = events.Select(e => (object)new Dictionary<string, object>
                {
                    ["name"] = e.Name,
                    ["type"] = TypeName(e.EventHandlerType),
                }).ToList(),
            };

            // Inherited public members (declared on a non-System base type),
            // e.g. FubonSDK.Login from FubonCore, BaseParams.Symbol on params.
            bool Inherited(MemberInfo mi) => mi.DeclaringType != t
                && mi.DeclaringType != null
                && !(mi.DeclaringType.Namespace ?? "").StartsWith("System");
            const BindingFlags InheritedFlags = BindingFlags.Public | BindingFlags.Instance | BindingFlags.Static;
            entry["inheritedMethods"] = t.GetMethods(InheritedFlags).Where(m => !m.IsSpecialName && Inherited(m))
                .OrderBy(m => m.Name, StringComparer.Ordinal).ThenBy(m => m.ToString(), StringComparer.Ordinal)
                .Select(m => (object)new Dictionary<string, object>
                {
                    ["name"] = m.Name, ["declaringType"] = TypeName(m.DeclaringType),
                    ["isStatic"] = m.IsStatic, ["returnType"] = TypeName(m.ReturnType),
                    ["parameters"] = m.GetParameters().Select(ParamJson).ToList(),
                }).ToList();
            entry["inheritedProperties"] = t.GetProperties(InheritedFlags).Where(Inherited)
                .OrderBy(p2 => p2.Name, StringComparer.Ordinal)
                .Select(p2 => (object)new Dictionary<string, object>
                {
                    ["name"] = p2.Name, ["declaringType"] = TypeName(p2.DeclaringType),
                    ["type"] = TypeName(p2.PropertyType), ["canRead"] = p2.CanRead, ["canWrite"] = p2.CanWrite,
                }).ToList();
            entry["inheritedFields"] = t.GetFields(InheritedFlags).Where(Inherited)
                .OrderBy(f2 => f2.Name, StringComparer.Ordinal)
                .Select(f2 => (object)new Dictionary<string, object>
                {
                    ["name"] = f2.Name, ["declaringType"] = TypeName(f2.DeclaringType),
                    ["type"] = TypeName(f2.FieldType), ["isStatic"] = f2.IsStatic,
                }).ToList();

            if (t.IsEnum)
            {
                entry["enumUnderlyingType"] = TypeName(Enum.GetUnderlyingType(t));
                entry["enumVariants"] = Enum.GetNames(t).Select(n => (object)new Dictionary<string, object>
                {
                    ["name"] = n,
                    ["value"] = Convert.ToInt64(Enum.Parse(t, n)),
                }).ToList();
            }
            if (typeof(Delegate).IsAssignableFrom(t) && t != typeof(Delegate) && t != typeof(MulticastDelegate))
            {
                var invoke = t.GetMethod("Invoke");
                if (invoke != null)
                    entry["delegateInvoke"] = new Dictionary<string, object>
                    {
                        ["returnType"] = TypeName(invoke.ReturnType),
                        ["parameters"] = invoke.GetParameters().Select(ParamJson).ToList(),
                    };
            }
            typeList.Add(entry);
            int textStart = txt.Length;

            // ---- human readable ----
            txt.AppendLine($"== {KindOf(t)} {t.FullName}");
            if (t.BaseType != null && t.BaseType != typeof(object))
                txt.AppendLine($"   base: {TypeName(t.BaseType)}");
            var ifaces = t.GetInterfaces();
            if (ifaces.Length > 0)
                txt.AppendLine($"   interfaces: {string.Join(", ", ifaces.Select(TypeName))}");
            if (t.IsEnum)
            {
                foreach (var n in Enum.GetNames(t))
                    txt.AppendLine($"   {n} = {Convert.ToInt64(Enum.Parse(t, n))}");
            }
            foreach (var c in ctors)
                txt.AppendLine($"   ctor{(c.IsStatic ? " static" : "")} {t.Name}({string.Join(", ", c.GetParameters().Select(ParamText))})");
            foreach (var f in fields)
                txt.AppendLine($"   field {(f.IsStatic ? "static " : "")}{TypeName(f.FieldType)} {f.Name}" +
                    (f.IsLiteral ? $" = {f.GetRawConstantValue()}" : ""));
            foreach (var p in props)
                txt.AppendLine($"   prop {TypeName(p.PropertyType)} {p.Name} {{ {(p.CanRead ? "get; " : "")}{(p.CanWrite ? "set; " : "")}}}");
            foreach (var e in events)
                txt.AppendLine($"   event {TypeName(e.EventHandlerType)} {e.Name}");
            foreach (var m in methods)
                txt.AppendLine($"   method {(m.IsStatic ? "static " : "")}{TypeName(m.ReturnType)} {m.Name}({string.Join(", ", m.GetParameters().Select(ParamText))})");
            foreach (var m in t.GetMethods(BindingFlags.Public | BindingFlags.Instance | BindingFlags.Static)
                         .Where(m => !m.IsSpecialName && m.DeclaringType != t && m.DeclaringType != null
                                     && !(m.DeclaringType.Namespace ?? "").StartsWith("System"))
                         .OrderBy(m => m.Name, StringComparer.Ordinal))
                txt.AppendLine($"   inherited-method [{TypeName(m.DeclaringType)}] {TypeName(m.ReturnType)} {m.Name}({string.Join(", ", m.GetParameters().Select(ParamText))})");
            foreach (var p in t.GetProperties(BindingFlags.Public | BindingFlags.Instance | BindingFlags.Static)
                         .Where(p => p.DeclaringType != t && p.DeclaringType != null
                                     && !(p.DeclaringType.Namespace ?? "").StartsWith("System"))
                         .OrderBy(p => p.Name, StringComparer.Ordinal))
                txt.AppendLine($"   inherited-prop [{TypeName(p.DeclaringType)}] {TypeName(p.PropertyType)} {p.Name}");
            foreach (var f in t.GetFields(BindingFlags.Public | BindingFlags.Instance | BindingFlags.Static)
                         .Where(f => f.DeclaringType != t && f.DeclaringType != null
                                     && !(f.DeclaringType.Namespace ?? "").StartsWith("System"))
                         .OrderBy(f => f.Name, StringComparer.Ordinal))
                txt.AppendLine($"   inherited-field [{TypeName(f.DeclaringType)}] {TypeName(f.FieldType)} {f.Name}");
            txt.AppendLine();
            ApiEntries.Add((t, entry, txt.ToString(textStart, txt.Length - textStart)));
        }

        var root = new Dictionary<string, object>
        {
            ["assembly"] = asm.FullName,
            ["assemblyLocation"] = asm.Location,
            ["counts"] = new Dictionary<string, object>
            {
                ["publicTypes"] = types.Count,
                ["constructors"] = totalCtors,
                ["methods"] = totalMethods,
                ["properties"] = totalProps,
                ["fields"] = totalFields,
            },
            ["types"] = typeList,
        };
        File.WriteAllText(Path.Combine(outDir, "api-surface.json"), JsonSerializer.Serialize(root, JsonOpts));
        File.WriteAllText(Path.Combine(outDir, "api-surface.txt"), txt.ToString());
        Console.WriteLine($"api-surface: types={types.Count} ctors={totalCtors} methods={totalMethods} props={totalProps} fields={totalFields}");
    }

    // ------------------------------------------------------- internal types

    private static void DumpInternalInventory(Assembly asm, string outDir)
    {
        var sb = new StringBuilder();
        var all = asm.GetTypes().OrderBy(t => t.FullName, StringComparer.Ordinal).ToList();
        sb.AppendLine($"All top-level types: {all.Count} (public: {all.Count(t => t.IsPublic)}, non-public: {all.Count(t => !t.IsPublic)})");
        sb.AppendLine();
        sb.AppendLine("== Non-public types matching FfiConverter / BigEndian / RustBuffer / Uniffi / Callback");
        foreach (var t in all.Where(t => !t.IsPublic &&
                     (t.Name.Contains("FfiConverter") || t.Name.Contains("BigEndian") ||
                      t.Name.Contains("RustBuffer") || t.Name.Contains("Uniffi") ||
                      t.Name.Contains("Callback") || t.Name.Contains("Converter"))))
        {
            sb.AppendLine($"{KindOf(t)} {t.FullName} base={TypeName(t.BaseType)}");
            foreach (var c in t.GetConstructors(BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.Static | BindingFlags.DeclaredOnly))
                sb.AppendLine($"   ctor({string.Join(", ", c.GetParameters().Select(ParamText))}) public={c.IsPublic}");
            foreach (var m in t.GetMethods(BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.Static | BindingFlags.DeclaredOnly)
                         .Where(m => !m.IsSpecialName).OrderBy(m => m.Name, StringComparer.Ordinal))
                sb.AppendLine($"   {(m.IsPublic ? "public" : m.IsFamily ? "protected" : "private/internal")} {(m.IsStatic ? "static " : "")}{TypeName(m.ReturnType)} {m.Name}({string.Join(", ", m.GetParameters().Select(ParamText))})");
            foreach (var f in t.GetFields(BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.Static | BindingFlags.DeclaredOnly))
                sb.AppendLine($"   field {TypeName(f.FieldType)} {f.Name}");
        }
        sb.AppendLine();
        sb.AppendLine("== Non-public members of public FugleMarketData / MarketData / FubonSDK types");
        foreach (var t in PublicTypes(asm).Where(t =>
                     (t.Namespace ?? "").StartsWith("FugleMarketData")
                     || t.FullName == "FubonNeo.Sdk.MarketData" || t.FullName == "FubonNeo.Sdk.FubonSDK")
                     .OrderBy(t => t.FullName, StringComparer.Ordinal))
        {
            var ms = t.GetMethods(BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.Static | BindingFlags.DeclaredOnly)
                .Where(m => !m.IsSpecialName).OrderBy(m => m.Name, StringComparer.Ordinal).ToList();
            var fs = t.GetFields(BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.Static | BindingFlags.DeclaredOnly).ToList();
            var ps = t.GetProperties(BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.Static | BindingFlags.DeclaredOnly).ToList();
            if (ms.Count == 0 && fs.Count == 0 && ps.Count == 0) continue;
            sb.AppendLine($"{KindOf(t)} {t.FullName}");
            foreach (var m in ms)
                sb.AppendLine($"   {(m.IsFamily ? "protected" : m.IsAssembly ? "internal" : "private")} {(m.IsStatic ? "static " : "")}{TypeName(m.ReturnType)} {m.Name}({string.Join(", ", m.GetParameters().Select(ParamText))})");
            foreach (var p in ps) sb.AppendLine($"   prop {TypeName(p.PropertyType)} {p.Name}");
            foreach (var f in fs) sb.AppendLine($"   field {(f.IsStatic ? "static " : "")}{TypeName(f.FieldType)} {f.Name}");
        }
        sb.AppendLine();
        sb.AppendLine("== All non-public top-level type names");
        foreach (var t in all.Where(t => !t.IsPublic))
            sb.AppendLine($"{KindOf(t)} {t.FullName}");
        File.WriteAllText(Path.Combine(outDir, "internal-inventory.txt"), sb.ToString());
        Console.WriteLine("internal-inventory written");
    }

    // ------------------------------------------------------------ checksums

    // Export names copied from the official C++ bindings header
    // fubon_scaffolding.hpp (v2.5.0): every uniffi_fubon_checksum_* symbol.
    private static readonly string[] ChecksumExports =
    {
        "uniffi_fubon_checksum_constructor_fuboncore_new",
        "uniffi_fubon_checksum_constructor_fuglerealtime_new",
        "uniffi_fubon_checksum_method_accounting_bank_remain",
        "uniffi_fubon_checksum_method_accounting_inventories",
        "uniffi_fubon_checksum_method_accounting_maintenance",
        "uniffi_fubon_checksum_method_accounting_query_settlement",
        "uniffi_fubon_checksum_method_accounting_realized_gains_and_loses",
        "uniffi_fubon_checksum_method_accounting_realized_gains_and_loses_summary",
        "uniffi_fubon_checksum_method_accounting_unrealized_gains_and_loses",
        "uniffi_fubon_checksum_method_callback_on_event",
        "uniffi_fubon_checksum_method_callback_on_filled",
        "uniffi_fubon_checksum_method_callback_on_futopt_filled",
        "uniffi_fubon_checksum_method_callback_on_futopt_order",
        "uniffi_fubon_checksum_method_callback_on_futopt_order_changed",
        "uniffi_fubon_checksum_method_callback_on_order",
        "uniffi_fubon_checksum_method_callback_on_order_changed",
        "uniffi_fubon_checksum_method_fuboncore_apikey_dma_login",
        "uniffi_fubon_checksum_method_fuboncore_apikey_login",
        "uniffi_fubon_checksum_method_fuboncore_dma_login",
        "uniffi_fubon_checksum_method_fuboncore_exchange_realtime_token",
        "uniffi_fubon_checksum_method_fuboncore_get_ref",
        "uniffi_fubon_checksum_method_fuboncore_inner_register_callback",
        "uniffi_fubon_checksum_method_fuboncore_login",
        "uniffi_fubon_checksum_method_fuboncore_logout",
        "uniffi_fubon_checksum_method_fuboncore_realtime_ws_url",
        "uniffi_fubon_checksum_method_fuboncore_recover_event_data",
        "uniffi_fubon_checksum_method_fuglerealtime_fubon_ws_url",
        "uniffi_fubon_checksum_method_fuglerealtime_realtime_rest_url",
        "uniffi_fubon_checksum_method_fuglerealtime_realtime_ws_normal_url",
        "uniffi_fubon_checksum_method_fuglerealtime_realtime_ws_speed_url",
        "uniffi_fubon_checksum_method_futoptaccounting_close_position_record",
        "uniffi_fubon_checksum_method_futoptaccounting_query_hybrid_position",
        "uniffi_fubon_checksum_method_futoptaccounting_query_margin_equity",
        "uniffi_fubon_checksum_method_futoptaccounting_query_single_position",
        "uniffi_fubon_checksum_method_futoptfunctions_batch_cancel_order",
        "uniffi_fubon_checksum_method_futoptfunctions_batch_modify_lot",
        "uniffi_fubon_checksum_method_futoptfunctions_batch_modify_price",
        "uniffi_fubon_checksum_method_futoptfunctions_batch_order_detail",
        "uniffi_fubon_checksum_method_futoptfunctions_batch_order_lists",
        "uniffi_fubon_checksum_method_futoptfunctions_batch_place_order",
        "uniffi_fubon_checksum_method_futoptfunctions_cancel_condition_orders",
        "uniffi_fubon_checksum_method_futoptfunctions_cancel_order",
        "uniffi_fubon_checksum_method_futoptfunctions_convert_symbol",
        "uniffi_fubon_checksum_method_futoptfunctions_filled_history",
        "uniffi_fubon_checksum_method_futoptfunctions_get_condition_history",
        "uniffi_fubon_checksum_method_futoptfunctions_get_condition_order",
        "uniffi_fubon_checksum_method_futoptfunctions_get_condition_order_by_id",
        "uniffi_fubon_checksum_method_futoptfunctions_get_order_results",
        "uniffi_fubon_checksum_method_futoptfunctions_get_order_results_detail",
        "uniffi_fubon_checksum_method_futoptfunctions_get_time_slice_order",
        "uniffi_fubon_checksum_method_futoptfunctions_get_trail_history",
        "uniffi_fubon_checksum_method_futoptfunctions_get_trail_order",
        "uniffi_fubon_checksum_method_futoptfunctions_make_modify_lot_obj",
        "uniffi_fubon_checksum_method_futoptfunctions_make_modify_price_obj",
        "uniffi_fubon_checksum_method_futoptfunctions_modify_lot",
        "uniffi_fubon_checksum_method_futoptfunctions_modify_price",
        "uniffi_fubon_checksum_method_futoptfunctions_multi_condition",
        "uniffi_fubon_checksum_method_futoptfunctions_order_history",
        "uniffi_fubon_checksum_method_futoptfunctions_place_order",
        "uniffi_fubon_checksum_method_futoptfunctions_query_estimate_margin",
        "uniffi_fubon_checksum_method_futoptfunctions_single_condition",
        "uniffi_fubon_checksum_method_futoptfunctions_time_slice_order",
        "uniffi_fubon_checksum_method_futoptfunctions_trail_profit",
        "uniffi_fubon_checksum_method_stockfunctions_batch_cancel_order",
        "uniffi_fubon_checksum_method_stockfunctions_batch_modify_price",
        "uniffi_fubon_checksum_method_stockfunctions_batch_modify_quantity",
        "uniffi_fubon_checksum_method_stockfunctions_batch_order_detail",
        "uniffi_fubon_checksum_method_stockfunctions_batch_order_lists",
        "uniffi_fubon_checksum_method_stockfunctions_batch_place_order",
        "uniffi_fubon_checksum_method_stockfunctions_cancel_condition_orders",
        "uniffi_fubon_checksum_method_stockfunctions_cancel_order",
        "uniffi_fubon_checksum_method_stockfunctions_daytrade_and_stock_info",
        "uniffi_fubon_checksum_method_stockfunctions_filled_history",
        "uniffi_fubon_checksum_method_stockfunctions_get_condition_daytrade_by_id",
        "uniffi_fubon_checksum_method_stockfunctions_get_condition_history",
        "uniffi_fubon_checksum_method_stockfunctions_get_condition_order",
        "uniffi_fubon_checksum_method_stockfunctions_get_condition_order_by_id",
        "uniffi_fubon_checksum_method_stockfunctions_get_order_results",
        "uniffi_fubon_checksum_method_stockfunctions_get_order_results_detail",
        "uniffi_fubon_checksum_method_stockfunctions_get_time_slice_order",
        "uniffi_fubon_checksum_method_stockfunctions_get_trail_history",
        "uniffi_fubon_checksum_method_stockfunctions_get_trail_order",
        "uniffi_fubon_checksum_method_stockfunctions_make_modify_price_obj",
        "uniffi_fubon_checksum_method_stockfunctions_make_modify_quantity_obj",
        "uniffi_fubon_checksum_method_stockfunctions_margin_quota",
        "uniffi_fubon_checksum_method_stockfunctions_modify_price",
        "uniffi_fubon_checksum_method_stockfunctions_modify_quantity",
        "uniffi_fubon_checksum_method_stockfunctions_multi_condition",
        "uniffi_fubon_checksum_method_stockfunctions_multi_condition_day_trade",
        "uniffi_fubon_checksum_method_stockfunctions_multi_condition_stop",
        "uniffi_fubon_checksum_method_stockfunctions_order_history",
        "uniffi_fubon_checksum_method_stockfunctions_place_order",
        "uniffi_fubon_checksum_method_stockfunctions_query_reserved_stocks",
        "uniffi_fubon_checksum_method_stockfunctions_query_reserves",
        "uniffi_fubon_checksum_method_stockfunctions_query_symbol_quote",
        "uniffi_fubon_checksum_method_stockfunctions_query_symbol_snapshot",
        "uniffi_fubon_checksum_method_stockfunctions_query_transfer_inventory",
        "uniffi_fubon_checksum_method_stockfunctions_query_transfers",
        "uniffi_fubon_checksum_method_stockfunctions_reserve_cash",
        "uniffi_fubon_checksum_method_stockfunctions_reserve_stock",
        "uniffi_fubon_checksum_method_stockfunctions_single_condition",
        "uniffi_fubon_checksum_method_stockfunctions_single_condition_day_trade",
        "uniffi_fubon_checksum_method_stockfunctions_single_condition_stop",
        "uniffi_fubon_checksum_method_stockfunctions_time_slice_order",
        "uniffi_fubon_checksum_method_stockfunctions_trail_profit",
        "uniffi_fubon_checksum_method_stockfunctions_transfer_stock",
    };

    private delegate uint ContractVersionFn();
    private delegate ushort ChecksumFn();

    private static void DumpChecksums(string soPath, string outDir)
    {
        IntPtr lib = NativeLibrary.Load(soPath);
        var result = new Dictionary<string, object>();
        var missing = new List<string>();

        if (NativeLibrary.TryGetExport(lib, "ffi_fubon_uniffi_contract_version", out IntPtr cvPtr))
        {
            var fn = Marshal.GetDelegateForFunctionPointer<ContractVersionFn>(cvPtr);
            result["ffi_fubon_uniffi_contract_version"] = fn();
        }
        else missing.Add("ffi_fubon_uniffi_contract_version");

        var sums = new Dictionary<string, object>();
        foreach (var name in ChecksumExports)
        {
            if (NativeLibrary.TryGetExport(lib, name, out IntPtr p))
                sums[name] = Marshal.GetDelegateForFunctionPointer<ChecksumFn>(p)();
            else
                missing.Add(name);
        }
        result["checksumCount"] = sums.Count;
        result["checksums"] = sums;
        result["missingExports"] = missing;
        File.WriteAllText(Path.Combine(outDir, "checksums.json"), JsonSerializer.Serialize(result, JsonOpts));
        Console.WriteLine($"checksums: contractVersion={result.GetValueOrDefault("ffi_fubon_uniffi_contract_version")} count={sums.Count} missing={missing.Count}");
    }

    // --------------------------------------------------------------- parity

    // Convert an arbitrary managed value (record / enum / collection /
    // primitive) into a JSON-friendly object graph, recording every field.
    private static object ValueJson(object v, int depth = 0)
    {
        if (v == null) return null;
        var t = v.GetType();
        if (v is string || v is bool) return v;
        if (t.IsEnum)
            return new Dictionary<string, object>
            {
                ["$enum"] = TypeName(t),
                ["name"] = Enum.GetName(t, v),
                ["value"] = Convert.ToInt64(v),
            };
        if (v is byte[] bytes)
            return new Dictionary<string, object> { ["$bytesHex"] = Convert.ToHexString(bytes).ToLowerInvariant(), ["length"] = bytes.Length };
        if (v is DateTime or DateTimeOffset or TimeSpan or Uri or Version)
            return Convert.ToString(v, System.Globalization.CultureInfo.InvariantCulture);
        if (t.IsPrimitive || v is decimal)
            return v is double or float
                ? Convert.ToString(v, System.Globalization.CultureInfo.InvariantCulture)
                : v;
        if (depth > 8) return v.ToString();
        if (v is IDictionary dict)
        {
            var d = new Dictionary<string, object>();
            foreach (DictionaryEntry e in dict) d[Convert.ToString(e.Key)] = ValueJson(e.Value, depth + 1);
            return d;
        }
        if (v is IEnumerable seq)
            return seq.Cast<object>().Select(x => ValueJson(x, depth + 1)).ToList();
        // record / class: dump public properties then public fields
        var obj = new Dictionary<string, object> { ["$type"] = TypeName(t) };
        foreach (var p in t.GetProperties(BindingFlags.Public | BindingFlags.Instance).OrderBy(p => p.Name, StringComparer.Ordinal))
        {
            if (p.GetIndexParameters().Length > 0) continue;
            try { obj[p.Name] = ValueJson(p.GetValue(v), depth + 1); }
            catch (Exception ex) { obj[p.Name] = $"<getter threw {ex.GetType().Name}: {ex.Message}>"; }
        }
        foreach (var f in t.GetFields(BindingFlags.Public | BindingFlags.Instance).OrderBy(f => f.Name, StringComparer.Ordinal))
        {
            if (obj.ContainsKey(f.Name)) continue;
            try { obj[f.Name] = ValueJson(f.GetValue(v), depth + 1); }
            catch (Exception ex) { obj[f.Name] = $"<field threw {ex.GetType().Name}: {ex.Message}>"; }
        }
        return obj;
    }

    private static Type FindType(Assembly asm, string simpleName) =>
        PublicTypes(asm).FirstOrDefault(t => t.Name == simpleName)
        ?? asm.GetTypes().FirstOrDefault(t => t.Name == simpleName);

    private static object GetMember(object instance, string name)
    {
        var t = instance.GetType();
        var p = t.GetProperty(name, BindingFlags.Public | BindingFlags.Instance);
        if (p != null) return p.GetValue(instance);
        var f = t.GetField(name, BindingFlags.Public | BindingFlags.Instance);
        if (f != null) return f.GetValue(instance);
        throw new MissingMemberException(t.FullName, name);
    }

    private static object Call(object instance, string method, params object[] args)
    {
        var m = instance.GetType().GetMethods(BindingFlags.Public | BindingFlags.Instance)
            .FirstOrDefault(x => x.Name == method && x.GetParameters().Length == args.Length)
            ?? throw new MissingMethodException(instance.GetType().FullName, method);
        return m.Invoke(instance, args);
    }

    private static Dictionary<string, object> Case(string name, Func<object> body)
    {
        try { return new() { ["case"] = name, ["ok"] = true, ["result"] = body() }; }
        catch (Exception ex)
        {
            var inner = ex is TargetInvocationException tie && tie.InnerException != null ? tie.InnerException : ex;
            var chain = new List<string>();
            for (var e = inner; e != null; e = e.InnerException)
                chain.Add(e.GetType().FullName + ": " + e.Message);
            return new()
            {
                ["case"] = name, ["ok"] = false,
                ["error"] = string.Join(" <- ", chain),
            };
        }
    }

    private static void DumpParityValues(Assembly asm, string outDir)
    {
        var cases = new List<object>();
        var notes = new List<string>();

        // ---- FugleRealtime URL methods (pure, no login, no network) ----
        cases.Add(Case("FugleRealtime URLs", () =>
        {
            var t = FindType(asm, "FugleRealtime") ?? throw new Exception("FugleRealtime type not found");
            object inst = Activator.CreateInstance(t);
            var d = new Dictionary<string, object> { ["constructedVia"] = "new FugleRealtime()" };
            foreach (var m in new[] { "FubonWsUrl", "RealtimeRestUrl", "RealtimeWsNormalUrl", "RealtimeWsSpeedUrl" })
            {
                try { d[m] = Call(inst, m); }
                catch (Exception ex) { d[m] = "<error: " + (ex.InnerException ?? ex).Message + ">"; }
            }
            return d;
        }));

        AddSdkParityCases(asm, cases, notes);

        var root = new Dictionary<string, object>
        {
            ["generatedBy"] = "tools/csharp-parity (dotnet run)",
            ["safety"] = "No login, no order placement, no credentials. FubonSDK (if constructed) connects only to an in-process 127.0.0.1 mock WebSocket server; only pure local functions are called on it.",
            ["notes"] = notes,
            ["cases"] = cases,
        };
        File.WriteAllText(Path.Combine(outDir, "parity-values.json"), JsonSerializer.Serialize(root, JsonOpts));
        Console.WriteLine($"parity-values: {cases.Count} cases");
    }
}

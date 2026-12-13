// Usage (from this folder): dotnet build -c Release -o out && out/sdvinspect members StardewValley.Characters.Horse
// (SDV_GAME_DIR overrides where the game is.) Built only by hand; nothing in the bot depends on it.
// Reflection over Stardew Valley.dll: members of a type, the strings and calls inside a method's IL, and which methods
// load a string or call a method of a given name. A stand-in for a decompiler.
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using System.Reflection.Emit;
using System.Runtime.Loader;

class P
{
    static readonly Dictionary<short, OpCode> Ops = typeof(OpCodes).GetFields(BindingFlags.Public | BindingFlags.Static).Select(f => (OpCode)f.GetValue(null)).ToDictionary(o => o.Value);
    const BindingFlags All = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Instance | BindingFlags.Static | BindingFlags.DeclaredOnly;

    static int Main(string[] args)
    {
        // (where Steam installs the game: on macOS inside its application bundle)
        string steam = OperatingSystem.IsMacOS() ? "Library/Application Support/Steam/steamapps/common/Stardew Valley/Contents/MacOS" : ".local/share/Steam/steamapps/common/Stardew Valley";
        string game = Environment.GetEnvironmentVariable("SDV_GAME_DIR") ?? Path.Combine(Environment.GetEnvironmentVariable("HOME"), steam);
        AssemblyLoadContext.Default.Resolving += (ctx, name) =>
        {
            foreach (var dir in new[] { game, Path.Combine(game, "smapi-internal") })
            {
                var p = Path.Combine(dir, name.Name + ".dll");
                if (File.Exists(p)) return ctx.LoadFromAssemblyPath(p);
            }
            return null;
        };
        var asm = AssemblyLoadContext.Default.LoadFromAssemblyPath(Path.Combine(game, "Stardew Valley.dll"));
        Type[] types;
        try { types = asm.GetTypes(); } catch (ReflectionTypeLoadException e) { types = e.Types.Where(t => t != null).ToArray(); }
        string cmd = args.Length > 0 ? args[0] : "";
        if (cmd == "members")
        {
            foreach (var t in types.Where(t => t.FullName == args[1] || t.Name == args[1]))
            {
                Console.WriteLine($"{t.FullName} : {t.BaseType?.Name}");
                foreach (var m in t.GetMembers(All).OrderBy(m => m.MemberType.ToString()).ThenBy(m => m.Name))
                    Console.WriteLine("  " + Describe(m));
            }
            return 0;
        }
        if (cmd == "body" || cmd == "bodyfull")
        {
            // body Type.Method
            int dot = args[1].LastIndexOf('.');
            string tn = args[1].Substring(0, dot), mn = args[1].Substring(dot + 1);
            if (mn == "ctor") { tn = tn.TrimEnd('.'); mn = ".ctor"; }
            foreach (var t in types.Where(t => t.FullName == tn || t.Name == tn))
                foreach (var m in t.GetMembers(All).OfType<MethodBase>().Where(m => m.Name == mn))
                {
                    Console.WriteLine("== " + Describe(m));
                    foreach (var line in Il(m, cmd == "bodyfull")) Console.WriteLine("   " + line);
                }
            return 0;
        }
        if (cmd == "grep")
        {
            // grep TEXT: methods loading a string containing TEXT or calling a member whose name is TEXT
            string needle = args[1];
            foreach (var t in types)
                foreach (var m in t.GetMembers(All).OfType<MethodBase>())
                {
                    List<string> il;
                    try { il = Il(m).ToList(); } catch { continue; }
                    var hits = il.Where(l => l.Contains("\"") ? l.Contains(needle) : l.EndsWith("." + needle) || l.Contains("." + needle + "(")).ToList();
                    if (hits.Count > 0)
                        Console.WriteLine($"{t.FullName}.{m.Name}: {string.Join(" | ", hits.Take(4))}");
                }
            return 0;
        }
        // the values a static array was initialised with (`ldtoken <PrivateImplementationDetails>.HASH` in a body):
        // initarray HASH COUNT [int|byte]
        if (cmd == "initarray")
        {
            var pid = types.First(t => t.Name == "<PrivateImplementationDetails>");
            var f = pid.GetField(args[1], BindingFlags.NonPublic | BindingFlags.Static);
            int n = int.Parse(args[2]);
            if (args.Length > 3 && args[3] == "byte")
            {
                var b = new byte[n];
                System.Runtime.CompilerServices.RuntimeHelpers.InitializeArray(b, f.FieldHandle);
                Console.WriteLine(string.Join(", ", b));
            }
            else
            {
                var a = new int[n];
                System.Runtime.CompilerServices.RuntimeHelpers.InitializeArray(a, f.FieldHandle);
                Console.WriteLine(string.Join(", ", a));
            }
            return 0;
        }
        if (cmd == "types")
        {
            foreach (var t in types.Where(t => t.FullName.Contains(args[1]))) Console.WriteLine(t.FullName);
            return 0;
        }
        Console.WriteLine("usage: members TYPE | body TYPE.METHOD | grep TEXT | types PART");
        return 2;
    }

    static string Describe(MemberInfo m)
    {
        switch (m)
        {
            case MethodInfo mi: return $"{(mi.IsStatic ? "static " : "")}{(mi.IsPublic ? "public " : "")}{mi.ReturnType.Name} {mi.Name}({string.Join(", ", mi.GetParameters().Select(p => p.ParameterType.Name + " " + p.Name + (p.HasDefaultValue ? "=" + p.DefaultValue : "")))})";
            case ConstructorInfo ci: return $"ctor({string.Join(", ", ci.GetParameters().Select(p => p.ParameterType.Name + " " + p.Name))})";
            case FieldInfo fi: return $"field {(fi.IsPublic ? "public " : "")}{fi.FieldType.Name} {fi.Name}";
            case PropertyInfo pi: return $"prop {pi.PropertyType.Name} {pi.Name}";
            default: return m.MemberType + " " + m.Name;
        }
    }

    static IEnumerable<string> Il(MethodBase m, bool full = false)
    {
        var body = m.GetMethodBody();
        if (body == null) yield break;
        var il = body.GetILAsByteArray();
        var mod = m.Module;
        int i = 0;
        while (i < il.Length)
        {
            int at = i;
            short code = il[i++];
            if (code == 0xFE) code = (short)(0xFE00 | il[i++]);
            if (!Ops.TryGetValue(code, out var op)) { yield return "?"; yield break; }
            string arg = "";
            switch (op.OperandType)
            {
                case OperandType.InlineNone: break;
                case OperandType.ShortInlineBrTarget: arg = "IL_" + (i + 1 + (sbyte)il[i]).ToString("x4"); i += 1; break;
                case OperandType.ShortInlineI: case OperandType.ShortInlineVar: arg = ((sbyte)il[i]).ToString(); i += 1; break;
                case OperandType.InlineVar: i += 2; break;
                case OperandType.InlineI: arg = BitConverter.ToInt32(il, i).ToString(); i += 4; break;
                case OperandType.InlineBrTarget: arg = "IL_" + (i + 4 + BitConverter.ToInt32(il, i)).ToString("x4"); i += 4; break;
                case OperandType.InlineI8: i += 8; break;
                case OperandType.ShortInlineR: arg = BitConverter.ToSingle(il, i).ToString(); i += 4; break;
                case OperandType.InlineR: arg = BitConverter.ToDouble(il, i).ToString(); i += 8; break;
                case OperandType.InlineSwitch:
                {
                    int n = BitConverter.ToInt32(il, i);
                    int end = i + 4 + 4 * n;
                    arg = string.Join(",", Enumerable.Range(0, n).Select(k => "IL_" + (end + BitConverter.ToInt32(il, i + 4 + 4 * k)).ToString("x4")));
                    i = end;
                    break;
                }
                case OperandType.InlineString: { int tok = BitConverter.ToInt32(il, i); i += 4; try { arg = "\"" + mod.ResolveString(tok) + "\""; } catch { arg = "\"?\""; } break; }
                default:
                {
                    int tok = BitConverter.ToInt32(il, i); i += 4;
                    try
                    {
                        var r = mod.ResolveMember(tok, m.DeclaringType?.IsGenericType == true ? m.DeclaringType.GetGenericArguments() : null, m.IsGenericMethod ? m.GetGenericArguments() : null);
                        arg = r switch { MethodBase mb => mb.DeclaringType?.Name + "." + mb.Name, FieldInfo f => f.DeclaringType?.Name + "." + f.Name, Type ty => ty.Name, _ => r?.Name };
                    }
                    catch { arg = "<" + tok.ToString("x") + ">"; }
                    break;
                }
            }
            if (full)
                yield return "IL_" + at.ToString("x4") + ": " + op.Name + " " + arg;
            else if (op.Name.StartsWith("ldc.r") || op.Name.StartsWith("ldc.i4") || op.OperandType == OperandType.InlineString || op.Name.StartsWith("call") || op.Name.StartsWith("newobj") || op.Name.StartsWith("ld") && arg.Length > 0 && op.OperandType != OperandType.ShortInlineVar || op.Name.StartsWith("st") && op.OperandType == OperandType.InlineField)
                yield return op.Name + " " + arg;
        }
    }
}

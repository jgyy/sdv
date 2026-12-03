// Profile: where an update's time goes, asked for when the game's speed is being looked into ("/profile?on=1", and
// "/profile?on=0" for the tally). The game's own update is the floor under every speed: at a fifth of a millisecond
// an update, sixty times the game's pace is three and a half thousand of them a second and most of every second.
// While on, the steps of an update and each place's share are timed (a stopwatch round each, by Harmony); off, the
// patches are taken out again and nothing is left in the way.

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using System.Reflection;
using HarmonyLib;
using Newtonsoft.Json.Linq;
using StardewValley;
using StardewValley.Locations;

namespace SdvBotBridge
{
    internal static class Profile
    {
        public static Harmony Harmony;
        private static readonly Dictionary<string, double> spent = new Dictionary<string, double>();
        private static readonly Dictionary<string, long> calls = new Dictionary<string, long>();
        private static readonly List<MethodBase> patched = new List<MethodBase>();
        private static int startTick;

        private static void Before(out long __state) => __state = Stopwatch.GetTimestamp();

        private static void After(long __state, MethodBase __originalMethod) => Add(__originalMethod.DeclaringType.Name + "." + __originalMethod.Name, __state);

        private static void AfterPlace(long __state, GameLocation location) => Add("place " + (location is MineShaft ? "MineShaft" : location?.Name ?? "?"), __state);

        private static void Add(string key, long from)
        {
            double ms = (Stopwatch.GetTimestamp() - from) * 1000.0 / Stopwatch.Frequency;
            spent[key] = spent.TryGetValue(key, out double v) ? v + ms : ms;
            calls[key] = calls.TryGetValue(key, out long n) ? n + 1 : 1;
        }

        /// <summary>The methods timed: the steps of Game1's update, the two halves of a place's update where a kind
        /// of place has its own, and what there are many of (animals, villagers, crops, things, sprites).</summary>
        private static IEnumerable<(MethodBase method, string after)> Targets()
        {
            const BindingFlags all = BindingFlags.Instance | BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly;
            IEnumerable<MethodBase> Named(Type t, params string[] names) => t.GetMethods(all).Where(m => names.Contains(m.Name) && !m.IsAbstract && !m.IsGenericMethod);
            foreach (var m in Named(typeof(Game1), "UpdateControlInput", "UpdateGameClock", "UpdateCharacters", "UpdateLocations", "UpdateOther", "updateMusic", "updateRaindropPosition", "UpdateViewPort", "updateActiveMenu"))
                yield return (m, nameof(After));
            foreach (var m in Named(typeof(Game1), "_UpdateLocation"))
                yield return (m, nameof(AfterPlace));
            foreach (var m in Named(typeof(Multiplayer), "UpdateEarly", "UpdateLate"))
                yield return (m, nameof(After));
            foreach (var t in new[] { typeof(GameLocation), typeof(Farm), typeof(MineShaft), typeof(Town), typeof(Forest), typeof(Mountain), typeof(Beach), typeof(AnimalHouse), typeof(FarmHouse), typeof(Desert), typeof(VolcanoDungeon), typeof(IslandLocation), typeof(IslandNorth), typeof(IslandSouth), typeof(IslandWest) })
                foreach (var m in Named(t, "UpdateWhenCurrentLocation", "updateEvenIfFarmerIsntHere"))
                    yield return (m, nameof(After));
            foreach (var m in Named(typeof(Farmer), "Update"))
                yield return (m, nameof(After));
            foreach (var m in Named(typeof(FarmAnimal), "updateWhenCurrentLocation", "updateWhenNotCurrentLocation"))
                yield return (m, nameof(After));
            foreach (var m in Named(typeof(NPC), "update"))
                yield return (m, nameof(After));
            foreach (var m in Named(typeof(StardewValley.Monsters.Monster), "update", "behaviorAtGameTick", "updateMovement"))
                yield return (m, nameof(After));
            foreach (var m in Named(typeof(Game1), "updateWeather", "updateCursorTileHint"))
                yield return (m, nameof(After));
            foreach (var m in Named(typeof(StardewValley.TerrainFeatures.HoeDirt), "tickUpdate"))
                yield return (m, nameof(After));
            foreach (var m in Named(typeof(StardewValley.Object), "updateWhenCurrentLocation"))
                yield return (m, nameof(After));
            foreach (var m in Named(typeof(TemporaryAnimatedSprite), "update"))
                yield return (m, nameof(After));
            foreach (var m in Named(typeof(StardewValley.BellsAndWhistles.Critter), "update"))
                yield return (m, nameof(After));
        }

        /// <summary>Begin timing (on), or end it and say where the time went (off): milliseconds and calls a name,
        /// the dearest first, over so many updates.</summary>
        public static JObject Set(bool on)
        {
            if (Harmony == null)
                return Util.Error("no patcher");
            var report = new JObject
            {
                ["ticks"] = patched.Count > 0 ? Game1.ticks - startTick : 0,
                ["ms"] = new JObject(spent.OrderByDescending(kv => kv.Value).Select(kv => new JProperty(kv.Key, new JArray(Math.Round(kv.Value, 1), calls[kv.Key])))),
            };
            foreach (var m in patched)
                Harmony.Unpatch(m, HarmonyPatchType.All, Harmony.Id);
            patched.Clear();
            spent.Clear();
            calls.Clear();
            if (on)
            {
                var before = new HarmonyMethod(typeof(Profile), nameof(Before));
                foreach (var (method, after) in Targets())
                {
                    try
                    {
                        Harmony.Patch(method, prefix: before, postfix: new HarmonyMethod(typeof(Profile), after));
                        patched.Add(method);
                    }
                    catch (Exception ex)
                    {
                        report["skipped " + method.DeclaringType.Name + "." + method.Name] = ex.Message;
                    }
                }
                startTick = Game1.ticks;
            }
            report["timing"] = patched.Count;
            return report;
        }
    }
}

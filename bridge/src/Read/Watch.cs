// Watch: two things the bot is told of besides the state, each kept as a short numbered list it reads off /state.
//
// The game's red messages ("Inventory Full", "Can't place that here", ...) as they are shown, with the code that
// showed them: the farmer ran into a full pack again and again and nobody could say where (the HUD keeps one for a
// few game seconds, gone before a look at sixty times the speed).
//
// The ten-minute steps of the clock that took longer than a second of the wall's, and where that time went: the
// game's own updates, answering the bot, waiting on the bot's next word, drawing, or the clock stood still (a menu,
// an event). The game runs as fast as the bot lets it, so a slow step is a bug to be found on one side or the other.
// (Not while the bot plays to be watched: it is slow on purpose then, seven seconds a step.)

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Linq;
using HarmonyLib;
using Newtonsoft.Json.Linq;
using StardewModdingAPI;
using StardewValley;

namespace SdvBotBridge
{
    internal static class Watch
    {
        /// <summary>Entries kept of each list.</summary>
        private const int Kept = 16;
        /// <summary>A ten-minute step slower than this (wall milliseconds) is reported.</summary>
        private const double SlowMs = 1000;
        private static readonly LinkedList<JObject> red = new LinkedList<JObject>();
        private static readonly LinkedList<JObject> slow = new LinkedList<JObject>();
        private static long redSeq, slowSeq;

        public static void Patch(Harmony harmony)
        {
            harmony.Patch(AccessTools.Method(typeof(Game1), nameof(Game1.showRedMessage), new[] { typeof(string), typeof(bool) }),
                prefix: new HarmonyMethod(typeof(Watch), nameof(RedPrefix)));
        }

        private static void Keep(LinkedList<JObject> list, JObject entry)
        {
            list.AddLast(entry);
            while (list.Count > Kept)
                list.RemoveFirst();
        }

        /// <summary>The first few callers outside the message's own plumbing: "Crop.harvest < HoeDirt.performUseAction".</summary>
        private static string Callers()
        {
            var names = new List<string>();
            foreach (var f in new StackTrace(2, false).GetFrames() ?? Array.Empty<StackFrame>())
            {
                var m = f.GetMethod();
                var t = m?.DeclaringType;
                if (m == null || t == null || m.Name.Contains("showRedMessage") || t == typeof(Watch))
                    continue;
                names.Add(t.Name + "." + m.Name);
                if (names.Count == 3)
                    break;
            }
            return string.Join(" < ", names);
        }

        private static void RedPrefix(string message)
        {
            try
            {
                var p = Game1.player;
                Keep(red, new JObject
                {
                    ["n"] = ++redSeq,
                    ["text"] = message,
                    ["from"] = Callers(),
                    ["location"] = Game1.currentLocation?.NameOrUniqueName,
                    ["x"] = p?.TilePoint.X,
                    ["y"] = p?.TilePoint.Y,
                    ["time"] = Game1.timeOfDay,
                    ["free"] = p?.freeSpotsInInventory(),
                    ["held"] = p?.ActiveObject?.QualifiedItemId,
                });
            }
            catch (Exception)
            {
                // (a report is never worth the game's message)
            }
        }

        // the clock's last ten-minute step: when it began on the wall, and the counters then
        private static int lastTime = -1, lastDay = -1;
        private static readonly Stopwatch wall = Stopwatch.StartNew();
        private static double at, update0, serve0, wait0;
        private static long frames0, extra0, requests0, stopped, drawn;
        private static Dictionary<string, double[]> by0 = new Dictionary<string, double[]>();
        private static readonly HashSet<string> stops = new HashSet<string>();

        /// <summary>Once a frame: count the frames the clock stood still, and close a ten-minute step when the clock
        /// moves on.</summary>
        public static void Frame()
        {
            if (!Context.IsWorldReady)
            {
                lastTime = -1;
                return;
            }
            // (the night is not ten minutes of the day: the tally of what was shipped and the save come with the clock
            // at six already, and the first step is counted from when the day begins)
            var menu = Game1.activeClickableMenu;
            if (Game1.newDay || Game1.showingEndOfNightStuff || menu is StardewValley.Menus.ShippingMenu || menu is StardewValley.Menus.SaveGameMenu)
            {
                lastTime = -1;
                return;
            }
            drawn++;
            if (!Game1.shouldTimePass())
            {
                stopped++;
                if (stops.Count < 4)
                    stops.Add(Game1.activeClickableMenu?.GetType().Name ?? (Game1.eventUp ? "event " + (Game1.CurrentEvent?.id ?? "") : Game1.paused ? "paused" : "frozen"));
            }
            int time = Game1.timeOfDay, day = Game1.Date.TotalDays;
            if (time == lastTime && day == lastDay)
                return;
            double now = wall.Elapsed.TotalMilliseconds;
            bool step = lastTime >= 0 && day == lastDay && Utility.ConvertTimeToMinutes(time) - Utility.ConvertTimeToMinutes(lastTime) == 10;
            if (step && now - at > SlowMs && !Pointer.On)
            {
                // the bot's requests in the step, the costliest first
                var asked = ModEntry.By
                    .Select(kv => (kv.Key, n: kv.Value[0] - (by0.TryGetValue(kv.Key, out var b) ? b[0] : 0), ms: kv.Value[1] - (by0.TryGetValue(kv.Key, out var c) ? c[1] : 0)))
                    .Where(r => r.n > 0)
                    .OrderByDescending(r => r.ms)
                    .Take(4)
                    .Select(r => new JArray(r.Key, (long)r.n, Math.Round(r.ms)));
                Keep(slow, new JObject
                {
                    ["n"] = ++slowSeq,
                    ["from"] = lastTime,
                    ["to"] = time,
                    ["ms"] = Math.Round(now - at),
                    ["update"] = Math.Round(Speed.MsUpdate - update0),
                    ["serve"] = Math.Round(Speed.MsServe - serve0),
                    ["wait"] = Math.Round(Speed.MsWait - wait0),
                    ["frames"] = Speed.Frames - frames0,
                    ["extra"] = Speed.Extra - extra0,
                    ["requests"] = ModEntry.Requests - requests0,
                    ["stopped"] = stopped,
                    ["drawn"] = drawn,
                    ["stops"] = new JArray(stops.ToArray()),
                    ["asked"] = new JArray(asked),
                    ["location"] = Game1.currentLocation?.NameOrUniqueName,
                    ["speed"] = Speed.Now,
                });
            }
            lastTime = time;
            lastDay = day;
            at = now;
            update0 = Speed.MsUpdate;
            serve0 = Speed.MsServe;
            wait0 = Speed.MsWait;
            frames0 = Speed.Frames;
            extra0 = Speed.Extra;
            requests0 = ModEntry.Requests;
            by0 = ModEntry.By.ToDictionary(kv => kv.Key, kv => (double[])kv.Value.Clone());
            stopped = 0;
            drawn = 0;
            stops.Clear();
        }

        /// <summary>For /state: both lists, newest last (the bot reads what is numbered past what it saw).</summary>
        public static JObject Json()
        {
            return new JObject { ["red"] = new JArray(red.ToArray()), ["slow"] = new JArray(slow.ToArray()) };
        }
    }
}

// The SMAPI entry point: starts the HTTP server and serves its requests on the game's own thread.
//
// A request waits in a queue until the next update. Actions are carried out before an update (Before), and every
// answer is written after it (After), so an action's answer already shows what it did, and an answer the bot replies
// to at once reaches the very next update (what the fishing minigame needs).
// Because nothing is answered off the game thread, a hung game answers nothing: the bot's supervisor sees it.
//
// The bot and the game keep in step (see Speed): a look can ask to be answered only once so much game time has gone
// by ("/state?after=N"), and while such a look waits the game runs its updates as fast as it can; while the bot is
// thinking, it does not run ahead. So the bot's waits are game time, whatever the speed, and the pulse (the count
// of that time) is the clock the bot keeps.
//
// An action the bot wants watched is acted out first, with a mouse pointer and the game's own menus (see Show): its
// request is taken up at once and answered when the show is over.
//
// The ping (GET /) also says which build of the bridge this is (a hash of the DLL it was loaded from) and which mods
// SMAPI loaded, so the bot can tell a game running an old bridge, or another mod that plays by itself, and restart it.

using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Threading;
using HarmonyLib;
using Microsoft.Xna.Framework.Audio;
using Newtonsoft.Json.Linq;
using StardewModdingAPI;
using StardewModdingAPI.Events;
using StardewValley;

namespace SdvBotBridge
{
    public class Config
    {
        public string Host { get; set; } = "127.0.0.1";
        public int Port { get; set; } = 15540;
        /// <summary>Keep playing while the window is in the background.</summary>
        public bool KeepRunningUnfocused { get; set; } = true;
        /// <summary>No sound while another window has the focus.</summary>
        public bool MuteWhenUnfocused { get; set; } = true;
        /// <summary>Updates per frame until the bot says otherwise (1: normal speed).</summary>
        public int Speed { get; set; } = 1;
        /// <summary>Pictures drawn a second (0: the screen's own rate).</summary>
        public int FrameRate { get; set; } = 0;
    }

    public class ModEntry : Mod
    {
        internal static ModEntry Instance;
        internal static IMonitor Log;
        /// <summary>A hash of the DLL this bridge was loaded from.</summary>
        internal static string Build = "";
        internal Config Config;
        private Server server;
        private readonly ConcurrentQueue<Request> incoming = new ConcurrentQueue<Request>();
        private readonly List<Request> applied = new List<Request>();
        /// <summary>Looks waiting for game time to go by.</summary>
        private readonly List<Request> parked = new List<Request>();
        /// <summary>Set when a request arrives.</summary>
        internal readonly AutoResetEvent Arrived = new AutoResetEvent(false);
        /// <summary>Game time as the bot counts its waits: 120 units are a second of the bot's patience. An update is
        /// worth one unit where the game may hurry, two where it takes care (a menu, a monster close by, a cast being
        /// timed): the waits the bot was tuned with, at double speed with those moments at normal speed.</summary>
        internal static long Pulse;
        /// <summary>Between SMAPI's UpdateTicking and UpdateTicked (it raises neither while the game saves).</summary>
        internal bool InTick;
        private readonly Stopwatch heard = Stopwatch.StartNew();
        /// <summary>A request is waiting to be taken up.</summary>
        internal bool Asked => !incoming.IsEmpty;
        /// <summary>The bot waits on the game: a look is to be answered later.</summary>
        internal bool Waiting => parked.Count > 0;
        /// <summary>The bot spoke a moment ago (its next word is worth waiting for).</summary>
        internal bool Talking => heard.ElapsedMilliseconds < 100;
        /// <summary>A request was taken up within this many milliseconds.</summary>
        internal bool HeardWithin(int ms) => heard.ElapsedMilliseconds < ms;

        /// <summary>A request whose show is over: answered after this update, as any action.</summary>
        internal void Deliver(Request req) => applied.Add(req);

        public override void Entry(IModHelper helper)
        {
            Instance = this;
            Log = Monitor;
            Config = helper.ReadConfig<Config>();
            try
            {
                Build = Util.Fnv1a(File.ReadAllBytes(Path.Combine(helper.DirectoryPath, "SdvBotBridge.dll")));
            }
            catch (Exception ex)
            {
                Monitor.Log($"could not read this bridge's own DLL: {ex.Message}", LogLevel.Trace);
            }
            var harmony = new Harmony(ModManifest.UniqueID);
            Profile.Harmony = harmony;
            Fishing.Patch(harmony);
            Arcade.Patch(harmony);
            Speed.Patch(harmony);
            Watch.Patch(harmony);
            Hud.Patch(harmony);
            Speed.Set(Config.Speed);
            helper.Events.GameLoop.UpdateTicking += OnUpdateTicking;
            helper.Events.GameLoop.UpdateTicked += OnUpdateTicked;
            helper.Events.Display.RenderedStep += Pointer.Draw;
            helper.Events.GameLoop.SaveLoaded += (s, e) => Settings.Apply(Config);
            // every place's map as its unlocks have left it, from the first morning on: the game applies them only
            // as the farmer walks in, so after a load the statue before the witch's cave stood again on the map,
            // the bridges were unmended, and the bot's routes through them were "no way" until someone went there
            helper.Events.GameLoop.DayStarted += (s, e) =>
            {
                try
                {
                    Utility.ForEachLocation(loc =>
                    {
                        if (loc != Game1.currentLocation)
                            loc.MakeMapModifications();
                        return true;
                    });
                }
                catch (Exception ex)
                {
                    Monitor.Log($"map modifications: {ex.Message}", LogLevel.Warn);
                }
            };
            // a walk still under way when the farmer passed out would carry on into the new day, in another place
            helper.Events.GameLoop.DayStarted += (s, e) =>
            {
                if (Game1.player != null)
                    Game1.player.controller = null;
            };
            helper.Events.GameLoop.GameLaunched += (s, e) =>
            {
                Settings.Apply(Config);
                Speed.Frame(Config.FrameRate);
                Pointer.Patch(harmony);
            };
            server = new Server(Config.Host, Config.Port, incoming, Arrived, Monitor);
            server.Start();
        }

        protected override void Dispose(bool disposing)
        {
            server?.Stop();
            base.Dispose(disposing);
        }

        private void OnUpdateTicking(object sender, UpdateTickingEventArgs e)
        {
            InTick = true;
            // (with its patch in place Speed runs the updates, and serves the bot around each)
            if (!Speed.Patched)
                Before();
        }

        private void OnUpdateTicked(object sender, UpdateTickedEventArgs e)
        {
            if (!Speed.Patched)
                After();
            InTick = false;
            Watch.Frame();
            Screen.Fit();
            Pointer.Settle();
            // after the frame's own updates, so this has the last word on what is heard
            Settings.Follow(!Config.MuteWhenUnfocused || Game1.game1.IsActive);
        }

        /// <summary>Before an update: what the bot asked for is carried out.</summary>
        internal void Before()
        {
            Fishing.BeforeFrame();
            Speed.SkipWarpFade();
            Speed.PassThroughVillagers();
            Show.Tick();
            while (incoming.TryDequeue(out var req))
                Take(req);
        }

        /// <summary>Requests taken up since the game started.</summary>
        internal static long Requests;
        /// <summary>What answering has cost the game's thread, by what was asked: (how often, milliseconds in all).</summary>
        internal static readonly Dictionary<string, double[]> By = new Dictionary<string, double[]>();

        private static void Tally(string what, long began)
        {
            if (!By.TryGetValue(what, out var t))
                By[what] = t = new double[2];
            t[0]++;
            t[1] += (Stopwatch.GetTimestamp() - began) * 1000.0 / Stopwatch.Frequency;
        }

        private void Take(Request req)
        {
            heard.Restart();
            Requests++;
            if (req.Method == "POST" && req.Path == "/act")
            {
                if (Show.Begin(req))
                    return;
                long began = Stopwatch.GetTimestamp();
                try
                {
                    req.Result = Actions.Run(req.Body);
                }
                catch (Exception ex)
                {
                    req.Result = Util.Error($"{ex.GetType().Name}: {ex.Message}");
                    Monitor.Log($"action failed: {ex}", LogLevel.Trace);
                }
                Tally("act " + (string)req.Body["action"], began);
            }
            else if (req.After > 0 && req.Path == "/state")
            {
                req.Due = Pulse + req.After;
                req.Mark = Speed.Mark();
                parked.Add(req);
                return;
            }
            applied.Add(req);
        }

        /// <summary>After an update: every answer that is due is written.</summary>
        internal void After()
        {
            Pulse += Speed.Careful() ? 2 : 1;
            Fishing.AfterFrame();
            Actions.AfterFrame();
            // a request that came in during the update is answered now too (it had nothing to apply)
            while (incoming.TryPeek(out var late) && late.Method == "GET")
            {
                incoming.TryDequeue(out late);
                Take(late);
            }
            // a look that waited long enough, or that something new has come up for (a menu, a bite, the end of a walk)
            if (parked.Count > 0)
            {
                int mark = Speed.Mark();
                for (int i = parked.Count - 1; i >= 0; i--)
                {
                    if (parked[i].Due <= Pulse || parked[i].Mark != mark)
                    {
                        applied.Add(parked[i]);
                        parked.RemoveAt(i);
                    }
                }
            }
            foreach (var req in applied)
            {
                JObject answer;
                long began = Stopwatch.GetTimestamp();
                try
                {
                    answer = req.Method == "POST" ? Actions.Finish(req.Result, req.Body) : Answer(req);
                }
                catch (Exception ex)
                {
                    answer = Util.Error($"{ex.GetType().Name}: {ex.Message}");
                    Monitor.Log($"request {req.Path} failed: {ex}", LogLevel.Trace);
                }
                // (the bot's clock: with what it looks at and does, not with the game's data sets)
                if (req.Path == "/state" || req.Path == "/act" || req.Path == "/")
                    answer["pulse"] = Pulse;
                Tally(req.Path, began);
                req.Reply(answer);
            }
            applied.Clear();
        }

        private static JObject Answer(Request req)
        {
            switch (req.Path)
            {
                case "/":
                    return new JObject
                    {
                        ["ok"] = true,
                        ["bridge"] = "SdvBotBridge",
                        ["version"] = "0.1.0",
                        ["build"] = Build,
                        ["game"] = Game1.version,
                        ["tick"] = Game1.ticks,
                        ["pulse"] = Pulse,
                        ["ready"] = Context.IsWorldReady,
                        ["speed"] = Speed.Factor,
                        ["farm_speed"] = Speed.FarmFactor,
                        ["speed_now"] = Speed.LastFrame,
                        ["fps"] = Speed.Fps,
                        ["human"] = Pointer.On,
                        ["update_us"] = Math.Round(Speed.UpdateMicros),
                        ["spent"] = new JObject { ["update"] = Math.Round(Speed.MsUpdate), ["serve"] = Math.Round(Speed.MsServe), ["wait"] = Math.Round(Speed.MsWait), ["frames"] = Speed.Frames, ["extra"] = Speed.Extra, ["requests"] = Requests },
                        ["by"] = new JObject(By.Select(kv => new JProperty(kv.Key, new JArray((long)kv.Value[0], Math.Round(kv.Value[1], 1))))),
                        ["map_ms"] = new JArray(Maps.Ms.Select(v => Math.Round(v, 1))),
                        ["focused"] = Game1.game1.IsActive,
                        ["audible"] = !Settings.Silenced,
                        ["volume"] = Game1.options == null ? null : new JArray(Game1.options.musicVolumeLevel, Game1.options.soundVolumeLevel, Game1.options.ambientVolumeLevel, Game1.options.footstepVolumeLevel),
                        ["mods"] = new JArray(Instance.Helper.ModRegistry.GetAll().Select(m => m.Manifest.UniqueID)),
                    };
                case "/state":
                    // (the stamps of the long lists the bot holds already: see Snapshot.Here)
                    long.TryParse(req.Query("o"), out Snapshot.HeldObjects);
                    long.TryParse(req.Query("d"), out Snapshot.HeldDirt);
                    return Snapshot.State();
                case "/chests":
                    return Snapshot.Chests();
                case "/works":
                    return Works.Report();
                case "/find":
                    return Context.IsWorldReady ? Extra.Find(req.Query("name")) : Util.Error("no save is loaded");
                case "/animals":
                    return Context.IsWorldReady ? Livestock.State() : Util.Error("no save is loaded");
                case "/events":
                    return Snapshot.Events(req.Query("location"));
                case "/map":
                    return Maps.Map(req.Query("location"));
                case "/graph":
                    return Maps.Graph();
                case "/island":
                    return Island.Report();
                case "/probe":
                    return Probe.At(req.Query("location"), req.Query("x"), req.Query("y"));
                case "/shore":
                    return Maps.Shore(req.Query("location"), int.TryParse(req.Query("min"), out int min) ? min : 1);
                case "/npcs":
                    return Progress.Npcs();
                case "/tiles":
                    return Maps.Tiles(req.Query("location"), req.Query("layer"), req.Query("index"));
                case "/progress":
                    return Progress.Report();
                case "/quests":
                    return Context.IsWorldReady ? Quests.Report() : Util.Error("no save is loaded");
                case "/data":
                    return DataExport.Set(req.Query("name"), req.Query("path"));
                case "/profile":
                    return Profile.Set(req.Query("on") == "1");
                case "/screen":
                    return Screen.Report();
                case "/sprite":
                    return Hud.Sprite(req.Query("x"), req.Query("y"), req.Query("w"), req.Query("h"));
                default:
                    return Util.Error($"no such endpoint: {req.Path}");
            }
        }
    }

    /// <summary>Settings the bot asks for whatever the save says: keep running in the background, and the volume.</summary>
    internal static class Settings
    {
        /// <summary>Every volume slider, 0 to 1; null leaves them as the player set them.</summary>
        public static float? Volume;
        /// <summary>The window is not focused and nothing is to be heard.</summary>
        public static bool Silenced { get; private set; }

        public static void Apply(Config config)
        {
            if (Game1.options == null)
                return;
            if (config.KeepRunningUnfocused)
                Game1.options.pauseWhenOutOfFocus = false;
                // no red square on the tile the farmer faces (the "tool hit location" marker)
                Game1.options.alwaysShowToolHitLocation = false;
                Game1.options.hideToolHitLocationWhenInMotion = true;
            if (Volume is float v)
            {
                // the options (saved with the game) and the sound engine, as the options menu's sliders set both
                Game1.options.musicVolumeLevel = v;
                Game1.options.soundVolumeLevel = v;
                Game1.options.ambientVolumeLevel = v;
                Game1.options.footstepVolumeLevel = v;
                if (!Silenced)
                    Sliders();
            }
        }

        /// <summary>
        /// Heard only when asked to be (the window is focused). The sound engine alone is turned down, so the sliders,
        /// and the save that keeps them, stay as they are. Every frame while silent: the game turns some back up by itself.
        /// </summary>
        public static void Follow(bool audible)
        {
            if (Game1.options == null)
                return;
            if (!audible)
            {
                Silenced = true;
                SoundEffect.MasterVolume = 0f;
                Engine(0f, 0f, 0f, 0f);
            }
            else if (Silenced)
            {
                Silenced = false;
                SoundEffect.MasterVolume = 1f;
                Sliders();
            }
        }

        /// <summary>The sound engine at what the sliders say.</summary>
        private static void Sliders()
        {
            var o = Game1.options;
            Engine(o.musicVolumeLevel, o.soundVolumeLevel, o.ambientVolumeLevel, o.footstepVolumeLevel);
        }

        private static void Engine(float music, float sound, float ambient, float footsteps)
        {
            Game1.musicPlayerVolume = music;
            Game1.ambientPlayerVolume = ambient;
            Game1.musicCategory.SetVolume(music);
            Game1.soundCategory.SetVolume(sound);
            Game1.ambientCategory.SetVolume(ambient);
            Game1.footstepCategory.SetVolume(footsteps);
        }
    }
}

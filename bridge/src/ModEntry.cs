// The SMAPI entry point: starts the HTTP server and serves its requests on the game's own thread.
//
// A request waits in a queue until the next frame. Actions are carried out at the start of the frame (UpdateTicking),
// and every answer is written after the frame has updated (UpdateTicked), so an action's answer already shows what it
// did, and an answer the bot replies to at once reaches the very next frame (what the fishing minigame needs).
// Because nothing is answered off the game thread, a hung game answers nothing: the bot's supervisor sees it.
//
// The ping (GET /) also says which build of the bridge this is (a hash of the DLL it was loaded from) and which mods
// SMAPI loaded, so the bot can tell a game running an old bridge, or another mod that plays by itself, and restart it.

using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Linq;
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
            Fishing.Patch(harmony);
            Speed.Patch(harmony);
            Speed.Set(Config.Speed);
            helper.Events.GameLoop.UpdateTicking += OnUpdateTicking;
            helper.Events.GameLoop.UpdateTicked += OnUpdateTicked;
            helper.Events.GameLoop.SaveLoaded += (s, e) => Settings.Apply(Config);
            // a walk still under way when the farmer passed out would carry on into the new day, in another place
            helper.Events.GameLoop.DayStarted += (s, e) =>
            {
                if (Game1.player != null)
                    Game1.player.controller = null;
            };
            helper.Events.GameLoop.GameLaunched += (s, e) => Settings.Apply(Config);
            server = new Server(Config.Host, Config.Port, incoming, Monitor);
            server.Start();
        }

        protected override void Dispose(bool disposing)
        {
            server?.Stop();
            base.Dispose(disposing);
        }

        private void OnUpdateTicking(object sender, UpdateTickingEventArgs e)
        {
            Fishing.BeforeFrame();
            Speed.SkipWarpFade();
            Speed.PassThroughVillagers();
            while (incoming.TryDequeue(out var req))
            {
                if (req.Method == "POST" && req.Path == "/act")
                {
                    try
                    {
                        req.Result = Actions.Run(req.Body);
                    }
                    catch (Exception ex)
                    {
                        req.Result = Util.Error($"{ex.GetType().Name}: {ex.Message}");
                        Monitor.Log($"action failed: {ex}", LogLevel.Trace);
                    }
                }
                applied.Add(req);
            }
        }

        private void OnUpdateTicked(object sender, UpdateTickedEventArgs e)
        {
            Fishing.AfterFrame();
            Actions.AfterFrame();
            // after the frame's own updates, so this has the last word on what is heard
            Settings.Follow(!Config.MuteWhenUnfocused || Game1.game1.IsActive);
            // a request that came in during the frame's update is answered now too (it had nothing to apply)
            while (incoming.TryPeek(out var late) && late.Method == "GET")
            {
                incoming.TryDequeue(out late);
                applied.Add(late);
            }
            foreach (var req in applied)
            {
                JObject answer;
                try
                {
                    answer = req.Method == "POST" ? Actions.Finish(req.Result, req.Body) : Answer(req);
                }
                catch (Exception ex)
                {
                    answer = Util.Error($"{ex.GetType().Name}: {ex.Message}");
                    Monitor.Log($"request {req.Path} failed: {ex}", LogLevel.Trace);
                }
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
                        ["ready"] = Context.IsWorldReady,
                        ["speed"] = Speed.Factor,
                        ["speed_now"] = Speed.LastFrame,
                        ["focused"] = Game1.game1.IsActive,
                        ["audible"] = !Settings.Silenced,
                        ["volume"] = Game1.options == null ? null : new JArray(Game1.options.musicVolumeLevel, Game1.options.soundVolumeLevel, Game1.options.ambientVolumeLevel, Game1.options.footstepVolumeLevel),
                        ["mods"] = new JArray(Instance.Helper.ModRegistry.GetAll().Select(m => m.Manifest.UniqueID)),
                    };
                case "/state":
                    return Snapshot.State();
                case "/chests":
                    return Snapshot.Chests();
                case "/animals":
                    return Context.IsWorldReady ? Livestock.State() : Util.Error("no save is loaded");
                case "/events":
                    return Snapshot.Events(req.Query("location"));
                case "/map":
                    return Maps.Map(req.Query("location"));
                case "/graph":
                    return Maps.Graph();
                case "/npcs":
                    return Progress.Npcs();
                case "/progress":
                    return Progress.Report();
                case "/quests":
                    return Context.IsWorldReady ? Quests.Report() : Util.Error("no save is loaded");
                case "/data":
                    return DataExport.Set(req.Query("name"));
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

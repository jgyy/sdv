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
                        ["mods"] = new JArray(Instance.Helper.ModRegistry.GetAll().Select(m => m.Manifest.UniqueID)),
                    };
                case "/state":
                    return Snapshot.State();
                case "/map":
                    return Maps.Map(req.Query("location"));
                case "/graph":
                    return Maps.Graph();
                case "/npcs":
                    return Progress.Npcs();
                case "/progress":
                    return Progress.Report();
                case "/data":
                    return DataExport.Set(req.Query("name"));
                default:
                    return Util.Error($"no such endpoint: {req.Path}");
            }
        }
    }

    /// <summary>Settings the bot needs whatever the player chose: keep running in the background, no sound.</summary>
    internal static class Settings
    {
        public static bool Muted;

        public static void Apply(Config config)
        {
            if (Game1.options == null)
                return;
            if (config.KeepRunningUnfocused)
                Game1.options.pauseWhenOutOfFocus = false;
            if (Muted)
            {
                Game1.options.musicVolumeLevel = 0f;
                Game1.options.soundVolumeLevel = 0f;
                Game1.options.ambientVolumeLevel = 0f;
                Game1.options.footstepVolumeLevel = 0f;
            }
        }
    }
}

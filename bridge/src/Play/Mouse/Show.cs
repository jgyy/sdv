// A show: an action acted out before it is done. The pointer glides to what it is for and clicks or drags, a menu is
// opened where a player would open one, and the action itself runs through the same code as without a show (Actions),
// so its checks, its effect and its answer are unchanged. The bot's request is answered when the show is over; the game
// runs at its own pace meanwhile (Speed.Safe).
//
// A scene (see Scenes) is a list of beats, each a glide or a pause in real time, with the action run between them. A
// show that runs too long, or whose world is taken away (the night, a minigame), is rushed: the beats are skipped and
// what is left to do is done at once. Nothing is ever left undone or done twice because of a show.

using System;
using System.Collections.Generic;
using System.Diagnostics;
using Microsoft.Xna.Framework;
using Newtonsoft.Json.Linq;
using StardewModdingAPI;
using StardewValley;
using StardewValley.Menus;

namespace SdvBotBridge
{
    /// <summary>One step of a scene: the pointer gliding to a target, or a pause.</summary>
    internal sealed class Beat
    {
        private static readonly Random random = new Random();
        private readonly Func<Vector2> target;
        private readonly double most;
        private double length, began;
        private Vector2 from, bend;

        private Beat(Func<Vector2> target, double ms)
        {
            this.target = target;
            most = ms;
        }

        public static Beat Wait(double ms) => new Beat(null, ms);

        /// <summary>To a target (window pixels, asked again every update: it may move), in at most this long.</summary>
        public static Beat Glide(Func<Vector2> target, double ms = 380) => new Beat(target, ms);

        public void Begin(double now)
        {
            began = now;
            length = most;
            if (target == null)
                return;
            from = Pointer.At;
            var way = target() - from;
            float far = way.Length();
            // longer ways take longer, but not in proportion; a hand does not move in a straight line
            length = far < 3f ? 0 : Math.Min(most, (60 + 55 * Math.Log(1 + far / 40, 2)) * (0.85 + 0.3 * random.NextDouble()));
            bend = far < 3f ? Vector2.Zero : new Vector2(-way.Y, way.X) * (float)(0.24 * random.NextDouble() - 0.12);
        }

        /// <summary>Has the beat run its course?</summary>
        public bool Step(double now, bool rush)
        {
            float t = rush || length <= 0 ? 1f : (float)Math.Min(1.0, (now - began) / length);
            if (target != null)
            {
                float eased = t * t * (3f - 2f * t);
                var to = target();
                Pointer.Move(Vector2.Lerp(from, to, eased) + bend * (4f * eased * (1f - eased)));
            }
            return t >= 1f;
        }
    }

    internal static class Show
    {
        /// <summary>The longest a show may take (the bot gives a request fifteen seconds).</summary>
        private const double LimitMs = 8000;

        private static readonly Stopwatch clock = Stopwatch.StartNew();
        private static Request request;
        private static IEnumerator<Beat> script;
        private static Beat beat;
        private static IClickableMenu opened;
        private static double began;
        private static bool rush;
        /// <summary>The scene has run its action, or a part of it.</summary>
        private static bool ran;

        /// <summary>What the action did, set by the scene that ran it.</summary>
        public static JObject Result;

        public static bool Busy => request != null;

        /// <summary>Is the menu the scene opened still the one on screen?</summary>
        public static bool Mine => opened != null && Game1.activeClickableMenu == opened;

        /// <summary>Take an action to act out. False: there is nothing to show, run it as usual.</summary>
        public static bool Begin(Request req)
        {
            try
            {
                string action = Util.Str(req.Body, "action");
                if (action == "configure" && req.Body["human"] != null)
                    Pointer.On = Util.Bool(req.Body, "human");
                // (a second action while one is acted out: the bot gave up waiting. The first is finished at once)
                if (request != null)
                {
                    rush = true;
                    Advance();
                }
                if (!Pointer.On || !Context.IsWorldReady || Game1.currentMinigame != null)
                    return false;
                var scene = Scenes.For(action, req.Body);
                if (scene == null)
                    return false;
                request = req;
                script = scene.GetEnumerator();
                beat = null;
                Result = null;
                rush = false;
                ran = false;
                began = clock.Elapsed.TotalMilliseconds;
                Advance();
                return true;
            }
            catch (Exception ex)
            {
                ModEntry.Log.Log($"no show for {Util.Str(req.Body, "action")}: {ex}", LogLevel.Warn);
                return false;
            }
        }

        /// <summary>Before each update.</summary>
        public static void Tick()
        {
            if (request == null)
                return;
            if (!Context.IsWorldReady || Game1.newDay || Game1.currentMinigame != null || clock.Elapsed.TotalMilliseconds - began > LimitMs)
                rush = true;
            Advance();
            // (the game asks this of its menus only while its window has the focus)
            if (Mine)
            {
                var p = Pointer.Ui;
                opened.performHoverAction(p.X, p.Y);
            }
        }

        private static void Advance()
        {
            try
            {
                while (request != null)
                {
                    if (beat != null && !beat.Step(clock.Elapsed.TotalMilliseconds, rush))
                        return;
                    if (!script.MoveNext())
                        break;
                    beat = script.Current;
                    beat.Begin(clock.Elapsed.TotalMilliseconds);
                }
            }
            catch (Exception ex)
            {
                ModEntry.Log.Log($"the show of {Util.Str(request.Body, "action")} broke off: {ex}", LogLevel.Warn);
            }
            Finish();
        }

        private static void Finish()
        {
            var done = request;
            if (done == null)
                return;
            // (a scene that broke before running its action: run it now, as without a show. One that broke part way
            // through is not run again, or the parts done would be done twice: the bot looks and decides again)
            var result = Result ?? (ran ? Util.Error("the show broke off part way") : Run(done.Body));
            Close();
            Pointer.Release();
            result["shown_ms"] = (long)(clock.Elapsed.TotalMilliseconds - began);
            done.Result = result;
            request = null;
            script = null;
            beat = null;
            Result = null;
            ModEntry.Instance.Deliver(done);
        }

        public static JObject Run(JObject body)
        {
            ran = true;
            try
            {
                var result = Actions.Run(body);
                // (some actions refuse with a menu up: shut the one the scene opened and ask again)
                if ((string)result["status"] == "error" && Mine && ((string)result["error"] ?? "").Contains("cannot move"))
                {
                    Close();
                    result = Actions.Run(body);
                }
                return result;
            }
            catch (Exception ex)
            {
                ModEntry.Log.Log($"action failed: {ex}", LogLevel.Trace);
                return Util.Error($"{ex.GetType().Name}: {ex.Message}");
            }
        }

        public static void Open(IClickableMenu menu)
        {
            Game1.player.controller = null;
            Game1.player.Halt();
            Game1.activeClickableMenu = menu;
            opened = menu;
        }

        /// <summary>A menu the game's own code has just opened is the scene's to close.</summary>
        public static void Adopt() => opened = Game1.activeClickableMenu;

        /// <summary>Shut the menu the scene opened (never one the game put up itself).</summary>
        public static void Close()
        {
            if (Mine)
            {
                opened.exitThisMenu();
                if (Game1.activeClickableMenu == opened)
                    Game1.exitActiveMenu();
            }
            opened = null;
        }
    }
}

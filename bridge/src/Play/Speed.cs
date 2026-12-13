// Speed: how many of the game's updates run, and when. The game updates sixty times a second and draws a picture
// after each one. Here the two are taken apart: the picture is drawn at the screen's own rate (Frame), and between two
// pictures the game runs as many updates as are wanted: none, one, or dozens. Every update is the game's own
// Game1.Update with its usual sixtieth of a second, under a clock that moves on by that much per update, so
// everything (the clock, walking, tool swings, NPCs, crops' and machines' timers) stays in step at any speed.
//
// The updates run from a Harmony patch on Game1.Update, beneath SMAPI's per-frame work, so SMAPI's events and the
// drawing still happen once a frame. The frame's own update is skipped (the prefix) and every update is a copy of
// Game1.Update as the game ships it (a reverse patch), so they cannot call back into this patch.
//
// The game and the bot keep in step. The bot's requests are served around each update (ModEntry.Before and After);
// the game runs ahead only while the bot waits on it (a look that asked to be answered after so much game time,
// "/state?after=N"), and stands still while the bot is thinking (for a moment: a bot gone quiet is not waited for).
// So a faster game costs the bot no reaction time: its waits are game time, exact to the update, and it is woken
// early when something new comes up (a menu, a bite, the end of a walk, a blow taken).
//
// Without a bot, at speed 1, and wherever the game is not simply playing (no world loaded, the night between two days
// and its screens: the day's save runs from one) the game keeps its own pace: one update for every sixtieth of a
// second gone by. The updates of a frame stop once they have taken its share of time, so a slow machine runs as
// fast as it can and the picture keeps its rate.

using System;
using System.Diagnostics;
using System.Linq;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using HarmonyLib;
using Microsoft.Xna.Framework;
using StardewModdingAPI;
using StardewValley;
using StardewValley.Menus;
using StardewValley.Monsters;
using StardewValley.Tools;

namespace SdvBotBridge
{
    internal static class Speed
    {
        /// <summary>How many updates to run per frame (1: normal speed). Set by the bot's "configure".</summary>
        public static volatile int Factor = 1;
        /// <summary>The same on the farm itself (0: as everywhere): with all that stands and grows there it is the
        /// heaviest place to draw and to follow by eye.</summary>
        public static volatile int FarmFactor = 0;
        /// <summary>The speed allowed where the farmer stands now.</summary>
        public static int Now => FarmFactor > 0 && Game1.currentLocation is Farm ? Math.Min(Factor, FarmFactor) : Factor;
        /// <summary>Updates run in the last frame (the speed actually reached).</summary>
        public static int LastFrame = 1;
        /// <summary>The share of a frame the updates (and the talk with the bot between them) may take: the rest is
        /// the picture's. (At six tenths a game asked for sixty times the speed reached thirty: the updates, the
        /// answers to the bot and the waits for its word filled the share and the rest of each frame was slept away.
        /// When the picture needs more than is left, a few pictures a second are dropped: the game's own loop makes
        /// up the updates.)</summary>
        private const double BudgetShare = 0.85;
        /// <summary>One update as the game sees it: a sixtieth of a second, whatever the frame rate.</summary>
        private static readonly TimeSpan Step = TimeSpan.FromTicks(166667);
        private const double StepMs = 1000.0 / 60.0;
        /// <summary>A monster this close (in tiles) has the bot's waits count double (it looks twice as often).</summary>
        private const int MonsterRange = 6;
        /// <summary>What an extra update takes, in microseconds (a running mean), for the bot's log.</summary>
        public static double UpdateMicros;
        /// <summary>Where the time goes, in milliseconds since the game started: in extra updates, in serving the
        /// bot's requests, in waiting for its next word; and the frames and extra updates counted.</summary>
        public static double MsUpdate, MsServe, MsWait;
        public static long Frames, Extra;
        private static bool patched;
        /// <summary>The updates are run from here (else the game runs its own, once a frame).</summary>
        public static bool Patched => patched && errors < 3;
        private static bool inside;
        private static int errors;
        /// <summary>The game's clock as the game sees it (the sum of every update's length).</summary>
        private static TimeSpan clock = TimeSpan.MinValue;
        /// <summary>The wall clock, and when the frame before this one began.</summary>
        private static readonly Stopwatch real = Stopwatch.StartNew();
        private static double frameAt;
        /// <summary>Milliseconds from one picture to the next.</summary>
        private static double frameMs = StepMs;
        /// <summary>Updates owed at the game's own pace (one for each sixtieth of a second gone by), and updates the
        /// speed asked for still allows.</summary>
        private static double owed, allowed;

        public static void Patch(Harmony harmony)
        {
            try
            {
                var update = AccessTools.DeclaredMethod(typeof(Game1), "Update", new[] { typeof(GameTime) });
                if (update == null)
                    throw new MissingMethodException("Game1.Update(GameTime)");
                harmony.CreateReversePatcher(update, new HarmonyMethod(typeof(Speed), nameof(UpdateOnce))).Patch();
                harmony.Patch(update, prefix: new HarmonyMethod(typeof(Speed), nameof(Prefix)), postfix: new HarmonyMethod(typeof(Speed), nameof(Postfix)));
                patched = true;
            }
            catch (Exception ex)
            {
                ModEntry.Log.Log($"the speed-up is not available: {ex.Message}", LogLevel.Warn);
            }
        }

        public static void Set(int factor)
        {
            Factor = patched ? Math.Clamp(factor, 1, 100) : 1;
            errors = 0;
        }

        public static void SetFarm(int factor)
        {
            FarmFactor = Math.Clamp(factor, 0, 100);
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct SdlMode
        {
            public uint Format;
            public int Width, Height, RefreshRate;
            public IntPtr DriverData;
        }

        /// <summary>SDL as the game ships it: its file is named differently on each system.</summary>
        internal const string Sdl = "SDL2";
        private static readonly string[] SdlFiles = { "libSDL2-2.0.so.0", "libSDL2-2.0.0.dylib", "SDL2.dll" };
        private static bool sdlResolved;

        [DllImport(Sdl, EntryPoint = "SDL_GetCurrentDisplayMode")]
        private static extern int SdlCurrentMode(int display, out SdlMode mode);

        [DllImport(Sdl, EntryPoint = "SDL_GetWindowDisplayIndex")]
        private static extern int SdlDisplayOf(IntPtr window);

        /// <summary>Have "SDL2" mean the game's own copy of SDL, whatever this system calls its file (Linux, macOS,
        /// Windows): first the one in the game's folder, then wherever the system finds one by that name.</summary>
        internal static void ResolveSdl()
        {
            if (sdlResolved)
                return;
            sdlResolved = true;
            NativeLibrary.SetDllImportResolver(typeof(Speed).Assembly, (name, assembly, path) =>
            {
                if (name != Sdl)
                    return IntPtr.Zero;
                foreach (string file in SdlFiles)
                {
                    if (NativeLibrary.TryLoad(System.IO.Path.Combine(AppContext.BaseDirectory, file), out IntPtr inGame))
                        return inGame;
                    if (NativeLibrary.TryLoad(file, assembly, path, out IntPtr found))
                        return found;
                }
                return IntPtr.Zero;
            });
        }

        /// <summary>The refresh rate of the screen the game's window is on (60 when it cannot be told).</summary>
        private static int ScreenRate()
        {
            try
            {
                ResolveSdl();
                int display = Math.Max(0, SdlDisplayOf(Game1.game1.Window.Handle));
                if (SdlCurrentMode(display, out var mode) == 0 && mode.RefreshRate >= 30)
                    return mode.RefreshRate;
            }
            catch (Exception ex)
            {
                ModEntry.Log.Log($"the screen's refresh rate is not known ({ex.GetType().Name}): sixty pictures a second", LogLevel.Trace);
            }
            return 60;
        }

        /// <summary>Pictures a second, as set.</summary>
        public static int Fps => (int)Math.Round(1000.0 / frameMs);

        /// <summary>Pictures a second where lava flows (the volcano's floors and caldera, the Mines' fiery floors):
        /// every tile of lava is drawn anew for each picture, and at the screen's 165 a second the drawing took the time
        /// the updates wanted, the picture stuttered and the game's clock slowed. The pictures asked for, and those set
        /// now.</summary>
        private const int LavaFps = 60;
        private static int askedFps;
        private static bool lavaNow;

        /// <summary>Is this a place whose lava makes every picture dear?</summary>
        private static bool Lava(GameLocation loc)
        {
            return loc is StardewValley.Locations.VolcanoDungeon || loc?.Name == "Caldera" || loc is StardewValley.Locations.MineShaft shaft && shaft.getMineArea() == 80;
        }

        /// <summary>Pictures a second: the screen's own rate (0), or as told; sixty at most where lava flows. (Only with
        /// the updates run from here: the game's own loop makes one update for every picture.)</summary>
        public static int Frame(int fps)
        {
            askedFps = fps;
            return ApplyFrame();
        }

        private static int ApplyFrame()
        {
            if (!patched || GameRunner.instance == null)
                return 60;
            try
            {
                int fps = askedFps <= 0 ? ScreenRate() : askedFps;
                fps = Math.Clamp(fps < 30 ? 60 : fps, 30, 360);
                if (lavaNow)
                    fps = Math.Min(fps, LavaFps);
                GameRunner.instance.TargetElapsedTime = TimeSpan.FromSeconds(1.0 / fps);
                frameMs = 1000.0 / fps;
            }
            catch (Exception ex)
            {
                ModEntry.Log.Log($"the frame rate stays as it is: {ex.Message}", LogLevel.Warn);
            }
            return Fps;
        }

        /// <summary>Into a place with lava, or out of one: the pictures' rate set again.</summary>
        private static void CheckLava()
        {
            bool lava = Context.IsWorldReady && Lava(Game1.currentLocation);
            if (lava != lavaNow)
            {
                lavaNow = lava;
                ApplyFrame();
            }
        }

        /// <summary>Game1.Update as the game ships it, without this patch (Harmony writes its body).</summary>
        [MethodImpl(MethodImplOptions.NoInlining)]
        private static void UpdateOnce(Game1 instance, GameTime time)
        {
            _ = instance;
            _ = time;
            throw new NotImplementedException("written by Harmony");
        }

        /// <summary>The frame's own update: skipped while the updates are run from the postfix; while SMAPI holds its
        /// events back (the game saves or loads) it runs at the game's own pace.</summary>
        private static bool Prefix(ref GameTime gameTime)
        {
            CheckLava();
            double now = real.Elapsed.TotalMilliseconds;
            double gone = Math.Min(now - frameAt, 100.0);
            frameAt = now;
            owed = Math.Min(owed + gone / StepMs, 3.0);
            // (the speed asked for: so many updates for each sixtieth of a second; a frame's worth saved up at most)
            int speed = Now;
            allowed = Math.Min(allowed + gone / StepMs * speed, frameMs / StepMs * speed + 1.0);
            if (clock == TimeSpan.MinValue)
                clock = gameTime.TotalGameTime;
            var entry = ModEntry.Instance;
            if (entry != null && entry.InTick && errors < 3)
                return false;
            if (owed < 1.0)
                return false;
            owed -= 1.0;
            clock += Step;
            gameTime = new GameTime(clock, Step);
            return true;
        }

        private static void Postfix(Game1 __instance)
        {
            LastFrame = 0;
            var entry = ModEntry.Instance;
            if (inside || entry == null || !entry.InTick || errors >= 3)
                return;
            inside = true;
            var watch = Stopwatch.StartNew();
            double budget = Math.Max(2.0, frameMs * BudgetShare);
            Frames++;
            try
            {
                while (true)
                {
                    bool asked = entry.Asked, waiting = entry.Waiting;
                    // the bot is driving: it has asked for something, waits on the game, or spoke a moment ago
                    if (!(Factor > 1 && Safe() && (asked || waiting || entry.Talking)))
                    {
                        // the game's own pace: one update for each sixtieth of a second gone by
                        if (owed < 1.0)
                            break;
                        owed -= 1.0;
                        Run(__instance, entry, watch);
                        continue;
                    }
                    owed = 0;
                    double now = watch.Elapsed.TotalMilliseconds;
                    if (now >= budget)
                        break;
                    if (asked || waiting)
                    {
                        // a request to serve, or a look waiting for game time to go by: one more update, up to the
                        // speed asked for
                        if (allowed < 1.0)
                            break;
                        allowed -= 1.0;
                        Run(__instance, entry, watch);
                        continue;
                    }
                    // the bot is thinking: the game stands still and waits for its word
                    bool word = entry.Arrived.WaitOne(TimeSpan.FromMilliseconds(budget - now));
                    MsWait += watch.Elapsed.TotalMilliseconds - now;
                    if (!word)
                        break;
                }
            }
            catch (Exception ex)
            {
                errors++;
                ModEntry.Log.Log($"an update failed: {ex}", errors <= 3 ? LogLevel.Warn : LogLevel.Trace);
                if (errors >= 3)
                {
                    Factor = 1;
                    ModEntry.Log.Log("updates run from the bridge keep failing: the game runs its own from here on, at normal speed", LogLevel.Warn);
                }
            }
            finally
            {
                inside = false;
            }
        }

        /// <summary>One update, with the bot's requests served around it.</summary>
        private static void Run(Game1 game, ModEntry entry, Stopwatch watch)
        {
            double began = watch.Elapsed.TotalMilliseconds;
            entry.Before();
            double before = watch.Elapsed.TotalMilliseconds, after = before;
            try
            {
                clock += Step;
                UpdateOnce(game, new GameTime(clock, Step));
                LastFrame++;
                Extra++;
                after = watch.Elapsed.TotalMilliseconds;
                UpdateMicros = UpdateMicros <= 0 ? (after - before) * 1000 : UpdateMicros * 0.99 + (after - before) * 10;
            }
            finally
            {
                // (whatever became of the update, what was asked is answered)
                entry.After();
                MsUpdate += after - before;
                MsServe += before - began + watch.Elapsed.TotalMilliseconds - after;
            }
        }

        /// <summary>May the game be hurried at all right now? Not without a world, nor through the fade into the night
        /// (the new day is worked out in it). The night's own screens are hurried like the day: the tally of what
        /// was shipped, the levels gained and the save are timers on the game's clock (three and a half seconds for
        /// the tally to appear, two before the date turns, one and a half of "saved", two more at the end), and at
        /// the game's own pace they were ten seconds of every thirty-eight-second day. The save itself is written in
        /// one long update whatever the pace, and while it is written SMAPI holds its events back and nothing is run
        /// from here.</summary>
        private static bool Safe()
        {
            // (an action being acted out is watched: at the game's own pace)
            if (Show.Busy || !Context.IsWorldReady || Game1.player == null || Game1.currentLocation == null)
                return false;
            var menu = Game1.activeClickableMenu;
            bool night = menu is SaveGameMenu || menu is ShippingMenu || menu is LevelUpMenu;
            if (Game1.gameMode != Game1.playingGameMode || Game1.newDay || (Game1.showingEndOfNightStuff && !night))
                return false;
            return !(menu is TitleMenu);
        }

        /// <summary>Moments the bot was tuned to meet at normal speed (its waits count double there): a menu open, a
        /// cast being timed, a bite to hook, a monster close by; and anything outside plain play.</summary>
        public static bool Careful()
        {
            if (!Context.IsWorldReady || Game1.player == null || Game1.currentLocation == null)
                return true;
            if (Game1.gameMode != Game1.playingGameMode || Game1.newDay || Game1.activeClickableMenu != null)
                return true;
            var p = Game1.player;
            // (a meal goes at the faster pace: begun at normal speed it was seen never to end)
            if (p.isEating)
                return false;
            if (p.CurrentTool is FishingRod rod && (rod.isTimingCast || (rod.isNibbling && !rod.hit && !rod.isReeling && !rod.pullingOutOfWater && !rod.fishCaught)))
                return true;
            var here = p.TilePoint;
            return Game1.currentLocation.characters.OfType<Monster>().Any(m => m.Health > 0 && Util.Distance(m.TilePoint, here) <= MonsterRange);
        }

        /// <summary>What a waiting look is woken early for: this changes when a menu or a cutscene comes or goes,
        /// the farmer is somewhere else, the rod is doing something new, a walk has ended, or health was lost.</summary>
        public static int Mark()
        {
            if (!Context.IsWorldReady || Game1.player == null)
                return -1;
            var p = Game1.player;
            int mark = Game1.activeClickableMenu?.GetType().GetHashCode() ?? 0;
            // (and the end of a tool's swing, and the farmer free to move again: the bot waits those out in one look,
            // where it used to ask every tenth of a second whether the swing was over)
            mark = mark * 31 + (Game1.eventUp ? 1 : 0) + (Game1.newDay ? 2 : 0) + (p.controller != null ? 4 : 0) + (p.UsingTool ? 8 : 0) + (p.CanMove ? 16 : 0) + (p.isEating ? 32 : 0);
            mark = mark * 31 + (Game1.currentLocation?.NameOrUniqueName.GetHashCode() ?? 0);
            mark = mark * 31 + Fishing.Phase().GetHashCode();
            mark = mark * 31 + p.health;
            return mark;
        }

        /// <summary>The fade to black and back around a warp (walking from one area into the next) takes over a
        /// second each way, with the farmer held still: both halves are finished at once. Cutscenes, the night and
        /// menus keep their own fades.</summary>
        public static void SkipWarpFade()
        {
            if (!StardewModdingAPI.Context.IsWorldReady || !Game1.fadeToBlack || Game1.globalFade || Game1.eventUp || Game1.CurrentEvent != null
                || Game1.newDay || Game1.activeClickableMenu != null || Game1.killScreen)
                return;
            if (Game1.fadeIn && Game1.locationRequest == null)
                return;
            // a walk still pushing at the map's edge asks for the warp again every tick, and each asking starts the
            // fade over (the farmer stood there two and a half seconds, until the bot ended the walk): the walk ends
            // the moment its warp begins
            if (Game1.locationRequest != null && Game1.player.controller != null)
            {
                Game1.player.controller = null;
                Game1.player.Halt();
            }
            Game1.fadeToBlackAlpha = Game1.fadeIn ? 1.2f : -0.2f;
        }

        /// <summary>Villagers, pets and children standing in the way no longer stop the farmer: they are walked
        /// through, as the game lets the farmer do after pushing at one for a while. (Monsters and the horse stay
        /// solid.)</summary>
        public static void PassThroughVillagers()
        {
            if (!StardewModdingAPI.Context.IsWorldReady || Game1.eventUp || Game1.currentLocation == null)
                return;
            foreach (var c in Game1.currentLocation.characters)
            {
                if (c is StardewValley.Monsters.Monster || c is StardewValley.Characters.Horse)
                    continue;
                c.farmerPassesThrough = true;
            }
        }
}
}

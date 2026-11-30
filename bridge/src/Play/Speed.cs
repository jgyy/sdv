// Speed: the game runs several ordinary updates for every frame it draws, so everything (the clock, walking, tool
// swings, NPCs, crops' and machines' timers) happens that many times faster, and in step: each extra update is the
// game's own Game1.Update with the usual frame length, under a clock that moves on one frame per update.
//
// The extra updates run inside Game1.Update, beneath SMAPI's per-frame work, so SMAPI's events, the bot's requests
// and the drawing still happen once a frame. They are a copy of Game1.Update as the game ships it (a Harmony reverse
// patch), so they cannot call back into this patch.
//
// The game runs at normal speed whenever exact timing matters or there is nothing to speed up: no world loaded, a menu
// open (the clock stands still then anyway, and the day's save runs from one), the night between two days, a cast
// charging or a bite waiting to be hooked (the bot times those frame by frame; the minigame is a menu), and a
// monster close by (the bot reacts once a frame). Extra updates stop for the frame once they have taken most of it, so a slow machine runs as
// fast as it can rather than falling behind; and after repeated errors in them the speed-up turns itself off.

using System;
using System.Diagnostics;
using System.Linq;
using System.Runtime.CompilerServices;
using HarmonyLib;
using Microsoft.Xna.Framework;
using StardewModdingAPI;
using StardewValley;
using StardewValley.Monsters;
using StardewValley.Tools;

namespace SdvBotBridge
{
    internal static class Speed
    {
        /// <summary>How many updates to run per frame (1: normal speed). Set by the bot's "configure".</summary>
        public static volatile int Factor = 1;
        /// <summary>Updates run in the last frame (the speed actually reached).</summary>
        public static int LastFrame = 1;
        /// <summary>Milliseconds of a frame the extra updates may take.</summary>
        private const double BudgetMs = 13.0;
        /// <summary>A monster this close (in tiles) puts the game back to normal speed. (Checked before every extra
        /// update, so one closing in is met at normal speed; a wider range left the whole of a mine floor slow.)</summary>
        private const int MonsterRange = 6;
        private static bool patched;
        private static bool inside;
        private static int errors;
        /// <summary>The game's clock as the faster game sees it (the sum of every update's length).</summary>
        private static TimeSpan clock = TimeSpan.MinValue;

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
            Factor = patched ? Math.Clamp(factor, 1, 20) : 1;
            errors = 0;
        }

        /// <summary>Game1.Update as the game ships it, without this patch (Harmony writes its body).</summary>
        [MethodImpl(MethodImplOptions.NoInlining)]
        private static void UpdateOnce(Game1 instance, GameTime time)
        {
            _ = instance;
            _ = time;
            throw new NotImplementedException("written by Harmony");
        }

        private static void Prefix(ref GameTime gameTime)
        {
            if (inside)
                return;
            // the game sees a clock that has moved on by every update run so far (at normal speed: the real one)
            clock = clock == TimeSpan.MinValue ? gameTime.TotalGameTime : clock + gameTime.ElapsedGameTime;
            gameTime = new GameTime(clock, gameTime.ElapsedGameTime, gameTime.IsRunningSlowly);
        }

        private static void Postfix(Game1 __instance, GameTime gameTime)
        {
            LastFrame = 1;
            int factor = Factor;
            var step = gameTime.ElapsedGameTime;
            if (inside || factor <= 1 || step <= TimeSpan.Zero || !Wanted())
                return;
            inside = true;
            var watch = Stopwatch.StartNew();
            try
            {
                for (int i = 1; i < factor && watch.Elapsed.TotalMilliseconds < BudgetMs && Wanted(); i++)
                {
                    clock += step;
                    UpdateOnce(__instance, new GameTime(clock, step));
                    LastFrame++;
                }
            }
            catch (Exception ex)
            {
                errors++;
                ModEntry.Log.Log($"an extra update failed: {ex}", LogLevel.Trace);
                if (errors >= 3)
                {
                    Factor = 1;
                    ModEntry.Log.Log("extra updates keep failing: back to normal speed until the bot asks again", LogLevel.Warn);
                }
            }
            finally
            {
                inside = false;
            }
        }

        /// <summary>Is it safe and useful to run the game faster right now?</summary>
        private static bool Wanted()
        {
            if (!Context.IsWorldReady || Game1.player == null || Game1.currentLocation == null)
                return false;
            if (Game1.gameMode != Game1.playingGameMode || Game1.newDay || Game1.activeClickableMenu != null)
                return false;
            var p = Game1.player;
            // a meal begun at normal speed never ends (seen live: still eating after many seconds), and the sooner it
            // is over with a monster about the better
            if (p.isEating)
                return true;
            // charging a cast and a bite waiting to be hooked need the bot's timing; the rest of fishing (the wait, the
            // animations either side of the minigame) goes faster. Checked before every extra update, so a nibble is
            // met at normal speed. (The minigame is a menu: normal speed anyway.)
            if (p.CurrentTool is FishingRod rod && (rod.isTimingCast || (rod.isNibbling && !rod.hit && !rod.isReeling && !rod.pullingOutOfWater && !rod.fishCaught)))
                return false;
            var here = p.TilePoint;
            return !Game1.currentLocation.characters.OfType<Monster>().Any(m => m.Health > 0 && Util.Distance(m.TilePoint, here) <= MonsterRange);
        }
    
        /// <summary>The fade to black and back around a warp (walking from one area into the next) takes over a
        /// second each way, with the farmer held still: both halves are finished at once. Cutscenes, the night and
        /// menus keep their own fades.</summary>
        public static void SkipWarpFade()
        {
            if (!StardewModdingAPI.Context.IsWorldReady || !Game1.fadeToBlack || Game1.globalFade || Game1.eventUp || Game1.CurrentEvent != null
                || Game1.newDay || Game1.activeClickableMenu != null)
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

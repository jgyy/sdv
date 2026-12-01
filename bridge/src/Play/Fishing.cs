// Fishing: what the rod and the minigame are doing, and holding the use-tool button for the bot.
//
// The game reads "is the tool button held" through Game1.isOneOfTheseKeysDown(state, options.useToolButton), both
// while charging a cast (FishingRod.tickUpdate) and in the minigame (BobberBar.update). One Harmony postfix on that
// method makes it say "held" while the bot wants it held. (The only other patch is Speed's, on Game1.Update.)

using System;
using System.Linq;
using HarmonyLib;
using Microsoft.Xna.Framework.Input;
using Newtonsoft.Json.Linq;
using StardewValley;
using StardewValley.Menus;
using StardewValley.Tools;

namespace SdvBotBridge
{
    internal static class Fishing
    {
        /// <summary>The bot holds the use-tool button.</summary>
        public static volatile bool Hold;
        /// <summary>Charging a cast: let go once the power reaches this.</summary>
        private static float castPower = -1f;
        private static int castTicks;
        /// <summary>Frames left of the press that puts a caught fish away.</summary>
        private static int pressTicks;

        public static void Patch(Harmony harmony)
        {
            var original = AccessTools.Method(typeof(Game1), nameof(Game1.isOneOfTheseKeysDown), new[] { typeof(KeyboardState), typeof(InputButton[]) });
            harmony.Patch(original, postfix: new HarmonyMethod(typeof(Fishing), nameof(HeldPostfix)));
        }

        private static void HeldPostfix(InputButton[] keys, ref bool __result)
        {
            if (Hold && Game1.options != null && ReferenceEquals(keys, Game1.options.useToolButton))
                __result = true;
        }

        public static FishingRod Rod() => Game1.player?.CurrentTool as FishingRod;

        /// <summary>"" (not fishing) or what the rod is doing.</summary>
        public static string Phase()
        {
            if (Game1.activeClickableMenu is BobberBar)
                return "minigame";
            var rod = Rod();
            if (rod == null || !(Game1.player.UsingTool || rod.inUse()))
                return "";
            if (rod.isTimingCast)
                return "timing";
            if (rod.isCasting || rod.castedButBobberStillInAir)
                return "casting";
            if (rod.showingTreasure)
                return "treasure";
            if (rod.fishCaught)
                return "caught";
            if (rod.isNibbling && !rod.isReeling && !rod.hit)
                return "nibble";
            if (rod.isReeling || rod.pullingOutOfWater || rod.hit)
                return "reeling";
            if (rod.isFishing)
                return "waiting";
            return "";
        }

        public static JObject State()
        {
            var o = new JObject { ["phase"] = Phase(), ["power"] = Rod()?.castingPower ?? 0f };
            if (Rod() is FishingRod r && r.inUse())
            {
                // the rod's own flags, for the log when something does not move on
                var flags = new (bool, string)[] {
                    (r.isTimingCast, "timing"), (r.isCasting, "casting"), (r.castedButBobberStillInAir, "in_air"), (r.isFishing, "fishing"),
                    (r.isNibbling, "nibbling"), (r.hit, "hit"), (r.isReeling, "reeling"), (r.pullingOutOfWater, "pulling"),
                    (r.fishCaught, "caught"), (r.showingTreasure, "treasure"), (r.treasureCaught, "treasure_caught"),
                };
                o["flags"] = string.Join(" ", flags.Where(f => f.Item1).Select(f => f.Item2));
            }
            if (Game1.activeClickableMenu is BobberBar bar)
            {
                o["bar"] = new JObject
                {
                    ["fish"] = bar.bobberPosition,
                    ["fish_speed"] = bar.bobberSpeed,
                    ["fish_target"] = bar.bobberTargetPosition,
                    ["bar"] = bar.bobberBarPos,
                    ["height"] = bar.bobberBarHeight,
                    ["speed"] = bar.bobberBarSpeed,
                    ["progress"] = bar.distanceFromCatching,
                    ["difficulty"] = bar.difficulty,
                    ["in_bar"] = bar.bobberInBar,
                    ["motion"] = bar.motionType,
                    ["sink"] = bar.floaterSinkerAcceleration,
                    ["fish_id"] = bar.whichFish,
                    // a treasure chest on the track, shown and not yet caught: where (else -1)
                    ["treasure"] = bar.treasure && !bar.treasureCaught && bar.treasureAppearTimer <= 0 ? bar.treasurePosition : -1f,
                };
            }
            return o;
        }

        /// <summary>Start of a frame: let go of a charged cast; never leave the button held by mistake.</summary>
        public static void BeforeFrame()
        {
            var rod = Rod();
            if (castPower >= 0f)
            {
                castTicks++;
                if (rod == null || !rod.isTimingCast || rod.castingPower >= castPower || castTicks > 180)
                {
                    Hold = false;
                    castPower = -1f;
                }
            }
            else if (pressTicks > 0)
            {
                if (--pressTicks == 0 || rod == null || !rod.fishCaught)
                {
                    pressTicks = 0;
                    Hold = false;
                }
            }
            else if (Hold && !(Game1.activeClickableMenu is BobberBar))
            {
                Hold = false;
            }
        }

        public static void AfterFrame()
        {
        }

        public static JObject Cast(int slot, int dir, float power)
        {
            var p = Game1.player;
            if (slot >= 0 && slot < p.Items.Count && p.Items[slot] is FishingRod)
                p.CurrentToolIndex = slot;
            if (Rod() == null)
                return Util.Error("no fishing rod in hand");
            if (!p.CanMove || p.UsingTool)
                return Util.Error("the player is busy");
            if (dir >= 0)
                p.faceDirection(dir);
            Game1.wasMouseVisibleThisFrame = false;
            p.BeginUsingTool();
            castPower = Math.Clamp(power, 0.05f, 1f);
            castTicks = 0;
            Hold = true;
            // start the charge just short of the power wanted: the cast goes with it whether the game lets go on its
            // first tick or keeps charging until the button is seen to be released
            if (Rod() is FishingRod rod && rod.isTimingCast)
                rod.castingPower = Math.Max(0f, castPower - 0.015f);
            return Util.Ok("casting");
        }

        public static JObject Hook()
        {
            var rod = Rod();
            if (rod == null || !rod.isNibbling || rod.hit)
                return Util.Error("nothing is biting");
            Game1.wasMouseVisibleThisFrame = false;
            Game1.pressUseToolButton();
            if (!rod.hit && rod.isNibbling)
                rod.DoFunction(Game1.currentLocation, (int)rod.bobber.X, (int)rod.bobber.Y, 1, Game1.player);
            return Util.Ok("hooked");
        }

        public static JObject SetHold(bool hold)
        {
            if (!(Game1.activeClickableMenu is BobberBar))
            {
                Hold = false;
                return Util.Error("no fishing minigame");
            }
            Hold = hold;
            return Util.Ok();
        }

        /// <summary>Put the caught fish away (the click after the catch).</summary>
        public static JObject Dismiss()
        {
            var rod = Rod();
            if (rod == null || !rod.fishCaught)
                return Util.Error("no fish to put away");
            // the rod looks for the button held down while it shows the catch
            Hold = true;
            pressTicks = 3;
            return Util.Ok();
        }

        /// <summary>Reel in with nothing on the line.</summary>
        public static JObject Stop()
        {
            var rod = Rod();
            if (rod == null || !rod.isFishing || rod.isNibbling)
                return Util.Error("not waiting for a bite");
            Game1.wasMouseVisibleThisFrame = false;
            Game1.pressUseToolButton();
            return Util.Ok();
        }
    }
}

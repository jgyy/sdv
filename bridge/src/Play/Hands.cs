// POST /act's actions that work with what is in the farmer's hand where the farmer stands: the touch action of the
// tile stood on, the forge, and meals (eaten, and finished when their animation was cut off). Each ends in the game's
// own method for it.

using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.Xna.Framework;
using Newtonsoft.Json.Linq;
using StardewModdingAPI;
using StardewValley;
using StardewValley.Buildings;
using StardewValley.Inventories;
using StardewValley.Locations;
using StardewValley.Menus;
using StardewValley.Objects;
using StardewValley.Pathfinding;
using StardewValley.Tools;

namespace SdvBotBridge
{
    /// <summary>Things done with what is in hand where the farmer stands: a tile's own touch action, the forge, a
    /// meal.</summary>
    internal static class Hands
    {
        private static Farmer P => Game1.player;

        /// <summary>Eat what is in this slot: taken in hand first, eaten when asked again with it held.</summary>
        internal static JObject Eat(int slot)
        {
            if (Actions.Busy() is JObject busy)
                return busy;
            bool inHand = P.CurrentToolIndex == slot;
            if (!Actions.Select(slot) || P.ActiveObject == null || P.ActiveObject.Edibility <= 0)
                return Util.Error("nothing edible in that slot");
            // taken in hand and eaten in the same instant, the carrying pose takes over the meal, which then never
            // ends: it is held first and eaten when asked again
            if (!inHand)
                return Util.Ok("held to be eaten");
            // a farmer still walking, even on the spot, plays the walk over the meal, which then never ends
            P.controller = null;
            P.Halt();
            // the meal is what is held, not whatever an earlier one left behind: the game's eatHeldObject eats the
            // farmer's "most recently grabbed" item (its "Eat?" question sets it to the thing in hand), swapping it into
            // the hand for the meal. Left as it was, the last thing picked up was eaten instead: a stone or an ore
            // (no meal ever began, and the farmer stood "eating" in the cavern among its monsters, the pizza untouched),
            // or a slime off a monster (minus three hundred: the farmer fell)
            P.itemToEat = null;
            P.mostRecentlyGrabbedItem = P.ActiveObject;
            P.eatHeldObject();
            return Util.Ok();
        }

        /// <summary>Updates a meal may take before it is taken for cut off (a stardrop's far more: it is held up while
        /// its music plays).</summary>
        private const int MealTicks = 300, StardropTicks = 1200;
        /// <summary>The update the meal under way began at (-1: none).</summary>
        private static int mealSince = -1;

        /// <summary>A meal whose animation was cut off (in the caves, with monsters about) never ends: the game finishes a
        /// meal only at the end of its animation (Farmer.doneEating, from FarmerSprite.animateOnce), and that is also
        /// where the food's energy, health and buffs are given. The farmer stood "eating" until the bot freed it, which
        /// threw the meal away (eaten from the pack, nothing gained) and had another eaten: finished here the moment
        /// its animation is gone, or once it has run far too long.</summary>
        internal static void WatchMeal()
        {
            // (nor while the farmer is falling, hurt past bearing: the game's own sequence takes the farmer away)
            if (!Context.IsWorldReady || !P.isEating || Game1.killScreen)
            {
                mealSince = -1;
                return;
            }
            if (mealSince < 0)
                mealSince = Game1.ticks;
            int age = Game1.ticks - mealSince;
            bool stardrop = P.itemToEat?.QualifiedItemId == "(O)434";
            bool animating = P.FarmerSprite.PauseForSingleAnimation;
            // (the animation itself begins from a net event fired by the meal: a few updates are given it to start)
            if (age <= 10 || (animating && age < (stardrop ? StardropTicks : MealTicks)))
                return;
            ModEntry.Log.Log($"a meal of {P.itemToEat?.Name ?? "?"} cut off after {age} updates at {P.currentLocation?.Name} {P.TilePoint} "
                + $"(animating: {animating}, frame {P.FarmerSprite.CurrentFrame}, can move: {P.CanMove}, walking: {P.controller != null}, using a tool: {P.UsingTool}): finished", LogLevel.Info);
            FinishMeal();
        }

        /// <summary>A meal finished as the game finishes one: its energy, health and buffs given, the farmer free. Only
        /// a real meal: one of something inedible (the slime a meal once took for its food) is just stopped, its
        /// minus three hundred never given.</summary>
        internal static void FinishMeal()
        {
            mealSince = -1;
            try
            {
                if (P.itemToEat is StardewValley.Object food && food.Edibility > 0)
                {
                    P.doneEating();
                    return;
                }
                P.completelyStopAnimatingOrDoingAction();
            }
            catch (Exception ex)
            {
                ModEntry.Log.Log($"finishing the meal failed: {ex.Message}", LogLevel.Warn);
            }
            P.isEating = false;
            P.forceCanMove();
        }

        /// <summary>What the tile stood on does when it is stepped onto (its "TouchAction"), with the thing in this
        /// slot in hand: the game's own action, asked for again where the step onto the tile brought nothing (the
        /// tile between the desert's three pillars takes a prismatic shard held up, and a walk onto it with the
        /// shard "in hand" was answered by nothing, four times).</summary>
        public static JObject Touch(int slot)
        {
            if (Actions.Busy() is JObject busy)
                return busy;
            var loc = Game1.currentLocation;
            var at = P.TilePoint;
            string what = loc.doesTileHaveProperty(at.X, at.Y, "TouchAction", "Back");
            if (string.IsNullOrEmpty(what))
                return Util.Error($"({at.X}, {at.Y}) has nothing that answers a step onto it");
            if (slot >= 0 && slot < P.Items.Count && P.Items[slot] != null)
                P.CurrentToolIndex = slot;
            P.netItemStowed.Value = false;
            string held = P.ActiveObject?.QualifiedItemId ?? "nothing";
            loc.performTouchAction(what, P.getStandingPosition());
            return new JObject { ["status"] = "ok", ["touched"] = what, ["held"] = held };
        }

        /// <summary>A rune on the ground under the farmer ("TouchAction MagicWarp ..." or "Warp ..."), taken as a step
        /// onto it would take it: one set down on it by a warp is never carried by it (the witch's swamp lands whoever
        /// comes by the cave's rune on the rune home, and "warp" there was "no warp here" until two in the morning).
        /// Null when there is no such rune.</summary>
        public static JObject Rune()
        {
            var loc = Game1.currentLocation;
            var at = P.TilePoint;
            string what = loc?.doesTileHaveProperty(at.X, at.Y, "TouchAction", "Back");
            if (string.IsNullOrEmpty(what) || !(what.StartsWith("MagicWarp ") || what.StartsWith("Warp ")))
                return null;
            loc.lastTouchActionLocation = Vector2.Zero;
            loc.performTouchAction(what, P.getStandingPosition());
            return Util.Ok($"by the rune: {what}");
        }

        /// <summary>The forge's work on the thing in one backpack slot with one of the thing in another (a galaxy soul
        /// into the galaxy sword), for the cinder shards the forge asks: the forge screen's own check, price and
        /// result. At the volcano's forge, or with a mini-forge carried (set down, it is the same forge).</summary>
        public static JObject Forge(int slot, int with)
        {
            if (Actions.Busy() is JObject busy)
                return busy;
            bool at = Game1.currentLocation?.Name == "Caldera" || P.Items.Any(i => i != null && i.QualifiedItemId == "(BC)MiniForge");
            if (!at)
                return Util.Error("no forge here, and no mini-forge carried");
            if (slot < 0 || with < 0 || slot >= P.Items.Count || with >= P.Items.Count || P.Items[slot] == null || P.Items[with] == null)
                return Util.Error("nothing in one of those slots");
            var left = P.Items[slot];
            var right = P.Items[with];
            var forge = new ForgeMenu();
            if (!forge.IsValidCraft(left, right))
                return Util.Error($"the forge takes no {right.Name} with a {left.Name}");
            int cost = forge.GetForgeCost(left, right);
            if (P.Items.CountId("(O)848") < cost)
                return Util.Error($"{cost} cinder shards asked, {P.Items.CountId("(O)848")} carried");
            var made = forge.CraftItem(left, right.getOne(), true);
            if (made == null)
                return Util.Error("the forge made nothing of them");
            P.Items.ReduceId("(O)848", cost);
            if (--right.Stack <= 0)
                P.Items[with] = null;
            P.Items[slot] = made;
            Game1.playSound("coin");
            return new JObject { ["status"] = "ok", ["made"] = made.Name, ["id"] = made.QualifiedItemId, ["cost"] = cost };
        }

        /// <summary>The island field office's case, open: every fossil carried that a free place in it takes is
        /// set there, each as the game's own menu does it (the thing in hand, a click on its place).</summary>
        public static JObject OfficeDonate()
        {
            if (!(Game1.activeClickableMenu is FieldOfficeMenu menu))
                return Util.Error("the field office's case is not open");
            int given = 0;
            for (int slot = 0; slot < P.Items.Count; slot++)
            {
                for (int guard = 0; guard < 4 && P.Items[slot] != null; guard++)
                {
                    Item item = P.Items[slot];
                    // (a place in the case names the thing it takes by its number)
                    if (FieldOfficeMenu.getPieceIndexForDonationItem(item.QualifiedItemId) < 0 || !int.TryParse(item.ItemId, out int piece))
                        break;
                    int spot = -1;
                    for (int i = 0; i < menu.pieceHolders.Count; i++)
                        if (menu.pieceHolders[i].item == null && FieldOfficeMenu.getDonationPieceIndexNeededForSpot(i) == piece)
                        {
                            spot = i;
                            break;
                        }
                    if (spot < 0)
                        break;
                    Item one = item.getOne();
                    item.Stack--;
                    if (item.Stack <= 0)
                        P.Items[slot] = null;
                    menu.heldItem = one;
                    Point at = menu.pieceHolders[spot].bounds.Center;
                    menu.receiveLeftClick(at.X, at.Y, false);
                    if (menu.heldItem != null)
                    {
                        Item back = menu.heldItem;
                        menu.heldItem = null;
                        P.addItemToInventory(back);
                        break;
                    }
                    given++;
                }
            }
            var r = Util.Ok();
            r["given"] = given;
            return r;
        }

        /// <summary>One project on Joja's community development form (open at Morris's counter: 0 bus, 1 minecarts,
        /// 2 bridge, 3 greenhouse, 4 panning), by the form's own click: it takes the gold and the work is done by the
        /// next morning. The form shuts itself a second after a purchase.</summary>
        public static JObject JojaBuy(int button)
        {
            if (!(Game1.activeClickableMenu is JojaCDMenu form))
                return Util.Error("Joja's development form is not open");
            var box = form.checkboxes.FirstOrDefault(c => c.name == button.ToString());
            if (box == null)
                return Util.Error(form.checkboxes.Any(c => c.name == "complete") ? $"project {button} is done or not on the form" : $"no project {button} on the form");
            int price = form.getPriceFromButtonNumber(button);
            if (P.Money < price)
                return Util.Error($"{price} gold asked, {P.Money} carried");
            int before = P.Money;
            form.receiveLeftClick(box.bounds.Center.X, box.bounds.Center.Y, true);
            return P.Money < before ? Util.Ok($"bought project {button} for {before - P.Money} gold") : Util.Error("the form took no click");
        }

        /// <summary>Put on what lies in a pack slot: boots, a hat, a shirt, trousers, a ring (on the hand asked for
        /// with "on": left or right; else the free one), a trinket (once combat mastery gives its slot). What was worn
        /// before goes into that slot.</summary>
        public static JObject Equip(JObject body)
        {
            int slot = Util.Int(body, "slot", -1);
            string on = Util.Str(body, "on");
            if (Actions.Busy() is JObject busy)
                return busy;
            if (slot < 0 || slot >= P.Items.Count || P.Items[slot] == null)
                return Util.Error("nothing in that slot");
            switch (P.Items[slot])
            {
                case Boots boots:
                    P.Items[slot] = P.Equip(boots, P.boots);
                    return Util.Ok($"wearing {boots.Name}");
                case Hat hat:
                    P.Items[slot] = P.Equip(hat, P.hat);
                    return Util.Ok($"wearing {hat.Name}");
                case Clothing shirt when shirt.clothesType.Value == Clothing.ClothesType.SHIRT:
                    P.Items[slot] = P.Equip(shirt, P.shirtItem);
                    return Util.Ok($"wearing {shirt.Name}");
                case Clothing pants when pants.clothesType.Value == Clothing.ClothesType.PANTS:
                    P.Items[slot] = P.Equip(pants, P.pantsItem);
                    return Util.Ok($"wearing {pants.Name}");
                case Ring ring:
                {
                    bool right = on == "right" || on != "left" && P.leftRing.Value != null && P.rightRing.Value == null;
                    P.Items[slot] = P.Equip(ring, right ? P.rightRing : P.leftRing);
                    return Util.Ok($"wearing {ring.Name} on the {(right ? "right" : "left")} hand");
                }
                case StardewValley.Objects.Trinkets.Trinket trinket:
                {
                    if (P.stats.Get("trinketSlots") == 0)
                        return Util.Error("no slot for a trinket (combat mastery gives it)");
                    Item old = P.trinketItems.Count > 0 ? P.trinketItems[0] : null;
                    if (P.trinketItems.Count > 0)
                        P.trinketItems[0] = trinket;
                    else
                        P.trinketItems.Add(trinket);
                    P.Items[slot] = old;
                    return Util.Ok($"carrying {trinket.Name}");
                }
                default:
                    return Util.Error($"{P.Items[slot].Name} is nothing to wear");
            }
        }
    }
}

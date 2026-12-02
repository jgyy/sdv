// The menu on screen, described for the bot, and the actions on menus: answering questions, clicking through
// dialogue, closing letters (taking what they hold), level-ups, chests, the end-of-day summary, shops.

using System;
using System.Linq;
using Microsoft.Xna.Framework;
using Newtonsoft.Json.Linq;
using StardewModdingAPI;
using StardewValley;
using StardewValley.Menus;

namespace SdvBotBridge
{
    internal static class Menus
    {
        public static JToken Describe(IClickableMenu menu)
        {
            if (menu == null)
                return JValue.CreateNull();
            var o = new JObject { ["type"] = menu.GetType().Name };
            switch (menu)
            {
                case DialogueBox db:
                    o["text"] = db.getCurrentString() ?? "";
                    // still opening or closing: clicks and answers are ignored until it has
                    o["opening"] = db.transitioning;
                    if (db.isQuestion && db.responses != null)
                        o["responses"] = new JArray(db.responses.Select(r => new JObject { ["key"] = r.responseKey, ["text"] = r.responseText }));
                    o["question"] = Game1.currentLocation?.lastQuestionKey ?? "";
                    break;
                case LetterViewerMenu lv:
                    o["text"] = lv.mailTitle ?? "";
                    o["items"] = lv.itemsToGrab?.Count(c => c.item != null) ?? 0;
                    o["recipe"] = lv.learnedRecipe ?? "";
                    break;
                case LevelUpMenu lu:
                    o["professions"] = lu.isProfessionChooser ? new JArray(Professions(lu)) : new JArray();
                    break;
                case NamingMenu:
                {
                    var (what, male) = Names.Naming();
                    o["naming"] = what;
                    if (male != null)
                        o["male"] = male.Value;
                    break;
                }
                case ShopMenu sm:
                    o["shop"] = sm.ShopId ?? "";
                    o["stock"] = Stock(sm);
                    break;
                case ItemGrabMenu ig:
                    var inv = ig.ItemsToGrabMenu?.actualInventory;
                    o["items"] = inv == null ? new JArray() : new JArray(inv.Select((it, i) => (JToken)Util.ItemJson(it, i) ?? JValue.CreateNull()));
                    o["shipping"] = ig.shippingBin;
                    break;
                case GeodeMenu gm:
                    // a geode being broken, and those still held on the cursor
                    o["busy"] = gm.geodeAnimationTimer > 0;
                    o["held"] = gm.heldItem?.Stack ?? 0;
                    break;
                case JunimoNoteMenu jm:
                    o["area"] = jm.whichArea;
                    o["page"] = jm.specificBundlePage;
                    break;
                case PrizeTicketMenu pt:
                    // the mayor's prize machine: a prize being handed out or the track still moving, and tickets left
                    o["busy"] = pt.gettingReward || pt.movingRewardTrack || pt.pressedButtonTimer > 0;
                    o["tickets"] = Game1.player.Items.CountId("PrizeTicket");
                    break;
            }
            return o;
        }

        /// <summary>The two professions a level-up offers (the game keeps them private).</summary>
        private static System.Collections.Generic.List<int> Professions(LevelUpMenu lu)
        {
            return ModEntry.Instance.Helper.Reflection.GetField<System.Collections.Generic.List<int>>(lu, "professionsToChoose").GetValue() ?? new System.Collections.Generic.List<int>();
        }

        private static bool KnowsRecipe(string name)
        {
            var p = Game1.player;
            string bare = name.EndsWith(" Recipe") ? name.Substring(0, name.Length - 7) : name;
            return p.cookingRecipes.ContainsKey(name) || p.craftingRecipes.ContainsKey(name) || p.cookingRecipes.ContainsKey(bare) || p.craftingRecipes.ContainsKey(bare);
        }

        private static JArray Stock(ShopMenu sm)
        {
            var a = new JArray();
            foreach (var s in sm.forSale)
            {
                if (!sm.itemPriceAndStock.TryGetValue(s, out var info))
                    continue;
                a.Add(new JObject
                {
                    ["id"] = s.QualifiedItemId,
                    ["name"] = s.Name,
                    ["display"] = s.DisplayName,
                    ["price"] = info.Price,
                    ["stock"] = info.Stock,
                    ["trade"] = info.TradeItem,
                    ["trade_count"] = info.TradeItemCount ?? 0,
                    ["recipe"] = s.IsRecipe,
                    ["known"] = s.IsRecipe && KnowsRecipe(s.Name),
                });
            }
            return a;
        }

        private static void Click(IClickableMenu menu, ClickableComponent c)
        {
            if (c != null)
                menu.receiveLeftClick(c.bounds.Center.X, c.bounds.Center.Y, true);
        }

        public static JObject Answer(string key)
        {
            if (!(Game1.activeClickableMenu is DialogueBox db) || !db.isQuestion || db.responses == null)
                return Util.Error("no question on screen");
            int i = Array.FindIndex(db.responses, r => r.responseKey == key);
            if (i < 0)
                return Util.Error($"no answer {key}");
            if (db.transitioning)
                return Util.Error("the question is still opening");
            db.safetyTimer = 0;
            db.selectedResponse = i;
            // the first click may only finish writing out the text
            for (int n = 0; n < 2 && Game1.activeClickableMenu == db && !db.transitioning; n++)
            {
                db.selectedResponse = i;
                db.receiveLeftClick(0, 0, true);
            }
            return Util.Ok($"answered {key}");
        }

        public static JObject Click()
        {
            var menu = Game1.activeClickableMenu;
            if (menu is DialogueBox db)
            {
                if (db.transitioning)
                    return Util.Ok("opening");
                db.safetyTimer = 0;
                db.receiveLeftClick(0, 0, true);
                return Util.Ok();
            }
            if (menu == null && Game1.eventUp && Game1.CurrentEvent != null)
            {
                var t = Game1.player.TilePoint;
                Game1.CurrentEvent.receiveActionPress(t.X, t.Y);
                return Util.Ok();
            }
            // (the prize machine's lever: one ticket, one prize)
            if (menu is PrizeTicketMenu pt)
            {
                if (pt.gettingReward || pt.movingRewardTrack || pt.pressedButtonTimer > 0)
                    return Util.Ok("busy");
                pt.receiveLeftClick(pt.mainButton.bounds.Center.X, pt.mainButton.bounds.Center.Y, true);
                return Util.Ok();
            }
            if (menu != null)
            {
                menu.receiveLeftClick(menu.xPositionOnScreen + menu.width / 2, menu.yPositionOnScreen + menu.height / 2, true);
                return Util.Ok();
            }
            return Util.Error("nothing to click");
        }

        public static JObject Close()
        {
            var menu = Game1.activeClickableMenu;
            if (menu == null)
                return Util.Error("no menu");
            var p = Game1.player;
            if (menu is LetterViewerMenu lv && lv.itemsToGrab != null)
            {
                foreach (var c in lv.itemsToGrab)
                {
                    if (c.item == null)
                        continue;
                    if (!p.addItemToInventoryBool(c.item))
                        Game1.createItemDebris(c.item, p.getStandingPosition(), p.FacingDirection);
                    c.item = null;
                }
            }
            if (menu is DialogueBox db)
            {
                // a walk that pushed through a private room's door is turned back at every step onto it: closing the
                // notice ends the walk too, or the next step brings the notice straight back
                // (and a walk onto a festival's ground while it is being set up, the same: "Come back later." at
                // every step. Any notice without a question ends the walk that ran into it; the bot sets out again
                // if it still means to)
                if (!db.isQuestion && p.controller != null)
                {
                    p.controller = null;
                    p.Halt();
                }
                db.closeDialogue();
                return Util.Ok();
            }
            menu.exitThisMenu();
            if (Game1.activeClickableMenu == menu)
                Game1.exitActiveMenu();
            return Util.Ok();
        }

        /// <summary>The OK of a summary: the end-of-day shipping screen, a level-up without a choice.</summary>
        public static JObject Ok()
        {
            switch (Game1.activeClickableMenu)
            {
                // a newborn (child or animal), the pet or the horse wants a name (the menu cannot be closed without
                // one): a real first name at random, a boy's or a girl's for a baby, never one already in use
                case NamingMenu nm:
                {
                    var (what, male) = Names.Naming();
                    string name = Names.Pick(male);
                    ModEntry.Instance.Helper.Reflection.GetField<TextBox>(nm, "textBox").GetValue().Text = name;
                    Click(nm, nm.doneNamingButton);
                    return Util.Ok($"named the {what} {name}");
                }
                case ShippingMenu sm:
                    Click(sm, sm.okButton);
                    return Util.Ok();
                case LevelUpMenu lu:
                    if (lu.isProfessionChooser)
                        return Util.Error("choose a profession first");
                    lu.okButtonClicked();
                    return Util.Ok();
                case null:
                    return Util.Error("no menu");
                default:
                    return Close();
            }
        }

        public static JObject LevelUp(int profession)
        {
            if (!(Game1.activeClickableMenu is LevelUpMenu lu) || !lu.isProfessionChooser)
                return Util.Error("no profession to choose");
            if (!Professions(lu).Contains(profession))
                return Util.Error($"profession {profession} is not offered");
            // the screen reads the mouse itself rather than taking clicks: apply the choice the way it would
            var reflection = ModEntry.Instance.Helper.Reflection;
            int skill = reflection.GetField<int>(lu, "currentSkill").GetValue();
            int level = reflection.GetField<int>(lu, "currentLevel").GetValue();
            Game1.player.professions.Add(profession);
            lu.getImmediateProfessionPerk(profession);
            lu.isActive = false;
            lu.informationUp = false;
            lu.isProfessionChooser = false;
            // the level has been dealt with: off the list the night works through
            var levels = Game1.player.newLevels;
            for (int i = levels.Count - 1; i >= 0; i--)
                if (levels[i].X == skill && levels[i].Y == level)
                    levels.RemoveAt(i);
            return Util.Ok();
        }

        /// <summary>Break one geode at Clint's: the geode from the slot onto the anvil, by the menu's own clicks.</summary>
        public static JObject CrackGeode(int slot)
        {
            if (!(Game1.activeClickableMenu is GeodeMenu gm))
                return Util.Error("Clint's geode screen is not open");
            if (gm.geodeAnimationTimer > 0)
                return Util.Error("a geode is being broken");
            if (gm.heldItem == null)
            {
                var items = Game1.player.Items;
                if (slot < 0 || slot >= items.Count || slot >= gm.inventory.inventory.Count || !Utility.IsGeode(items[slot]))
                    return Util.Error("no geode in that slot");
                var at = gm.inventory.inventory[slot].bounds.Center;
                gm.receiveLeftClick(at.X, at.Y, true);
            }
            var anvil = gm.geodeSpot.bounds.Center;
            gm.receiveLeftClick(anvil.X, anvil.Y, true);
            if (gm.geodeAnimationTimer > 0)
                return Util.Ok();
            // (why not: he wants 25 gold, and a free slot beside the geodes' own for what comes out)
            string why = Game1.player.Money < 25 ? "no gold for it" : Game1.player.freeSpotsInInventory() <= 1 ? "no room in the backpack" : "unknown";
            return Util.Error($"Clint would not break it ({why})");
        }

        public static JObject GrabAll()
        {
            if (!(Game1.activeClickableMenu is ItemGrabMenu ig) || ig.ItemsToGrabMenu == null)
                return Util.Error("no chest open");
            var p = Game1.player;
            var inv = ig.ItemsToGrabMenu.actualInventory;
            int taken = 0;
            for (int i = 0; i < inv.Count; i++)
            {
                var it = inv[i];
                if (it == null || !p.couldInventoryAcceptThisItem(it))
                    continue;
                inv[i] = null;
                p.addItemToInventoryBool(it);
                ig.behaviorOnItemGrab?.Invoke(it, p);
                taken++;
            }
            return new JObject { ["status"] = "ok", ["taken"] = taken };
        }

        public static JObject Buy(JObject body)
        {
            if (!(Game1.activeClickableMenu is ShopMenu sm))
                return Util.Error("no shop open");
            string id = Util.Str(body, "id");
            string name = Util.Str(body, "name");
            int count = Math.Max(1, Util.Int(body, "count", 1));
            // (a shop may sell a thing and its recipe under one id: Spirit's Eve has the Jack-O-Lantern for 750g and
            // its recipe for 2,000g, and asked for by id alone the lantern was sold for the recipe. "recipe" says which)
            bool recipe = Util.Bool(body, "recipe");
            var item = sm.forSale.FirstOrDefault(s => !string.IsNullOrEmpty(id) && s.QualifiedItemId == id && s.IsRecipe == recipe)
                       ?? sm.forSale.FirstOrDefault(s => !string.IsNullOrEmpty(id) && s.QualifiedItemId == id)
                       ?? sm.forSale.FirstOrDefault(s => !string.IsNullOrEmpty(name) && (string.Equals(s.Name, name, StringComparison.OrdinalIgnoreCase) || string.Equals(s.DisplayName, name, StringComparison.OrdinalIgnoreCase)));
            if (item == null)
                return Util.Error($"the shop has no {id}{name}");
            var p = Game1.player;
            int before = p.Money;
            // (a counter may be paid in star tokens or club coins: the Fair's scarecrow was bought and answered "could not buy")
            int tokens = p.festivalScore, coins = p.clubCoins;
            // (or in kind: the island's trader takes bone and shards, the Walnut Room gems. What was bought then shows
            // in the pack, or in a recipe newly known, with the purse as it was)
            bool knew = item.IsRecipe && KnowsRecipe(item.Name);
            var purchase = ModEntry.Instance.Helper.Reflection.GetMethod(sm, "tryToPurchaseItem");
            int bought = 0;
            while (bought < count && sm.itemPriceAndStock.TryGetValue(item, out var stock))
            {
                int stack = Math.Min(count - bought, Math.Max(1, item.maximumStackSize()));
                // (never more than the shop has: the game's purchase does not check the stock itself, its menu does.
                // Asked for 999 of each thing in the Lost and Found, which held one of each, it handed over 999 of
                // each, and the night's shipping paid two million gold for them)
                if (stock.Stock != int.MaxValue)
                    stack = Math.Min(stack, stock.Stock);
                if (stack <= 0)
                    break;
                int money = p.Money;
                purchase.Invoke<bool>(item, sm.heldItem, stack, 0, 0);
                // a thing that acts when it is bought (a stardrop is eaten at the counter) shuts the shop itself: what
                // the shut menu still holds is not the buyer's to take (taken, the Fair's stardrop was both eaten and
                // carried home)
                if (Game1.activeClickableMenu != sm)
                {
                    sm.heldItem = null;
                    return new JObject { ["status"] = "ok", ["bought"] = bought + stack, ["money"] = p.Money, ["used"] = true };
                }
                // (a thing paid for in kind leaves the purse as it was: what came into the hand says it was bought.
                // Three artifact troves bartered for geodes were handed over and answered "could not buy")
                bool got = false;
                if (sm.heldItem is Item held)
                {
                    if (p.addItemToInventoryBool(held))
                    {
                        sm.heldItem = null;
                        got = true;
                    }
                    else
                        break;
                }
                if (p.Money == money && !got && !(item is Item i && i.IsRecipe))
                    break;
                bought += stack;
                if (item.IsRecipe || item is StardewValley.Tool)
                    break;
            }
            bool learned = item.IsRecipe && !knew && KnowsRecipe(item.Name);
            bool bartered = learned || (bought > 0 && !item.IsRecipe);
            if (p.Money == before && p.festivalScore == tokens && p.clubCoins == coins && !bartered)
            {
                // (which of the three: a cart's sea urchin was refused to a full pack, and the answer did not say so)
                sm.itemPriceAndStock.TryGetValue(item, out var info);
                string why = info != null && info.Stock == 0 ? "none left in stock"
                    : info != null && p.Money < info.Price ? $"{info.Price} gold asked, {p.Money} carried"
                    : item is Item it && !it.IsRecipe && !p.couldInventoryAcceptThisItem(it) ? "no room in the backpack"
                    : "money, stock or space";
                return Util.Error($"could not buy ({why})");
            }
            return new JObject { ["status"] = "ok", ["bought"] = bought, ["money"] = p.Money };
        }
    }
}

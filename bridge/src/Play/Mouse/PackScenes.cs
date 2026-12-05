// Scenes with a menu of their own: the backpack, the crafting page, a chest, the shipping bin, the elevator, the
// journal, the Help Wanted board. The menu is the game's; the pointer clicks and drags on its slots while the action
// does the moving, a part at a time where the action allows it, so the menu is seen to change.

using System.Collections.Generic;
using System.Linq;
using Microsoft.Xna.Framework;
using Newtonsoft.Json.Linq;
using StardewValley;
using StardewValley.Buildings;
using StardewValley.Inventories;
using StardewValley.Locations;
using StardewValley.Menus;
using StardewValley.Objects;
using StardewValley.Tools;

namespace SdvBotBridge
{
    internal static partial class Scenes
    {
        /// <summary>A menu is looked at a moment after it opens, and after the last change to it.</summary>
        private const double Look = 220;

        private static List<int> Slots(JObject body) => (body["slots"] as JArray ?? new JArray()).Select(t => (int)t).ToList();

        private static bool Holds(IList<Item> items, int slot) => slot >= 0 && slot < items.Count && items[slot] != null;

        private static IEnumerable<Beat> Equip(JObject body)
        {
            int slot = Util.Int(body, "slot", -1);
            if (!Holds(P.Items, slot))
                return null;
            string on = Util.Str(body, "on");
            string place = P.Items[slot] switch
            {
                StardewValley.Objects.Boots => "Boots",
                Hat => "Hat",
                Clothing c => c.clothesType.Value == Clothing.ClothesType.SHIRT ? "Shirt" : "Pants",
                // (the hand Hands.Equip picks)
                Ring => on == "right" || on != "left" && P.leftRing.Value != null && P.rightRing.Value == null ? "Right Ring" : "Left Ring",
                StardewValley.Objects.Trinkets.Trinket => "Trinket",
                _ => null,
            };
            return place == null ? null : PutOn(body, slot, place);
        }

        private static IEnumerable<Beat> PutOn(JObject body, int slot, string place)
        {
            var pack = OpenPack();
            yield return Beat.Wait(Look);
            var from = Slot(pack?.inventory, slot);
            var to = pack?.equipmentIcons.FirstOrDefault(c => c.name == place);
            if (from != null && to != null)
                foreach (var b in Drag(from.bounds, Ui(to), P.Items[slot]))
                    yield return b;
            Show.Result = Show.Run(body);
            yield return Beat.Wait(Look);
        }

        private static IEnumerable<Beat> Trash(JObject body)
        {
            var slots = Slots(body).Where(s => Holds(P.Items, s) && !(P.Items[s] is Tool) && P.Items[s].canBeTrashed()).ToList();
            return slots.Count == 0 ? null : ThrowAway(body, slots);
        }

        private static IEnumerable<Beat> ThrowAway(JObject body, List<int> slots)
        {
            var pack = OpenPack();
            yield return Beat.Wait(Look);
            int trashed = 0;
            foreach (int slot in slots)
            {
                var from = Slot(pack?.inventory, slot);
                if (from != null && pack.trashCan != null && Holds(P.Items, slot))
                    foreach (var b in Drag(from.bounds, Ui(pack.trashCan), P.Items[slot]))
                        yield return b;
                trashed += Count(Show.Run(Part(body, ("slots", new JArray(slot)))), "trashed");
            }
            Show.Result = trashed > 0 ? new JObject { ["status"] = "ok", ["trashed"] = trashed } : Util.Error("nothing could be thrown away");
            yield return Beat.Wait(Look);
        }

        private static IEnumerable<Beat> Attach(JObject body)
        {
            int rod = Util.Int(body, "rod", -1), slot = Util.Int(body, "slot", -1);
            return Holds(P.Items, rod) && Holds(P.Items, slot) && P.Items[rod] is FishingRod ? OntoRod(body, rod, slot) : null;
        }

        private static IEnumerable<Beat> OntoRod(JObject body, int rod, int slot)
        {
            var pack = OpenPack();
            yield return Beat.Wait(Look);
            var from = Slot(pack?.inventory, slot);
            var to = Slot(pack?.inventory, rod);
            if (from != null && to != null)
                foreach (var b in Drag(from.bounds, Ui(to), P.Items[slot]))
                    yield return b;
            Show.Result = Show.Run(body);
            yield return Beat.Wait(Look);
        }

        private static IEnumerable<Beat> Craft(JObject body)
        {
            string name = Util.Str(body, "name");
            bool cooking = Util.Bool(body, "cooking");
            bool known = cooking ? P.cookingRecipes.ContainsKey(name) : P.craftingRecipes.ContainsKey(name);
            if (!known || cooking && !(Game1.currentLocation is FarmHouse && P.HouseUpgradeLevel >= 1))
                return null;
            return Make(body, name, cooking);
        }

        private static IEnumerable<Beat> Make(JObject body, string name, bool cooking)
        {
            CraftingPage page;
            if (cooking)
            {
                // the kitchen's own page, with what the fridge holds
                int w = 800 + IClickableMenu.borderWidth * 2, h = 600 + IClickableMenu.borderWidth * 2;
                var corner = Utility.getTopLeftPositionForCenteringOnScreen(w, h);
                var fridge = (Game1.currentLocation as FarmHouse)?.fridge.Value;
                var stores = fridge == null ? new List<IInventory>() : new List<IInventory> { fridge.Items };
                page = new CraftingPage((int)corner.X, (int)corner.Y, w, h, true, true, stores);
                Show.Open(page);
            }
            else
            {
                var menu = new GameMenu(GameMenu.craftingTab, -1, true);
                Show.Open(menu);
                page = menu.GetCurrentPage() as CraftingPage;
            }
            yield return Beat.Wait(Look);
            int wanted = page?.pagesOfCraftingRecipes.FindIndex(p => p.Values.Any(r => r.name == name)) ?? -1;
            // turned page by page to the recipe's
            while (Show.Mine && page != null && wanted > page.currentCraftingPage)
            {
                int was = page.currentCraftingPage;
                if (page.downButton != null)
                    foreach (var b in Click(Ui(page.downButton)))
                        yield return b;
                page.receiveScrollWheelAction(-1);
                if (page.currentCraftingPage == was)
                    break;
                yield return Beat.Wait(80);
            }
            if (wanted >= 0 && page.currentCraftingPage == wanted)
            {
                var button = page.pagesOfCraftingRecipes[wanted].First(kv => kv.Value.name == name).Key;
                int clicks = System.Math.Clamp(Util.Int(body, "count", 1), 1, 5);
                for (int i = 0; i < clicks; i++)
                    foreach (var b in Click(Ui(button)))
                        yield return b;
            }
            Show.Result = Show.Run(body);
            yield return Beat.Wait(Look);
        }

        // ---------------------------------------------------------------- chests and the bin

        private static Chest ChestAt(JObject body)
        {
            var at = new Point(Util.Int(body, "x"), Util.Int(body, "y"));
            return Game1.currentLocation.objects.TryGetValue(new Vector2(at.X, at.Y), out var o) && o is Chest chest && Util.Distance(P.TilePoint, at) <= 1 ? chest : null;
        }

        /// <summary>The chest clicked open, with the game's own screen for it.</summary>
        private static IEnumerable<Beat> OpenChest(JObject body, Chest chest)
        {
            foreach (var b in Click(Tile(Util.Int(body, "x"), Util.Int(body, "y")), true))
                yield return b;
            P.controller = null;
            P.Halt();
            Game1.playSound("openChest");
            chest.ShowMenu();
            Show.Adopt();
            yield return Beat.Wait(Look);
        }

        private static IEnumerable<Beat> Store(JObject body)
        {
            var chest = ChestAt(body);
            var slots = Slots(body).Where(s => Holds(P.Items, s)).ToList();
            return chest == null || slots.Count == 0 ? null : PutAway(body, chest, slots);
        }

        private static IEnumerable<Beat> PutAway(JObject body, Chest chest, List<int> slots)
        {
            foreach (var b in OpenChest(body, chest))
                yield return b;
            var menu = Game1.activeClickableMenu as ItemGrabMenu;
            int stored = 0;
            JObject answer = null;
            foreach (int slot in slots)
            {
                if (Show.Mine && Slot(menu?.inventory, slot) is ClickableComponent c)
                    foreach (var b in Click(Ui(c), false, 240))
                        yield return b;
                answer = Show.Run(Part(body, ("slots", new JArray(slot))));
                if (Refused(answer))
                    break;
                stored += Count(answer, "stored");
            }
            Show.Result = Refused(answer) && stored == 0 ? answer : new JObject { ["status"] = "ok", ["stored"] = stored };
            yield return Beat.Wait(Look);
        }

        private static IEnumerable<Beat> Withdraw(JObject body)
        {
            var chest = ChestAt(body);
            var wants = (body["items"] as JArray ?? new JArray()).ToList();
            return chest == null || wants.Count == 0 ? null : TakeOut(body, chest, wants);
        }

        private static IEnumerable<Beat> TakeOut(JObject body, Chest chest, List<JToken> wants)
        {
            foreach (var b in OpenChest(body, chest))
                yield return b;
            var menu = Game1.activeClickableMenu as ItemGrabMenu;
            bool best = Util.Bool(body, "best");
            int taken = 0;
            foreach (var want in wants)
            {
                string id = (string)want[0];
                // (the stack the action takes first)
                var items = chest.Items;
                int at = Enumerable.Range(0, items.Count).Where(n => items[n]?.QualifiedItemId == id)
                    .OrderBy(n => best ? -items[n].Quality : items[n].Quality).DefaultIfEmpty(-1).First();
                if (Show.Mine && Slot(menu?.ItemsToGrabMenu, at) is ClickableComponent c)
                    foreach (var b in Click(Ui(c), false, 260))
                        yield return b;
                taken += Count(Show.Run(Part(body, ("items", new JArray { want.DeepClone() }))), "taken");
            }
            Show.Result = taken > 0 ? new JObject { ["status"] = "ok", ["taken"] = taken } : Util.Error("nothing taken (not there, or no room)");
            yield return Beat.Wait(Look);
        }

        private static IEnumerable<Beat> ChestTrash(JObject body)
        {
            var chest = ChestAt(body);
            return chest == null ? null : TrashFromChest(body, chest);
        }

        /// <summary>All dragged to the can first and thrown away at once: the chest closes its gaps after each, and a
        /// slot's number would then mean the thing after it.</summary>
        private static IEnumerable<Beat> TrashFromChest(JObject body, Chest chest)
        {
            foreach (var b in OpenChest(body, chest))
                yield return b;
            var menu = Game1.activeClickableMenu as ItemGrabMenu;
            foreach (int slot in Slots(body).Where(s => Holds(chest.Items, s)))
            {
                var from = Slot(menu?.ItemsToGrabMenu, slot);
                if (Show.Mine && from != null && menu.trashCan != null)
                    foreach (var b in Drag(from.bounds, Ui(menu.trashCan), chest.Items[slot]))
                        yield return b;
            }
            Show.Result = Show.Run(body);
            yield return Beat.Wait(Look);
        }

        private static IEnumerable<Beat> Ship(JObject body)
        {
            var bin = (Game1.currentLocation as Farm)?.buildings.OfType<ShippingBin>().FirstOrDefault();
            if (bin == null || Util.Distance(P.TilePoint, new Point(bin.tileX.Value, bin.tileY.Value)) > 2 && Util.Distance(P.TilePoint, new Point(bin.tileX.Value + 1, bin.tileY.Value)) > 2)
                return null;
            // (slot, count) pairs, as the action reads them
            var items = (body["items"] as JArray ?? new JArray()).Select(t => (slot: (int)t[0], count: (int)t[1])).ToList();
            items.AddRange(Slots(body).Select(s => (slot: s, count: int.MaxValue)));
            return items.Count == 0 ? null : IntoBin(body, bin, items);
        }

        private static IEnumerable<Beat> IntoBin(JObject body, ShippingBin bin, List<(int slot, int count)> items)
        {
            foreach (var b in Click(Tile(bin.tileX.Value, bin.tileY.Value), true))
                yield return b;
            // the bin's own screen, as a right click on it makes it (its click is the bin's own, private to it)
            var put = ModEntry.Instance.Helper.Reflection.GetMethod(bin, "shipItem");
            var menu = new ItemGrabMenu(null, true, false, Utility.highlightShippableObjects, (item, who) => put.Invoke(item, who), "", null, true, true,
                false, true, false, 0, null, -1, bin);
            menu.initializeUpperRightCloseButton();
            menu.setBackgroundTransparency(false);
            menu.setDestroyItemOnClick(true);
            menu.initializeShippingBin();
            Show.Open(menu);
            Game1.playSound("shwip");
            yield return Beat.Wait(Look);
            int shipped = 0, held = 0;
            foreach (var (slot, count) in items)
            {
                if (Show.Mine && Holds(P.Items, slot) && Slot(menu.inventory, slot) is ClickableComponent c)
                    foreach (var b in Click(Ui(c), false, 240))
                        yield return b;
                var part = Part(body, ("items", new JArray { new JArray(slot, count) }));
                part.Remove("slots");
                var answer = Show.Run(part);
                shipped += Count(answer, "shipped");
                held += Count(answer, "held");
            }
            Show.Result = shipped > 0 ? new JObject { ["status"] = "ok", ["shipped"] = shipped, ["held"] = held }
                : held > 0 ? Util.Error("nothing shipped: the purse is near its limit") : Util.Error("nothing shipped (too far from the bin?)");
            yield return Beat.Wait(Look);
        }

        // ---------------------------------------------------------------- other screens

        private static IEnumerable<Beat> Elevator(JObject body)
        {
            int level = Util.Int(body, "level");
            var loc = Game1.currentLocation;
            bool here = loc.Name == "Mine" || loc is MineShaft;
            return here && level >= 5 && level % 5 == 0 && level <= P.deepestMineLevel && level <= 120 ? Ride(body, level) : null;
        }

        private static IEnumerable<Beat> Ride(JObject body, int level)
        {
            var menu = new MineElevatorMenu();
            Show.Open(menu);
            yield return Beat.Wait(Look);
            if (menu.elevators.FirstOrDefault(c => c.name == level.ToString()) is ClickableComponent floor)
                foreach (var b in Click(Ui(floor)))
                    yield return b;
            Show.Close();
            Show.Result = Show.Run(body);
        }

        private static IEnumerable<Beat> Museum(JObject body)
        {
            if (!(Game1.currentLocation is LibraryMuseum museum))
                return null;
            var slots = Enumerable.Range(0, P.Items.Count).Where(i => P.Items[i] != null && museum.isItemSuitableForDonation(P.Items[i])).Take(8).ToList();
            return slots.Count == 0 ? null : Donate(body, slots);
        }

        private static IEnumerable<Beat> Donate(JObject body, List<int> slots)
        {
            var pack = OpenPack();
            yield return Beat.Wait(Look);
            foreach (int slot in slots)
                if (Slot(pack?.inventory, slot) is ClickableComponent c)
                    foreach (var b in Click(Ui(c)))
                        yield return b;
            Show.Result = Show.Run(body);
            yield return Beat.Wait(Look);
        }

        private static IEnumerable<Beat> Journal(JObject body)
        {
            var log = new QuestLog();
            Show.Open(log);
            yield return Beat.Wait(400);
            if (log.questLogButtons.Count > 0)
                foreach (var b in Click(Ui(log.questLogButtons[0])))
                    yield return b;
            Show.Result = Show.Run(body);
            yield return Beat.Wait(400);
        }

        private static IEnumerable<Beat> HelpWanted(JObject body) => Game1.questOfTheDay == null || P.acceptedDailyQuest.Value ? null : TakeNotice(body);

        private static IEnumerable<Beat> TakeNotice(JObject body)
        {
            var board = new Billboard(true);
            Show.Open(board);
            yield return Beat.Wait(500);
            if (board.acceptQuestButton != null)
                foreach (var b in Click(Ui(board.acceptQuestButton)))
                    yield return b;
            Show.Result = Show.Run(body);
            yield return Beat.Wait(300);
        }
    }
}

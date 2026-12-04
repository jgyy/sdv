// POST /act: carry out one action through the game's own code paths (the tool button, the action button, the shop's
// purchase, the bundle note's deposit). Every action checks what a player could do at that moment (in reach, not
// busy, a shop open) and refuses otherwise; the bot reads the refusal and decides again.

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
    internal static class Actions
    {
        public static JObject Run(JObject body)
        {
            string action = Util.Str(body, "action");
            bool ready = Context.IsWorldReady;
            switch (action)
            {
                case "configure": return Configure(body);
                case "load_save": return LoadSave(Util.Str(body, "name"));
                case "new_game": return NewGame(body);
            }
            if (!ready)
                return Util.Error("no save is loaded");
            switch (action)
            {
                case "walk": return Walk(body);
                case "walk_to": return WalkTo(Util.Int(body, "x"), Util.Int(body, "y"));
                case "step": return StepTo(Util.Int(body, "dir"));
                case "warp": return WarpHere();
                case "face": return Face(body);
                case "select": return Select(Util.Int(body, "slot", -1)) ? Util.Ok() : Util.Error("no such slot");
                case "use_tool": return UseTool(Util.Int(body, "slot", -1), Util.Int(body, "x"), Util.Int(body, "y"));
                case "interact": return Interact(body);
                case "place": return Place(Util.Int(body, "slot", -1), Util.Int(body, "x"), Util.Int(body, "y"));
                case "ship": return Ship(body);
                case "store": return Store(body);
                case "withdraw": return Withdraw(body);
                case "trash": return Trash(body);
                case "chest_trash": return ChestTrash(body);
                case "build": return Livestock.Build(body);
                case "move_building": return Livestock.Move();
                case "upgrade_building": return Livestock.Upgrade(body);
                case "buy_animal": return Livestock.Buy(body);
                case "animal_doors": return Livestock.OpenDoors();
                case "feed": return Livestock.Feed();
                case "pond_empty": return Livestock.EmptyPond(body);
                case "tend": return Works.Tend(body);
                case "set_down": return body["till"] != null ? Works.Till(body) : Works.SetDown(body);
                case "pet": return Livestock.Pet(body);
                case "mount": return Livestock.Mount();
                case "dismount": return Livestock.Dismount();
                case "tv": return WatchTv();
                case "attach": return Attach(Util.Int(body, "rod", -1), Util.Int(body, "slot", -1));
                case "eat": return Hands.Eat(Util.Int(body, "slot", -1));
                case "equip": return Hands.Equip(body);
                case "use": return UseItem(Util.Int(body, "slot", -1));
                case "touch": return Hands.Touch(Util.Int(body, "slot", -1));
                case "office_donate": return Hands.OfficeDonate();
                case "forge": return Hands.Forge(Util.Int(body, "slot", -1), Util.Int(body, "with", -1));
                case "joja_buy": return Hands.JojaBuy(Util.Int(body, "button", -1));
                case "arcade": return Arcade.Set(Util.Bool(body, "on", true), Util.Bool(body, "quit", false));
                case "arcade_start": return Arcade.Start(Util.Bool(body, "resume", false));
                case "craft": return CraftProtected(body);
                case "cast": return Fishing.Cast(Util.Int(body, "slot", -1), Util.Int(body, "dir", -1), (float)(body["power"]?.ToObject<double>() ?? 1.0));
                case "hook": return Fishing.Hook();
                case "fish_hold": return Fishing.SetHold(Util.Bool(body, "hold"));
                case "fish_ok": return Fishing.Dismiss();
                case "fish_stop": return Fishing.Stop();
                case "answer": return Menus.Answer(Util.Str(body, "key"));
                case "menu_click": return Menus.Click();
                case "menu_close": return Menus.Close();
                case "menu_ok": return Menus.Ok();
                case "level_up": return Menus.LevelUp(Util.Int(body, "profession", -1));
                case "grab_all": return Menus.GrabAll();
                case "buy": return Menus.Buy(body);
                case "skip_event": return SkipEvent();
                case "unstick": return Unstick();
                case "sleep": return Sleep();
                case "elevator": return Elevator(Util.Int(body, "level"));
                case "leave_mine": return LeaveMine();
                case "museum_donate": return MuseumDonate();
                case "museum_rewards": return MuseumRewards();
                case "mastery_claim": return MasteryClaim();
                case "crack_geode": return Menus.CrackGeode(Util.Int(body, "slot", -1));
                case "bundle_deposit": return BundleDeposit();
                case "quest_rewards": return Quests.ClaimRewards();
                case "accept_daily": return Quests.AcceptDaily();
                case "accept_order": return Quests.AcceptOrder(Util.Str(body, "key"));
                case "order_donate": return Quests.Donate();
                case "cc_restore": return Quests.RestoreAreas();
                case "festival_use": return Festival.Use(body);
                case "festival_grange": return Festival.Grange(body);
                case "festival_soup": return Festival.Soup(body);
                case "festival_leave": return Festival.Leave();
                case "number": return Festival.Number(body);
                // (for trying things out only: the game's own debug console. A session that used it is thrown away
                // by restarting the game before it saves; the bot never sends this)
                case "debug_command": return Game1.game1.parseDebugInput(Util.Str(body, "command")) ? Util.Ok("ran") : Util.Error("the debug command failed");
                default: return Util.Error($"unknown action {action}");
            }
        }

        /// <summary>The answer, written after the frame the action was applied in.</summary>
        public static JObject Finish(JObject result, JObject body)
        {
            var answer = result ?? Util.Error("not applied");
            answer["tick"] = Game1.ticks;
            string action = Util.Str(body, "action");
            if (Context.IsWorldReady && (action.StartsWith("fish") || action == "hook" || action == "cast"))
                answer["fishing"] = Fishing.State();
            return answer;
        }

        private static Farmer P => Game1.player;

        internal static bool Select(int slot)
        {
            if (slot < 0 || slot >= P.Items.Count || slot >= P.MaxItems)
                return false;
            P.CurrentToolIndex = slot;
            return true;
        }

        internal static JObject Busy()
        {
            if (P.isEating)
                return Util.Error("the player is eating");
            if (!P.CanMove)
                return Util.Error("the player cannot move now");
            if (P.UsingTool)
                return Util.Error("the player is using a tool");
            return null;
        }

        // ---------------------------------------------------------------- moving

        private static JObject Walk(JObject body)
        {
            if (Busy() is JObject busy)
                return busy;
            var points = (body["path"] as JArray)?.Select(t => new Point((int)t[0], (int)t[1])).ToList();
            if (points == null || points.Count == 0)
                return Util.Error("an empty path");
            var stack = new Stack<Point>();
            for (int i = points.Count - 1; i >= 0; i--)
                stack.Push(points[i]);
            Run();
            // (a thing held on purpose is walked with: the prismatic shard carried between the desert's three pillars)
            int hold = Util.Int(body, "hold", -1);
            if (hold >= 0 && hold < P.Items.Count && P.Items[hold] != null)
                P.CurrentToolIndex = hold;
            else
                HandsFree();
            P.controller = new PathFindController(stack, Game1.currentLocation, P, points[points.Count - 1]);
            return Util.Ok($"walking {points.Count} tiles");
        }

        private static JObject WalkTo(int x, int y)
        {
            if (Busy() is JObject busy)
                return busy;
            var ctrl = new PathFindController(P, Game1.currentLocation, new Point(x, y), -1);
            if (ctrl.pathToEndPoint == null || ctrl.pathToEndPoint.Count == 0)
                return Util.Error("the game finds no path there");
            Run();
            HandsFree();
            P.controller = ctrl;
            return Util.Ok();
        }

        /// <summary>Nothing is carried on a walk. A thing set down, given, eaten or held up to something stays the
        /// thing in hand afterwards, and the farmer then walks about with it held overhead, across the whole valley:
        /// a tool is taken in hand instead (it is not held up), as a player's hand goes back to one. Whatever needs
        /// the thing again picks it by its slot.</summary>
        private static void HandsFree()
        {
            if (P.ActiveObject == null && !(P.CurrentItem is StardewValley.Objects.Furniture))
                return;
            int tool = -1, empty = -1;
            for (int i = 0; i < P.Items.Count && i < P.MaxItems; i++)
            {
                if (P.Items[i] is Tool && tool < 0)
                    tool = i;
                if (P.Items[i] == null && empty < 0)
                    empty = i;
            }
            if (tool >= 0 || empty >= 0)
                P.CurrentToolIndex = tool >= 0 ? tool : empty;
        }

        /// <summary>Every walk at a run: the walk controller keeps whatever pace the player last had.</summary>
        private static void Run()
        {
            P.setRunning(true, true);
        }

        private static JObject StepTo(int dir)
        {
            if (Busy() is JObject busy)
                return busy;
            var target = Util.Step(P.TilePoint, dir);
            var stack = new Stack<Point>();
            stack.Push(target);
            Run();
            P.controller = new PathFindController(stack, Game1.currentLocation, P, target);
            return Util.Ok();
        }

        /// <summary>The warp the player stands on, as walking onto it would.</summary>
        private static JObject WarpHere()
        {
            var box = P.GetBoundingBox();
            var w = Game1.currentLocation.isCollidingWithWarpOrDoor(box, P) ?? Game1.currentLocation.isCollidingWithWarp(box, P);
            if (w == null)
            {
                box.Offset(Util.Step(Point.Zero, P.FacingDirection).X * 32, Util.Step(Point.Zero, P.FacingDirection).Y * 32);
                w = Game1.currentLocation.isCollidingWithWarp(box, P);
            }
            if (w == null)
                return Hands.Rune() ?? Util.Error("no warp here");
            P.warpFarmer(w);
            return Util.Ok($"to {w.TargetName}");
        }

        /// <summary>
        /// Free a player left frozen: mid-swing for good, or unable to move with no menu, cutscene or fishing to
        /// explain it (another mod fighting over the player, an animation that never ended). The bot asks after
        /// seconds of this; the game's own way out of any animation or action, then movement handed back.
        /// </summary>
        private static JObject Unstick()
        {
            if (Game1.activeClickableMenu != null || Game1.eventUp || Game1.CurrentEvent != null || Game1.dialogueUp)
                return Util.Error($"a menu or cutscene is up (menu {Game1.activeClickableMenu?.GetType().Name ?? "none"}, event {Game1.eventUp}/{Game1.CurrentEvent?.id ?? "none"}, dialogue {Game1.dialogueUp}, minigame {Game1.currentMinigame?.GetType().Name ?? "none"})");
            if (Game1.globalFade || Game1.fadeToBlack || Game1.newDay)
                return Util.Error("the screen is fading");
            // a farmer hurt past bearing falls and is held still until the game takes them to the doctor: freed every
            // few updates instead, the farmer stood in the cavern for a minute of the wall's with the clock stopped
            if (Game1.killScreen || P.health <= 0)
                return Util.Error("the farmer is falling");
            // a rod left reeling with no minigame is stuck too; any other fishing goes on by itself
            // a walk pushing against something it cannot pass goes on for good: end it, the bot plans another
            if (P.controller != null && P.CanMove && !P.UsingTool)
            {
                P.controller = null;
                P.Halt();
                return Util.Ok("stopped the walk");
            }
            if (Game1.currentLocation is FarmHouse home && !home.isTileOnMap(P.TilePoint.X, P.TilePoint.Y))
            {
                P.controller = null;
                P.Position = Utility.PointToVector2(home.GetPlayerBedSpot()) * 64f;
                return Util.Ok("back by the bed from outside the walls");
            }
            if (P.CurrentTool is FishingRod rod && rod.inUse())
            {
                if (Fishing.Phase() != "reeling")
                    return Util.Error("fishing");
                rod.resetState();
            }
            if (P.CanMove && !P.UsingTool && !P.isEating)
                return Util.Error("the player is not stuck");
            bool wasUsing = P.UsingTool, couldMove = P.CanMove;
            Fishing.Hold = false;
            // a meal cut off part way is finished as the game would (its energy and health given), not thrown away
            if (P.isEating)
                Hands.FinishMeal();
            P.completelyStopAnimatingOrDoingAction();
            // a meal cut off part way leaves the player "eating" for good
            P.isEating = false;
            P.itemToEat = null;
            P.freezePause = 0;
            P.forceCanMove();
            P.UsingTool = false;
            P.CanMove = true;
            P.canReleaseTool = false;
            P.toolPower.Value = 0;
            P.controller = null;
            ModEntry.Log.Log($"freed the player at {P.currentLocation?.Name} {P.TilePoint} (using a tool: {wasUsing}, could move: {couldMove})", LogLevel.Info);
            return Util.Ok("freed the player");
        }

        private static JObject Face(JObject body)
        {
            // turning mid-swing or mid-meal cuts the animation off and leaves the player frozen
            if (Busy() is JObject busy)
                return busy;
            int dir = body["dir"] != null ? Util.Int(body, "dir") : Util.Facing(P.TilePoint, new Point(Util.Int(body, "x"), Util.Int(body, "y")));
            P.faceDirection(dir);
            return Util.Ok();
        }

        // ---------------------------------------------------------------- tools and things

        /// <summary>Updates a weapon swing is given (a normal one takes far fewer).</summary>
        private const int SwingTicks = 45;
        private static int swingEnds;

        /// <summary>A swing a monster cut into can fail to end, leaving the farmer holding it for good: end it. (And a
        /// meal cut off: finished.)</summary>
        public static void AfterFrame()
        {
            Hands.WatchMeal();
            if (swingEnds == 0 || Game1.ticks < swingEnds)
                return;
            swingEnds = 0;
            if (Context.IsWorldReady && P.UsingTool && P.CurrentTool is MeleeWeapon weapon && !weapon.isScythe())
            {
                P.completelyStopAnimatingOrDoingAction();
                P.UsingTool = false;
                P.forceCanMove();
            }
        }

        private static JObject UseTool(int slot, int x, int y)
        {
            if (Busy() is JObject busy)
                return busy;
            if (!Select(slot) || !(P.CurrentItem is Tool))
                return Util.Error("no tool in that slot");
            var target = new Point(x, y);
            // (a pan is used from the bank at the glint out in the water)
            int reach = P.CurrentItem is MeleeWeapon ? 2 : P.CurrentItem is StardewValley.Tools.Pan ? 4 : 1;
            if (Util.Distance(P.TilePoint, target) > reach)
                return Util.Error($"({x}, {y}) is out of reach");
            if (target != P.TilePoint)
                P.faceDirection(Util.Facing(P.TilePoint, target));
            // a blade is aimed at the monster itself, by where it really stands: one that has crawled onto the farmer's
            // own tile, or stands half a tile to the side, is missed by a swing aimed at a tile (seen: four blows taken
            // from a grub underfoot, none landed)
            if (P.CurrentItem is MeleeWeapon blade && !blade.isScythe())
            {
                var me = P.GetBoundingBox().Center;
                StardewValley.Monsters.Monster nearest = null;
                long best = 160L * 160L;
                foreach (var m in Game1.currentLocation.characters.OfType<StardewValley.Monsters.Monster>())
                {
                    if (m.Health <= 0)
                        continue;
                    var c = m.GetBoundingBox().Center;
                    long d = (long)(c.X - me.X) * (c.X - me.X) + (long)(c.Y - me.Y) * (c.Y - me.Y);
                    if (d < best)
                    {
                        best = d;
                        nearest = m;
                    }
                }
                if (nearest != null)
                {
                    var c = nearest.GetBoundingBox().Center;
                    int dx = c.X - me.X, dy = c.Y - me.Y;
                    if (dx != 0 || dy != 0)
                        P.faceDirection(Math.Abs(dx) > Math.Abs(dy) ? (dx > 0 ? 1 : 3) : (dy > 0 ? 2 : 0));
                }
            }
            P.lastClick = new Vector2(x * 64 + 32, y * 64 + 32);
            Game1.wasMouseVisibleThisFrame = false;
            P.BeginUsingTool();
            // a sword, dagger or club swings when the button is let go; begun and not ended it never finishes
            if (P.CurrentItem is MeleeWeapon weapon && !weapon.isScythe())
            {
                P.EndUsingTool();
                swingEnds = Game1.ticks + SwingTicks;
            }
            // an upgraded watering can or hoe charges while the button is held: let it go at once (one tile), or the
            // farmer holds it for good
            else if (P.CurrentTool is Tool held && held.UpgradeLevel > 0 && (held is WateringCan || held is Hoe))
            {
                P.EndUsingTool();
            }
            return Util.Ok();
        }

        private static JObject Interact(JObject body)
        {
            if (Busy() is JObject busy)
                return busy;
            if (body["slot"] != null && !Select(Util.Int(body, "slot")))
                return Util.Error("no such slot");
            var tile = new Point(Util.Int(body, "x"), Util.Int(body, "y"));
            // (and the tile two up: the game's own action button looks there too when the tile ahead answers nothing,
            // which is how a keeper is spoken to across a counter, and how the hull of Willy's boat is reached from
            // the end of his dock)
            bool across = tile.X == P.TilePoint.X && tile.Y == P.TilePoint.Y - 2;
            if (Util.Distance(P.TilePoint, tile) > 1 && !(Math.Abs(P.TilePoint.X - tile.X) == 1 && Math.Abs(P.TilePoint.Y - tile.Y) == 1) && !across)
                return Util.Error($"({tile.X}, {tile.Y}) is out of reach");
            if (tile != P.TilePoint)
                P.faceDirection(Util.Facing(P.TilePoint, tile));
            // (the walk that brought the farmer here is over: left set, it plays its walking pose over whatever the
            // click starts. The stardrop in the chest on floor 100 of the Mines is eaten on the spot, and that meal
            // never ended)
            P.controller = null;
            P.Halt();
            bool did = Game1.tryToCheckAt(new Vector2(tile.X, tile.Y), P);
            if (!did)
                did = Game1.currentLocation.checkAction(new xTile.Dimensions.Location(tile.X, tile.Y), Game1.viewport, P);
            return new JObject { ["status"] = "ok", ["did"] = did };
        }

        private static JObject Place(int slot, int x, int y)
        {
            if (Busy() is JObject busy)
                return busy;
            if (!Select(slot) || P.ActiveObject == null)
                return Util.Error("nothing placeable in that slot");
            if (Util.Distance(P.TilePoint, new Point(x, y)) > 1)
                return Util.Error($"({x}, {y}) is out of reach");
            P.faceDirection(Util.Facing(P.TilePoint, new Point(x, y)));
            bool placed = Utility.tryToPlaceItem(Game1.currentLocation, P.ActiveObject, x * 64 + 32, y * 64 + 32);
            if (placed)
                return Util.Ok();
            var here = new Vector2(x, y);
            return Util.Error($"cannot place that at ({x}, {y}): fits {P.ActiveObject.canBePlacedHere(Game1.currentLocation, here)}, "
                + $"in reach {Utility.playerCanPlaceItemHere(Game1.currentLocation, P.ActiveObject, x * 64 + 32, y * 64 + 32, P)}");
        }

        private static JObject Ship(JObject body)
        {
            var farm = Game1.currentLocation as Farm;
            var bin = farm?.buildings.OfType<ShippingBin>().FirstOrDefault();
            if (bin == null)
                return Util.Error("no shipping bin here");
            if (Util.Distance(P.TilePoint, new Point(bin.tileX.Value, bin.tileY.Value)) > 2 && Util.Distance(P.TilePoint, new Point(bin.tileX.Value + 1, bin.tileY.Value)) > 2)
                return Util.Error("too far from the shipping bin");
            // (slot, count) pairs; a bare slot ships the whole stack
            var items = (body["items"] as JArray ?? new JArray()).Select(t => (slot: (int)t[0], count: (int)t[1])).ToList();
            items.AddRange((body["slots"] as JArray ?? new JArray()).Select(t => (slot: (int)t, count: int.MaxValue)));
            // the purse is a 32-bit number the game never clamps: paid past 2,147,483,647 overnight it wraps into a debt.
            // What the bin holds and what goes in now never takes it past the top, less a margin for the day's other gold
            long room = (long)int.MaxValue - PurseMargin - P.Money - farm.getShippingBin(P).Where(i => i != null).Sum(i => SaleValue(i) * (long)i.Stack);
            int shipped = 0, held = 0;
            foreach (var (slot, wanted) in items)
            {
                if (!Select(slot) || P.ActiveItem == null || !P.ActiveItem.canBeShipped() || wanted <= 0)
                    continue;
                var item = P.ActiveItem;
                long unit = Math.Max(0, SaleValue(item));
                int count = (int)Math.Min(Math.Min(wanted, item.Stack), unit == 0 ? item.Stack : Math.Max(0, room / unit));
                if (count < Math.Min(wanted, item.Stack))
                    held++;
                if (count <= 0)
                    continue;
                room -= unit * count;
                if (count >= item.Stack)
                {
                    if (bin.leftClicked())
                        shipped++;
                    continue;
                }
                // part of the stack: what the bin's own click does, with a split-off stack
                var part = item.getOne();
                part.Stack = count;
                item.Stack -= count;
                farm.getShippingBin(P).Add(part);
                farm.lastItemShipped = part;
                shipped++;
            }
            if (held > 0)
                ModEntry.Log.Log($"ship: {held} stacks held back, the purse ({P.Money}) is near the top of what it can hold", LogLevel.Warn);
            return shipped > 0 ? new JObject { ["status"] = "ok", ["shipped"] = shipped, ["held"] = held }
                : held > 0 ? Util.Error("nothing shipped: the purse is near its limit") : Util.Error("nothing shipped (too far from the bin?)");
        }

        /// <summary>Gold kept free under the purse's 32-bit limit for what else comes in before the night's payout (a
        /// quest's reward, a sale at a counter).</summary>
        private const long PurseMargin = 250_000;

        /// <summary>What the game pays for one of this item at the bin: the professions' and quality's due included.</summary>
        private static long SaleValue(Item item)
        {
            return item is StardewValley.Object o ? o.sellToStorePrice(P.UniqueMultiplayerID) : Utility.getSellToStorePriceOfItem(item, false);
        }

        private static JObject Store(JObject body)
        {
            var at = new Vector2(Util.Int(body, "x"), Util.Int(body, "y"));
            if (!(Game1.currentLocation.objects.TryGetValue(at, out var obj) && obj is Chest chest))
                return Util.Error("no chest there");
            if (Util.Distance(P.TilePoint, new Point((int)at.X, (int)at.Y)) > 1)
                return Util.Error("the chest is out of reach");
            int moved = 0;
            foreach (var slot in (body["slots"] as JArray ?? new JArray()).Select(t => (int)t))
            {
                if (slot < 0 || slot >= P.Items.Count || P.Items[slot] == null)
                    continue;
                var left = chest.addItem(P.Items[slot]);
                if (left == null)
                    moved++;
                P.Items[slot] = left;
            }
            return new JObject { ["status"] = "ok", ["stored"] = moved };
        }

        /// <summary>Take items out of a chest: [[id, count], ...], as dragging them across its menu would.</summary>
        private static JObject Withdraw(JObject body)
        {
            var at = new Vector2(Util.Int(body, "x"), Util.Int(body, "y"));
            if (!(Game1.currentLocation.objects.TryGetValue(at, out var obj) && obj is Chest chest))
                return Util.Error("no chest there");
            if (Util.Distance(P.TilePoint, new Point((int)at.X, (int)at.Y)) > 1)
                return Util.Error("the chest is out of reach");
            int taken = 0;
            foreach (var want in body["items"] as JArray ?? new JArray())
            {
                string id = (string)want[0];
                int count = (int)want[1];
                var items = chest.Items;
                // (the best of it first: a bundle that asks for gold-starred crops was brought the one plain melon
                // lying by, with four starred ones left in the chest)
                // ("best": for a bundle; else the plainest first: what is fetched to be cooked, crafted with or given
                // away took the gold-starred pumpkins a bundle was waiting for)
                bool best = Util.Bool(body, "best");
                var order = Enumerable.Range(0, items.Count).Where(n => items[n] != null && items[n].QualifiedItemId == id)
                    .OrderBy(n => best ? -items[n].Quality : items[n].Quality).ToList();
                foreach (int i in order)
                {
                    if (count <= 0)
                        break;
                    var item = items[i];
                    if (item == null || item.QualifiedItemId != id)
                        continue;
                    int n = Math.Min(count, item.Stack);
                    var part = item.getOne();
                    part.Stack = n;
                    if (!P.couldInventoryAcceptThisItem(part))
                        break;
                    P.addItemToInventoryBool(part);
                    item.Stack -= n;
                    if (item.Stack <= 0)
                        items[i] = null;
                    count -= n;
                    taken += n;
                }
                chest.clearNulls();
            }
            return taken > 0 ? new JObject { ["status"] = "ok", ["taken"] = taken } : Util.Error("nothing taken (not there, or no room)");
        }

        /// <summary>The inventory's trash can: throw away the items in these slots (never tools).</summary>
        private static JObject Trash(JObject body)
        {
            int trashed = 0;
            foreach (var slot in (body["slots"] as JArray ?? new JArray()).Select(t => (int)t))
            {
                if (slot < 0 || slot >= P.Items.Count || P.Items[slot] == null)
                    continue;
                var item = P.Items[slot];
                if (item is Tool || !item.canBeTrashed())
                    continue;
                Utility.trashItem(item);
                P.Items[slot] = null;
                trashed++;
            }
            return trashed > 0 ? new JObject { ["status"] = "ok", ["trashed"] = trashed } : Util.Error("nothing could be thrown away");
        }

        /// <summary>Throw away what is in these slots of a chest, as dragging it to the trash can would.</summary>
        private static JObject ChestTrash(JObject body)
        {
            var at = new Vector2(Util.Int(body, "x"), Util.Int(body, "y"));
            if (!(Game1.currentLocation.objects.TryGetValue(at, out var obj) && obj is Chest chest))
                return Util.Error("no chest there");
            if (Util.Distance(P.TilePoint, new Point((int)at.X, (int)at.Y)) > 1)
                return Util.Error("the chest is out of reach");
            int trashed = 0;
            foreach (var slot in (body["slots"] as JArray ?? new JArray()).Select(t => (int)t))
            {
                // (never a tool: a hoe went to the Lost and Found, and the farm stood unplanted for a year)
                if (slot < 0 || slot >= chest.Items.Count || chest.Items[slot] == null || chest.Items[slot] is Tool || !chest.Items[slot].canBeTrashed())
                    continue;
                Utility.trashItem(chest.Items[slot]);
                chest.Items[slot] = null;
                trashed++;
            }
            chest.clearNulls();
            return trashed > 0 ? new JObject { ["status"] = "ok", ["trashed"] = trashed } : Util.Error("nothing could be thrown away");
        }

        /// <summary>Put bait or tackle on a rod, as dropping it on the rod in the inventory does.</summary>
        private static JObject Attach(int rodSlot, int slot)
        {
            if (Busy() is JObject busy)
                return busy;
            if (rodSlot < 0 || rodSlot >= P.Items.Count || !(P.Items[rodSlot] is FishingRod rod))
                return Util.Error("no fishing rod in that slot");
            if (slot < 0 || slot >= P.Items.Count || !(P.Items[slot] is StardewValley.Object item) || !rod.canThisBeAttached(item))
                return Util.Error("that cannot go on the rod");
            P.Items[slot] = rod.attach(item);
            return Util.Ok();
        }

        /// <summary>The farmhouse television, from beside it (its tile can sit behind furniture).</summary>
        private static JObject WatchTv()
        {
            if (Busy() is JObject busy)
                return busy;
            var tv = Game1.currentLocation.furniture.OfType<TV>().FirstOrDefault();
            if (tv == null)
                return Util.Error("no television here");
            var box = tv.GetBoundingBox();
            var t = P.TilePoint;
            int dx = Math.Max(0, Math.Max(box.Left / 64 - t.X, t.X - (box.Right - 1) / 64));
            int dy = Math.Max(0, Math.Max(box.Top / 64 - t.Y, t.Y - (box.Bottom - 1) / 64));
            if (dx + dy > 3)
                return Util.Error("too far from the television");
            tv.checkForAction(P, false);
            return Util.Ok();
        }

        /// <summary>Put on the boots in a pack slot, as dragging them onto the farmer in the inventory does: the pair
        /// worn before comes back into the slot.</summary>
        /// <summary>Use the object in a pack slot as the action button does with it in hand: a book is read (and
        /// gone), a totem warps.</summary>
        private static JObject UseItem(int slot)
        {
            if (Busy() is JObject busy)
                return busy;
            // the museum's translation guide: taken out of a reward box or a chest by hand it is read then and
            // there (the game's own menus do it); put into the pack by this bridge it lay in a chest unread for years
            if (slot >= 0 && slot < P.Items.Count && P.Items[slot]?.QualifiedItemId == "(O)326")
            {
                P.Items[slot] = null;
                P.canUnderstandDwarves = true;
                Game1.playSound("fireball");
                return Util.Ok();
            }
            if (!Select(slot) || P.ActiveObject == null || P.ActiveObject.bigCraftable.Value)
                return Util.Error("nothing to use in that slot");
            string name = P.ActiveObject.Name;
            if (!P.ActiveObject.performUseAction(Game1.currentLocation))
                return Util.Error($"{name} did nothing");
            P.reduceActiveItemByOne();
            return Util.Ok($"used {name}");
        }

        /// <summary>Craft, with the items named in "protect" (bare or qualified ids) held aside meanwhile: a recipe that
        /// takes "any fish" would otherwise eat the fish a quest waits for.</summary>
        private static JObject CraftProtected(JObject body)
        {
            var protect = new HashSet<string>((body["protect"] as JArray ?? new JArray()).Select(t => (string)t));
            var aside = new List<(int slot, Item item)>();
            var items = P.Items;
            for (int i = 0; i < items.Count; i++)
            {
                if (items[i] != null && (protect.Contains(items[i].QualifiedItemId) || protect.Contains(items[i].ItemId)))
                {
                    aside.Add((i, items[i]));
                    items[i] = null;
                }
            }
            try
            {
                return Craft(Util.Str(body, "name"), Util.Bool(body, "cooking"), Math.Max(1, Util.Int(body, "count", 1)));
            }
            finally
            {
                foreach (var (slot, item) in aside)
                {
                    if (items[slot] == null)
                        items[slot] = item;
                    else if (!P.addItemToInventoryBool(item))
                        Game1.createItemDebris(item, P.getStandingPosition(), P.FacingDirection);
                }
            }
        }

        private static JObject Craft(string name, bool cooking, int count)
        {
            var p = P;
            bool known = cooking ? p.cookingRecipes.ContainsKey(name) : p.craftingRecipes.ContainsKey(name);
            if (!known)
                return Util.Error($"the recipe {name} is not known");
            List<IInventory> extra = null;
            IList<Item> extraItems = null;
            if (cooking)
            {
                if (!(Game1.currentLocation is FarmHouse house) || p.HouseUpgradeLevel < 1)
                    return Util.Error("cooking needs the farmhouse kitchen");
                var fridge = house.fridge.Value;
                if (fridge != null)
                {
                    extra = new List<IInventory> { fridge.Items };
                    extraItems = fridge.Items;
                }
            }
            var recipe = new CraftingRecipe(name, cooking);
            int made = 0;
            for (int i = 0; i < count; i++)
            {
                if (!recipe.doesFarmerHaveIngredientsInInventory(extraItems))
                    break;
                var item = recipe.createItem();
                recipe.consumeIngredients(extra);
                if (!p.addItemToInventoryBool(item))
                    Game1.createItemDebris(item, p.getStandingPosition(), p.FacingDirection);
                if (cooking)
                {
                    p.cookedRecipe(item.ItemId);
                    Game1.stats.checkForCookingAchievements();
                }
                else
                {
                    p.craftingRecipes[name] += recipe.numberProducedPerCraft;
                    Game1.stats.checkForCraftingAchievements();
                }
                // (as the crafting page does: a quest to make this one is done)
                p.NotifyQuests(q => q.OnRecipeCrafted(recipe, item));
                made++;
            }
            return made > 0 ? new JObject { ["status"] = "ok", ["made"] = made } : Util.Error($"not enough ingredients for {name}");
        }

        // ---------------------------------------------------------------- the day, the mines, cutscenes

        private static JObject SkipEvent()
        {
            var ev = Game1.CurrentEvent;
            if (ev == null || !Game1.eventUp)
                return Util.Error("no cutscene");
            // A skipped cutscene (or one that reached its end) only starts fading to black; it is torn down once the
            // fade completes, over a second later. Skipping again clears the fade and starts it over, so asking every
            // frame would hold the cutscene open for good. The game's own skip button guards with `skipped` too.
            if (ev.skipped || Game1.eventOver)
                return Util.Ok("the cutscene is already ending");
            if (!ev.skippable)
                return Util.Error("this cutscene cannot be skipped");
            ev.skipped = true;
            ev.skipEvent();
            return Util.Ok();
        }

        private static JObject Sleep()
        {
            if (!(Game1.currentLocation is FarmHouse house))
                return Util.Error("not at home");
            // the night has begun (fading out, then the day's end): answering again would start the fade over
            if (Game1.newDay && P.isInBed.Value)
                return Util.Ok("already asleep");
            // Game1.NewDay moves on to the next day only for a player in bed (or passed out); for anyone else it stops
            // the clock and freezes the player for good. So into bed first, the way the game puts the player there
            // each morning. isInBed is set at once: the game works it out from the tile only on the next update.
            P.Halt();
            P.controller = null;
            P.Position = Utility.PointToVector2(house.GetPlayerBedSpot()) * 64f;
            BedFurniture.ShiftPositionForBed(P);
            P.isInBed.Value = true;
            house.answerDialogueAction("Sleep_Yes", Array.Empty<string>());
            return Util.Ok("going to sleep");
        }

        private static JObject Elevator(int level)
        {
            var loc = Game1.currentLocation;
            if (loc.Name != "Mine" && !(loc is MineShaft))
                return Util.Error("not at the mine's elevator");
            // floor 1 from the entrance is its ladder down; the elevator itself stops every fifth floor it has reached
            bool ladder = level == 1 && loc.Name == "Mine";
            if (!ladder && (level % 5 != 0 || level > P.deepestMineLevel || level > 120))
                return Util.Error($"the elevator does not go to floor {level}");
            Game1.enterMine(level, null);
            return Util.Ok($"to floor {level}");
        }

        private static JObject LeaveMine()
        {
            if (!(Game1.currentLocation is MineShaft))
                return Util.Error("not in the mines");
            Game1.currentLocation.answerDialogueAction("ExitMine_Leave", Array.Empty<string>());
            return Util.Ok();
        }

        // ---------------------------------------------------------------- donations

        private static JObject MuseumDonate()
        {
            if (!(Game1.currentLocation is LibraryMuseum museum))
                return Util.Error("not in the museum");
            int donated = 0;
            var items = P.Items;
            for (int i = 0; i < items.Count; i++)
            {
                while (items[i] != null && museum.isItemSuitableForDonation(items[i]))
                {
                    var spot = museum.getFreeDonationSpot();
                    if (museum.museumPieces.ContainsKey(spot))
                        break;
                    museum.museumPieces.Add(spot, items[i].ItemId);
                    items[i].Stack--;
                    if (items[i].Stack <= 0)
                        items[i] = null;
                    donated++;
                }
            }
            if (donated == 0)
                return Util.Error("nothing the museum wants");
            Game1.stats.checkForArchaeologyAchievements();
            // (Gunther's quest to donate something, as the donation menu completes it)
            if (P.hasQuest("24"))
                P.completeQuest("24");
            Game1.playSound("newArtifact");
            return new JObject { ["status"] = "ok", ["donated"] = donated };
        }

        /// <summary>The mastery cave's pedestal menu: its button pressed, when a mastery can be claimed there.</summary>
        private static JObject MasteryClaim()
        {
            if (!(Game1.activeClickableMenu is StardewValley.Menus.MasteryTrackerMenu menu))
                return Util.Error("no mastery pedestal is open");
            bool can = ModEntry.Instance.Helper.Reflection.GetField<bool>(menu, "canClaim").GetValue();
            if (!can || menu.mainButton == null)
                return Util.Error("nothing to claim at this pedestal");
            menu.receiveLeftClick(menu.mainButton.bounds.Center.X, menu.mainButton.bounds.Center.Y, true);
            return Util.Ok();
        }

        private static JObject MuseumRewards()
        {
            if (!(Game1.currentLocation is LibraryMuseum museum))
                return Util.Error("not in the museum");
            if (museum.getRewardsForPlayer(P).Count == 0)
                return Util.Error("no rewards to collect");
            museum.OpenRewardMenu();
            return Util.Ok();
        }

        private static JObject BundleDeposit()
        {
            if (!(Game1.activeClickableMenu is JunimoNoteMenu jm))
                return Util.Error("no bundle note open");
            var reflection = ModEntry.Instance.Helper.Reflection;
            int deposited = 0;
            string unpaid = null;
            // (the raccoons' request: a note of one bundle, its page set up by the note itself, and no list of bundles
            // at all. Every visit put in "nothing": the loop below walked the empty list. What goes in is kept, one
            // ingredient at a time, in the world's raccoonBundles, so a part of the request may be given now)
            if (jm.bundles.Count == 0 && jm.currentPageBundle != null && jm.specificBundlePage)
            {
                var only = jm.currentPageBundle;
                var carried = P.Items;
                for (int i = 0; i < carried.Count; i++)
                {
                    foreach (var slot in jm.ingredientSlots)
                    {
                        if (carried[i] == null)
                            break;
                        if (slot.item == null && only.canAcceptThisItem(carried[i], slot))
                        {
                            carried[i] = only.tryToDepositThisItem(carried[i], slot, "LooseSprites\\raccoon_bundle_menu", jm);
                            deposited++;
                        }
                    }
                }
                if (deposited > 0)
                    reflection.GetMethod(jm, "checkIfBundleIsComplete").Invoke();
                if (deposited > 0)
                    return new JObject { ["status"] = "ok", ["deposited"] = deposited, ["complete"] = only.complete };
                var asked = only.ingredients.Where(x => !x.completed).Select(x => $"{x.id}{(string.IsNullOrEmpty(x.preservesId) ? "" : ":" + x.preservesId)} x{x.stack} q{x.quality}");
                return Util.Error("nothing carried that the request takes (it asks " + string.Join(", ", asked) + ")");
            }
            foreach (var bundle in jm.bundles.ToList())
            {
                if (bundle.complete)
                    continue;
                // (a bundle's page adds its slots to whatever is listed: emptied first, see below)
                jm.ingredientSlots.Clear();
                jm.ingredientList.Clear();
                reflection.GetMethod(jm, "setUpBundleSpecificPage").Invoke(bundle);
                if (jm.purchaseButton != null)
                {
                    // a gold bundle: pay for it when the money is there
                    int price = bundle.ingredients.Count > 0 ? bundle.ingredients.Last().stack : int.MaxValue;
                    if (P.Money >= price)
                    {
                        // (the note takes no click while a screen swipe runs, and the swipe is the menu class's own:
                        // one begun by a bundle finished on an earlier visit and cut short by the note closing was
                        // still "running" at every later visit, so the click on the purchase button did nothing, and
                        // the Vault's 25,000 went unpaid for a season. A player waits the swipe out; so does this)
                        JunimoNoteMenu.screenSwipe = null;
                        JunimoNoteMenu.canClick = true;
                        int before = P.Money;
                        jm.receiveLeftClick(jm.purchaseButton.bounds.Center.X, jm.purchaseButton.bounds.Center.Y, true);
                        // (counted only when the gold really went)
                        if (P.Money < before)
                            deposited++;
                        else
                            unpaid = $"the purchase button took no click (bundle {bundle.name}, {price} gold asked, {P.Money} carried)";
                    }
                    else
                        unpaid = $"{price} gold asked, {P.Money} carried";
                }
                else
                {
                    var items = P.Items;
                    for (int i = 0; i < items.Count; i++)
                    {
                        foreach (var slot in jm.ingredientSlots)
                        {
                            if (items[i] == null)
                                break;
                            if (slot.item == null && bundle.canAcceptThisItem(items[i], slot))
                            {
                                items[i] = bundle.tryToDepositThisItem(items[i], slot, "LooseSprites\\JunimoNote", jm);
                                deposited++;
                            }
                        }
                    }
                    reflection.GetMethod(jm, "checkIfBundleIsComplete").Invoke();
                }
                if (jm.specificBundlePage)
                    jm.takeDownBundleSpecificPage();
                // a bundle just finished holds its page for its animation, and the page is not taken down: its filled
                // slots stayed listed, the next bundle's page added its own after them, and the note counted the old
                // ones as the new bundle's and "finished" it with nothing in it (four bundles in one visit, seen).
                // The slots are emptied by hand.
                jm.ingredientSlots.Clear();
                jm.ingredientList.Clear();
            }
            // two bundles finished in one visit: the note checks the other's completion before it lands, and the area
            // is never restored; the area's restoration runs as the note closes
            // (only at the Community Center: the raccoons' request is a note of the same kind, in the Forest)
            if (deposited > 0 && Game1.currentLocation is CommunityCenter cc)
            {
                foreach (int area in Quests.FinishedAreas(cc).Where(a => !cc.areasComplete[a]))
                {
                    cc.markAreaAsComplete(area);
                    cc.areaCompleteReward(area);
                    int restore = area;
                    jm.exitFunction = () => cc.restoreAreaCutscene(restore);
                }
            }
            return deposited > 0 ? new JObject { ["status"] = "ok", ["deposited"] = deposited } : Util.Error(unpaid ?? "nothing to put in these bundles");
        }

        // ---------------------------------------------------------------- the title screen, settings

        private static JObject LoadSave(string name)
        {
            if (Context.IsWorldReady)
                return Util.Error("a save is already loaded");
            if (!(Game1.activeClickableMenu is TitleMenu))
                return Util.Error("not on the title screen");
            if (!Snapshot.Saves().Any(s => (string)s == name))
                return Util.Error($"no save called {name}");
            SaveGame.Load(name);
            Game1.exitActiveMenu();
            return Util.Ok($"loading {name}");
        }

        private static JObject NewGame(JObject body)
        {
            if (Context.IsWorldReady)
                return Util.Error("a save is already loaded");
            if (!(Game1.activeClickableMenu is TitleMenu title))
                return Util.Error("not on the title screen");
            Game1.resetPlayer();
            // male unless asked otherwise; hair as the character menu's gender buttons set it
            bool male = Util.Bool(body, "male", true);
            Game1.player.changeGender(male);
            Game1.player.changeHairStyle(male ? 0 : 16);
            string name = Util.Str(body, "name");
            // no name given: a random one of the farmer's sex (a man's for a man, a woman's for a woman)
            Game1.player.Name = string.IsNullOrWhiteSpace(name) ? Names.Pick(male) : name;
            Game1.player.displayName = Game1.player.Name;
            Game1.player.farmName.Value = Util.Str(body, "farm");
            Game1.player.favoriteThing.Value = Util.Str(body, "favorite");
            Game1.whichFarm = Util.Int(body, "farm_type", 0);
            Game1.startingCabins = 0;
            title.createdNewCharacter(Util.Bool(body, "skip_intro", true));
            return Util.Ok("a new farm");
        }

        private static JObject Configure(JObject body)
        {
            var config = ModEntry.Instance.Config;
            if (body["pause_when_unfocused"] != null)
                config.KeepRunningUnfocused = !Util.Bool(body, "pause_when_unfocused");
            if (body["volume"] != null)
                Settings.Volume = Math.Clamp((float)body["volume"].ToObject<double>(), 0f, 1f);
            if (body["speed"] != null)
                Speed.Set((int)Math.Round(body["speed"].ToObject<double>()));
            if (body["fps"] != null)
                Speed.Frame(Util.Int(body, "fps", 0));
            if (body["farm_speed"] != null)
                Speed.SetFarm((int)Math.Round(body["farm_speed"].ToObject<double>()));
            Settings.Apply(config);
            return new JObject { ["status"] = "ok", ["speed"] = Speed.Factor };
        }
    }
}

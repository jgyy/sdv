// Which actions are acted out, where things are on screen, and the gestures every scene is made of. The scenes
// themselves: HandScenes (out in the world), PackScenes (menus the scene opens for the thing in hand) and ScreenScenes
// (a menu already up).

using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.Xna.Framework;
using Newtonsoft.Json.Linq;
using StardewModdingAPI;
using StardewValley;
using StardewValley.Menus;

namespace SdvBotBridge
{
    internal static partial class Scenes
    {
        /// <summary>Slots shown on the toolbar.</summary>
        private const int ToolbarSlots = 12;

        private static Farmer P => Game1.player;

        /// <summary>The scene for an action; null when there is nothing to show (it is then run as usual). A scene runs
        /// its action exactly as asked and leaves the answer in Show.Result.</summary>
        public static IEnumerable<Beat> For(string action, JObject body)
        {
            switch (action)
            {
                case "answer":
                case "menu_click":
                case "menu_close":
                case "menu_ok":
                case "level_up":
                case "buy":
                case "grab_all":
                case "crack_geode":
                case "number":
                case "bundle_deposit":
                case "joja_buy":
                case "office_donate":
                case "mastery_claim":
                    return OnScreen(action, body);
                // reflexes: the click is shown, never waited for
                case "hook":
                case "fish_ok":
                case "fish_stop":
                    Pointer.Click(false);
                    return null;
            }
            if (!Free)
                return null;
            switch (action)
            {
                case "use_tool": return UseTool(body);
                case "interact": return Interact(body);
                case "place": return Place(body);
                case "select": return Choose(body);
                case "eat": return Eat(body);
                case "use": return Use(body);
                case "pet": return Pet(body);
                case "mount": return Mount(body);
                case "dismount": return ClickSelf(body);
                case "tv": return Television(body);
                case "festival_use": return FestivalClick(body);
                case "cast": return Cast(body);
                case "tend": return Tend(body);
                case "set_down": return body["till"] != null ? Till(body) : SetDown(body);
                case "feed": return Feed(body);
                case "equip": return Equip(body);
                case "trash": return Trash(body);
                case "attach": return Attach(body);
                case "craft": return Craft(body);
                case "store": return Store(body);
                case "withdraw": return Withdraw(body);
                case "chest_trash": return ChestTrash(body);
                case "ship": return Ship(body);
                case "elevator": return Elevator(body);
                case "museum_donate": return Museum(body);
                case "quest_rewards": return Journal(body);
                case "accept_daily": return HelpWanted(body);
                default: return null;
            }
        }

        /// <summary>The farmer could open a menu or click the world: nothing up, nothing under way.</summary>
        private static bool Free => Context.IsPlayerFree && P.CanMove && !P.UsingTool && !P.isEating && !Game1.fadeToBlack && !Game1.globalFade && !Game1.newDay;

        // ---------------------------------------------------------------- where things are (window pixels)

        private static Func<Vector2> Ui(Rectangle bounds) => () => new Vector2(bounds.Center.X, bounds.Center.Y) * Game1.options.uiScale;

        private static Func<Vector2> Ui(ClickableComponent c) => () => new Vector2(c.bounds.Center.X, c.bounds.Center.Y) * Game1.options.uiScale;

        private static Vector2 OnMap(Vector2 world) => (world - new Vector2(Game1.viewport.X, Game1.viewport.Y)) * Game1.options.zoomLevel;

        private static Func<Vector2> Tile(int x, int y) => () => OnMap(new Vector2(x * 64 + 32, y * 64 + 32));

        /// <summary>Whoever stands on the tile (clicked where they are seen), else the tile.</summary>
        private static Character Standing(int x, int y)
        {
            var tile = new Point(x, y);
            var loc = Game1.currentLocation;
            return (Character)loc.characters.FirstOrDefault(c => c.TilePoint == tile) ?? loc.animals.Values.FirstOrDefault(a => a.TilePoint == tile);
        }

        private static Func<Vector2> Body(Character c) => () => OnMap(new Vector2(c.GetBoundingBox().Center.X, c.GetBoundingBox().Center.Y - 32));

        // ---------------------------------------------------------------- gestures

        private static IEnumerable<Beat> Click(Func<Vector2> at, bool right = false, double most = 380)
        {
            yield return Beat.Glide(at, most);
            Pointer.Press(right);
            yield return Beat.Wait(70);
            Pointer.Release();
        }

        /// <summary>Take what is at one place and let it go at another, the button held between.</summary>
        private static IEnumerable<Beat> Drag(Rectangle from, Func<Vector2> to, Item item)
        {
            yield return Beat.Glide(Ui(from));
            Pointer.Press(false);
            Pointer.Carry(item, from);
            yield return Beat.Wait(90);
            yield return Beat.Glide(to, 420);
            yield return Beat.Wait(60);
            Pointer.Release();
        }

        private static ClickableComponent Slot(InventoryMenu menu, int slot) =>
            menu != null && slot >= 0 && slot < menu.inventory.Count ? menu.inventory[slot] : null;

        /// <summary>The backpack, on the game menu's first tab.</summary>
        private static InventoryPage OpenPack()
        {
            var menu = new GameMenu(GameMenu.inventoryTab, -1, true);
            Show.Open(menu);
            return menu.GetCurrentPage() as InventoryPage;
        }

        /// <summary>Pick the thing in this slot, as a player does: on the toolbar, or in the backpack when it lies
        /// below the first row. With `take` it is in hand afterwards; without, the action itself takes it.</summary>
        private static IEnumerable<Beat> Pick(int slot, bool take = true)
        {
            if (slot < 0 || slot >= P.Items.Count || slot >= P.MaxItems || slot == P.CurrentToolIndex || P.Items[slot] == null)
                yield break;
            if (slot < ToolbarSlots)
            {
                var bar = Game1.onScreenMenus.OfType<Toolbar>().FirstOrDefault();
                if (bar == null || slot >= bar.buttons.Count)
                    yield break;
                foreach (var b in Click(Ui(bar.buttons[slot])))
                    yield return b;
                Game1.playSound("toolSwap");
            }
            else
            {
                var pack = OpenPack();
                yield return Beat.Wait(150);
                if (Slot(pack?.inventory, slot) is ClickableComponent c)
                    foreach (var b in Click(Ui(c)))
                        yield return b;
                yield return Beat.Wait(100);
                Show.Close();
            }
            if (take)
                Actions.Select(slot);
        }

        /// <summary>A click, then the action.</summary>
        private static IEnumerable<Beat> ClickThenRun(JObject body, Func<Vector2> at, bool right = false, double most = 380)
        {
            foreach (var b in Click(at, right, most))
                yield return b;
            Show.Result = Show.Run(body);
        }

        /// <summary>The same action, with these of its parameters changed: one part of it.</summary>
        private static JObject Part(JObject body, params (string key, JToken value)[] changes)
        {
            var part = (JObject)body.DeepClone();
            foreach (var (key, value) in changes)
                part[key] = value;
            return part;
        }

        private static int Count(JObject result, string key) => result[key]?.ToObject<int>() ?? 0;

        private static bool Refused(JObject result) => (string)result["status"] == "error";
    }
}

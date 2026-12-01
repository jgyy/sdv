// Festivals: what stands where on the festival's ground, and what a visitor does there: a click on a booth or on
// a villager, things set out in the grange display, a number typed into a counter's box, the way out.
//
// Everything here is what a player at the festival could do with the mouse: the booths are found by their tiles
// (the same tile numbers the game's own click handler goes by), and each action ends in the game's own method for it.

using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.Xna.Framework;
using Newtonsoft.Json.Linq;
using StardewValley;
using StardewValley.Menus;

namespace SdvBotBridge
{
    internal static class Festival
    {
        private static Farmer P => Game1.player;

        /// <summary>The Fair's booths, by the Buildings tile the game's click handler knows each by.</summary>
        private static readonly Dictionary<int, string> Booths = new Dictionary<int, string>
        {
            [308] = "wheel", [309] = "wheel",
            [87] = "tokens", [88] = "tokens",
            [501] = "slingshot", [502] = "slingshot",
            [510] = "prizes", [511] = "prizes",
            [349] = "grange", [350] = "grange", [351] = "grange",
            [303] = "fishing", [304] = "fishing",
            [540] = "strength",
            [505] = "fortune", [506] = "fortune",
            [175] = "burger", [176] = "burger",
        };

        private static Event Running => Game1.eventUp && Game1.CurrentEvent != null && Game1.CurrentEvent.isFestival ? Game1.CurrentEvent : null;

        /// <summary>The festival under way (null when there is none): its booths, its people, the star tokens held.</summary>
        public static JToken State()
        {
            var ev = Running;
            if (ev == null)
                return JValue.CreateNull();
            var loc = Game1.currentLocation;
            var spots = new JArray();
            var layer = loc?.Map?.GetLayer("Buildings");
            if (layer != null)
            {
                for (int y = 0; y < layer.LayerHeight; y++)
                {
                    for (int x = 0; x < layer.LayerWidth; x++)
                    {
                        var tile = layer.Tiles[x, y];
                        if (tile == null)
                            continue;
                        if (tile.TileSheet.Id == "untitled tile sheet" && Booths.TryGetValue(tile.TileIndex, out string kind))
                            spots.Add(new JObject { ["kind"] = kind, ["x"] = x, ["y"] = y });
                        // (a shop counter of the festival: its tile says so)
                        if (tile.Properties.TryGetValue("Action", out var action) && action != null)
                            spots.Add(new JObject { ["kind"] = "action", ["x"] = x, ["y"] = y, ["action"] = action.ToString() });
                    }
                }
            }
            var actors = new JArray(ev.actors.Select(a => new JObject { ["name"] = a.Name, ["x"] = a.TilePoint.X, ["y"] = a.TilePoint.Y }));
            int shown = P.team.grangeDisplay.Count(i => i != null);
            return new JObject
            {
                ["id"] = ev.id,
                ["tokens"] = P.festivalScore,
                ["judged"] = ev.grangeJudged,
                ["score"] = ev.grangeScore,
                ["grange"] = shown,
                ["spots"] = spots,
                ["actors"] = actors,
                ["width"] = layer?.LayerWidth ?? 0,
                ["height"] = layer?.LayerHeight ?? 0,
            };
        }

        /// <summary>A click on a tile of the festival: a booth, a villager, the grange display.</summary>
        public static JObject Use(JObject body)
        {
            var ev = Running;
            if (ev == null)
                return Util.Error("no festival is under way");
            if (!P.CanMove)
                return Util.Error("the player cannot move now");
            var tile = new Point(Util.Int(body, "x"), Util.Int(body, "y"));
            if (Math.Abs(P.TilePoint.X - tile.X) > 1 || Math.Abs(P.TilePoint.Y - tile.Y) > 1)
                return Util.Error($"({tile.X}, {tile.Y}) is out of reach");
            if (tile != P.TilePoint)
                P.faceDirection(Util.Facing(P.TilePoint, tile));
            P.Halt();
            bool did = ev.checkAction(new xTile.Dimensions.Location(tile.X, tile.Y), Game1.viewport, P);
            return new JObject { ["status"] = "ok", ["did"] = did };
        }

        /// <summary>One of each of these backpack slots into the grange display's next empty places (nine at most).</summary>
        public static JObject Grange(JObject body)
        {
            var ev = Running;
            if (ev == null)
                return Util.Error("no festival is under way");
            if (ev.grangeJudged)
                return Util.Error("the display has been judged");
            var display = P.team.grangeDisplay;
            while (display.Count < 9)
                display.Add(null);
            int put = 0;
            foreach (var token in body["slots"] as JArray ?? new JArray())
            {
                int slot = (int)token;
                if (slot < 0 || slot >= P.Items.Count || !(P.Items[slot] is StardewValley.Object item) || !Utility.highlightSmallObjects(item))
                    continue;
                int at = Enumerable.Range(0, 9).FirstOrDefault(i => display[i] == null, -1);
                if (at < 0)
                    break;
                var one = item.getOne();
                one.Stack = 1;
                ev.addItemToGrangeDisplay(one, at, false);
                if (display[at] == null)
                    continue;
                item.Stack -= 1;
                if (item.Stack <= 0)
                    P.Items[slot] = null;
                put++;
            }
            return new JObject { ["status"] = "ok", ["put"] = put, ["shown"] = display.Count(i => i != null) };
        }

        /// <summary>The number box of a counter (how many tokens to bet, how many to buy): this number, and its OK.</summary>
        public static JObject Number(JObject body)
        {
            if (!(Game1.activeClickableMenu is NumberSelectionMenu menu))
                return Util.Error("no number is asked for");
            int value = Util.Int(body, "value", 1);
            var reflect = ModEntry.Instance.Helper.Reflection;
            int least = reflect.GetField<int>(menu, "minValue").GetValue();
            int most = reflect.GetField<int>(menu, "maxValue").GetValue();
            if (most >= 0)
                value = Math.Min(value, most);
            value = Math.Max(value, least);
            reflect.GetField<int>(menu, "currentValue").SetValue(value);
            var ok = menu.okButton;
            menu.receiveLeftClick(ok.bounds.Center.X, ok.bounds.Center.Y, true);
            return new JObject { ["status"] = "ok", ["value"] = value };
        }

        /// <summary>One of the thing in this backpack slot into the Luau's soup, from beside its pot: what choosing it
        /// in the pot's own screen does (the governor tastes what each farmer put in, once).</summary>
        public static JObject Soup(JObject body)
        {
            var ev = Running;
            if (ev == null)
                return Util.Error("no festival is under way");
            int slot = Util.Int(body, "slot", -1);
            if (slot < 0 || slot >= P.Items.Count || !(P.Items[slot] is StardewValley.Object item) || item.bigCraftable.Value || item.Edibility == -300)
                return Util.Error("nothing for a soup in that slot");
            var at = P.TilePoint;
            bool near = false;
            for (int dx = -2; dx <= 2 && !near; dx++)
                for (int dy = -2; dy <= 2 && !near; dy++)
                    near = (Game1.currentLocation.doesTileHaveProperty(at.X + dx, at.Y + dy, "Action", "Buildings") ?? "").StartsWith("LuauSoup");
            if (!near)
                return Util.Error("not beside the soup's pot");
            if (ev.specialEventVariable2)
                return Util.Error("something was put in already");
            P.team.luauIngredients.Add(item.getOne());
            ev.specialEventVariable2 = true;
            if (--item.Stack <= 0)
                P.Items[slot] = null;
            Game1.playSound("dropItemInWater");
            return Util.Ok($"put a {item.Name} in the soup");
        }

        /// <summary>Home from the festival: what answering yes at its edge does.</summary>
        public static JObject Leave()
        {
            var ev = Running;
            if (ev == null)
                return Util.Error("no festival is under way");
            ev.forceEndFestival(P);
            return Util.Ok("left the festival");
        }
    }
}

// GET /map?location=Name and GET /graph: a location's tiles, warps, doors and action tiles, and every location's
// exits (to route between them). The tile characters are documented in src/world/map.rs on the Rust side.

using System;
using System.Collections.Generic;
using System.Linq;
using System.Text;
using Microsoft.Xna.Framework;
using Newtonsoft.Json.Linq;
using StardewValley;
using StardewValley.Buildings;
using StardewValley.Locations;
using StardewValley.Objects;
using StardewValley.TerrainFeatures;
using xTile.Dimensions;
using SObject = StardewValley.Object;

namespace SdvBotBridge
{
    internal static class Maps
    {
        public static GameLocation Find(string name)
        {
            if (string.IsNullOrEmpty(name))
                return Game1.currentLocation;
            if (Game1.currentLocation != null && Game1.currentLocation.NameOrUniqueName == name)
                return Game1.currentLocation;
            // (a festival's ground is a map of its own, in no list: asked for by its name, it is where the player stands)
            if (Game1.currentLocation != null && (Game1.currentLocation.NameOrUniqueName == name || Game1.currentLocation.Name == name))
                return Game1.currentLocation;
            return Game1.getLocationFromName(name) ?? Game1.getLocationFromName(name, true);
        }

        private static char ObjectChar(SObject obj)
        {
            if (obj.isPassable())
                return '+';
            if (obj.IsWeeds())
                return 'W';
            if (obj.IsBreakableStone())
                return 'S';
            // the boulder that walls off the Dwarf at the Mines' entrance breaks to a steel pickaxe: a stone to the walks
            if (obj.Name == "Boulder" && (Game1.player.getToolFromName("Pickaxe")?.UpgradeLevel ?? 0) >= 2)
                return 'S';
            if (obj.IsTwig())
                return 't';
            return 'O';
        }

        private static char FeatureChar(TerrainFeature tf)
        {
            switch (tf)
            {
                case HoeDirt hd:
                    return hd.crop != null && hd.crop.raisedSeeds.Value ? 'T' : '=';
                // a wild tree can be felled ('F': its stump too); a seed or sprout is walked over ('s'); a tapped tree
                // and a fruit tree are never cut, so they read as objects
                case Tree t:
                    return t.isPassable() ? 's' : t.tapped.Value ? 'O' : 'F';
                case FruitTree:
                    return 'O';
                case Flooring:
                    return '+';
                // grass is walked through ('g'): the scythe cuts it
                case Grass:
                    return 'g';
                default:
                    return tf.isPassable() ? '.' : 'O';
            }
        }

        /// <summary>The location's tiles, one character each.</summary>
        public static char[,] Tiles(GameLocation loc, out bool[,] dig)
        {
            int w = loc.Map.Layers[0].LayerWidth, h = loc.Map.Layers[0].LayerHeight;
            var t = new char[w, h];
            dig = new bool[w, h];
            for (int y = 0; y < h; y++)
            {
                for (int x = 0; x < w; x++)
                {
                    var v = new Vector2(x, y);
                    dig[x, y] = loc.doesTileHaveProperty(x, y, "Diggable", "Back") != null;
                    char c;
                    if (loc.isWaterTile(x, y) && loc.doesTileHaveProperty(x, y, "Passable", "Buildings") == null && loc.getTileIndexAt(x, y, "Buildings", null) < 0)
                        c = '~';
                    else if (!loc.isTilePassable(new Location(x, y), Game1.viewport))
                        c = '#';
                    else if (loc.objects.TryGetValue(v, out var obj))
                        c = ObjectChar(obj);
                    else if (loc.terrainFeatures.TryGetValue(v, out var tf))
                        c = FeatureChar(tf);
                    else
                        c = dig[x, y] ? ',' : '.';
                    t[x, y] = c;
                }
            }
            void Cover(Microsoft.Xna.Framework.Rectangle r, char c)
            {
                for (int y = r.Top; y < r.Bottom; y++)
                    for (int x = r.Left; x < r.Right; x++)
                        if (x >= 0 && y >= 0 && x < w && y < h && t[x, y] != '#')
                            t[x, y] = c;
            }
            foreach (var clump in loc.resourceClumps)
                Cover(new Microsoft.Xna.Framework.Rectangle((int)clump.Tile.X, (int)clump.Tile.Y, clump.width.Value, clump.height.Value), 'R');
            foreach (var ltf in loc.largeTerrainFeatures)
            {
                var box = ltf.getBoundingBox();
                Cover(new Microsoft.Xna.Framework.Rectangle(box.X / 64, box.Y / 64, Math.Max(1, (box.Width + 63) / 64), Math.Max(1, (box.Height + 63) / 64)), 'B');
            }
            foreach (var f in loc.furniture)
            {
                if (f.isPassable())
                    continue;
                var box = f.GetBoundingBox();
                Cover(new Microsoft.Xna.Framework.Rectangle(box.X / 64, box.Y / 64, Math.Max(1, box.Width / 64), Math.Max(1, box.Height / 64)), 'O');
            }
            foreach (var b in loc.buildings)
            {
                for (int y = b.tileY.Value; y < b.tileY.Value + b.tilesHigh.Value; y++)
                    for (int x = b.tileX.Value; x < b.tileX.Value + b.tilesWide.Value; x++)
                        if (x >= 0 && y >= 0 && x < w && y < h && !b.isTilePassable(new Vector2(x, y)))
                            t[x, y] = '#';
            }
            // the mailbox stands beside the house, outside its footprint, and is as solid as the house
            if (loc is Farm mailFarm)
            {
                var mail = mailFarm.GetMainMailboxPosition();
                if (mail.X >= 0 && mail.Y >= 0 && mail.X < w && mail.Y < h)
                    t[mail.X, mail.Y] = '#';
            }
            return t;
        }

        /// <summary>Tiles the watering can fills at: more than the open water, as a pond's edge tiles count too.</summary>
        private static JArray Refill(GameLocation loc, int w, int h)
        {
            var a = new JArray();
            for (int y = 0; y < h; y++)
                for (int x = 0; x < w; x++)
                    if (loc.CanRefillWateringCanOnTile(x, y))
                        a.Add(new JArray(x, y));
            return a;
        }

        /// <summary>Tiles the game takes a crab pot on (the sea is behind a shore the tile characters call a wall).</summary>
        private static JArray PotTiles(GameLocation loc, int w, int h)
        {
            var a = new JArray();
            for (int y = 0; y < h; y++)
                for (int x = 0; x < w; x++)
                    if (StardewValley.Objects.CrabPot.IsValidCrabPotLocationTile(loc, x, y))
                        a.Add(new JArray(x, y));
            return a;
        }

        /// <summary>Buildings-layer actions: (x, y, text).</summary>
        public static List<(int x, int y, string action)> Actions(GameLocation loc)
        {
            var list = new List<(int, int, string)>();
            var layer = loc.Map.GetLayer("Buildings");
            if (layer == null)
                return list;
            for (int y = 0; y < layer.LayerHeight; y++)
            {
                for (int x = 0; x < layer.LayerWidth; x++)
                {
                    if (layer.Tiles[x, y] == null)
                        continue;
                    string action = loc.doesTileHaveProperty(x, y, "Action", "Buildings");
                    if (!string.IsNullOrEmpty(action))
                        list.Add((x, y, action));
                }
            }
            return list;
        }

        /// <summary>A location's exits: warps walked onto and doors used.</summary>
        public static JArray Exits(GameLocation loc, List<(int x, int y, string action)> actions = null)
        {
            var exits = new JArray();
            foreach (var warp in loc.warps)
                exits.Add(new JObject { ["x"] = warp.X, ["y"] = warp.Y, ["to"] = warp.TargetName, ["tx"] = warp.TargetX, ["ty"] = warp.TargetY, ["door"] = false });
            foreach (var (x, y, action) in actions ?? Actions(loc))
            {
                string[] w = action.Split(' ', StringSplitOptions.RemoveEmptyEntries);
                if (w.Length >= 4 && (w[0] == "Warp" || w[0] == "LockedDoorWarp") && int.TryParse(w[1], out int tx) && int.TryParse(w[2], out int ty))
                {
                    var door = new JObject { ["x"] = x, ["y"] = y, ["to"] = w[3], ["tx"] = tx, ["ty"] = ty, ["door"] = true, ["open"] = 0, ["close"] = 2600 };
                    if (w[0] == "LockedDoorWarp" && w.Length >= 6 && int.TryParse(w[4], out int open) && int.TryParse(w[5], out int close))
                    {
                        door["open"] = open;
                        door["close"] = close;
                    }
                    // a door only friends are let through ("... LeahHouse 1000 1800 Leah 500": her cottage, Elliott's
                    // cabin, Maru's side door): no way in until the farmer is one (walks went up to it and turned back)
                    if (w[0] == "LockedDoorWarp" && w.Length >= 8 && int.TryParse(w[7], out int friends) && Game1.player.getFriendshipLevelForNPC(w[6]) < friends)
                        continue;
                    exits.Add(door);
                }
                // Caroline's sunroom, behind Pierre's shop: its door lets a friend of hers through (two hearts)
                else if (w.Length >= 1 && w[0] == "Warp_Sunroom_Door" && Game1.player.getFriendshipHeartLevelForNPC("Caroline") >= 2)
                {
                    exits.Add(new JObject { ["x"] = x, ["y"] = y, ["to"] = "Sunroom", ["tx"] = 5, ["ty"] = 13, ["door"] = true, ["open"] = 0, ["close"] = 2600 });
                }
                // the bathhouse's changing rooms: each door lets in only its own
                else if (w.Length >= 4 && (w[0] == "WarpWomensLocker" || w[0] == "WarpMensLocker") && int.TryParse(w[1], out int lx) && int.TryParse(w[2], out int ly))
                {
                    if ((w[0] == "WarpMensLocker") == Game1.player.IsMale)
                        exits.Add(new JObject { ["x"] = x, ["y"] = y, ["to"] = w[3], ["tx"] = lx, ["ty"] = ly, ["door"] = true, ["open"] = 0, ["close"] = 2600 });
                }
                else if (w.Length >= 1 && w[0] == "WarpCommunityCenter")
                {
                    exits.Add(new JObject { ["x"] = x, ["y"] = y, ["to"] = "CommunityCenter", ["tx"] = 32, ["ty"] = 23, ["door"] = true, ["open"] = 0, ["close"] = 2600 });
                }
            }
            // the minecarts (running once the Boiler Room is restored): a cart is a way to every other stop of its
            // network, taken by a click on it and an answer (the stop's id). The Mines' cart is an action tile; the
            // Bus Stop's, the town's and the quarry's are known to the game by their tiles (958, 1080, 1081).
            var carts = new List<(int x, int y, string network, string here)>();
            foreach (var (x, y, action) in actions ?? Actions(loc))
            {
                string[] w = action.Split(' ', StringSplitOptions.RemoveEmptyEntries);
                if (w.Length >= 1 && w[0] == "MinecartTransport" && carts.Count == 0)
                    carts.Add((x, y, w.Length >= 2 ? w[1] : "Default", w.Length >= 3 ? w[2] : null));
            }
            string stop = loc.Name switch { "BusStop" => "Bus", "Town" => "Town", "Mountain" => "Quarry", _ => null };
            var buildings = loc.Map?.GetLayer("Buildings");
            for (int y = 0; stop != null && buildings != null && y < buildings.LayerHeight && carts.Count == 0; y++)
                for (int x = 0; x < buildings.LayerWidth && carts.Count == 0; x++)
                    if (loc.getTileIndexAt(x, y, "Buildings", null) is 958 or 1080 or 1081)
                        carts.Add((x, y, "Default", stop));
            // (the quarry's stop is cut off from the mountain until its bridge is mended: a way "to the Mountain"
            // that ends on the wrong side of the gap is no way)
            bool quarry = Game1.MasterPlayer.mailReceived.Contains("ccCraftsRoom");
            foreach (var (x, y, network, here) in carts)
            {
                if (!DataLoader.Minecarts(Game1.content).TryGetValue(network, out var net) || net.Destinations == null || !GameStateQuery.CheckConditions(net.UnlockCondition, loc))
                    continue;
                foreach (var dest in net.Destinations)
                {
                    if (dest.Id == here || string.IsNullOrWhiteSpace(dest.TargetLocation) || dest.Price > 0 || !GameStateQuery.CheckConditions(dest.Condition, loc))
                        continue;
                    if ((dest.Id == "Quarry" || here == "Quarry") && !quarry)
                        continue;
                    exits.Add(new JObject { ["x"] = x, ["y"] = y, ["to"] = dest.TargetLocation, ["tx"] = dest.TargetTile.X, ["ty"] = dest.TargetTile.Y, ["door"] = true, ["open"] = 0, ["close"] = 2600, ["answer"] = dest.Id });
                }
            }
            foreach (var b in loc.buildings)
            {
                var inside = b.GetIndoors();
                if (inside == null || b.daysOfConstructionLeft.Value > 0)
                    continue;
                int dx = b.tileX.Value + b.humanDoor.X, dy = b.tileY.Value + b.humanDoor.Y;
                var back = inside.warps.FirstOrDefault(wp => wp.TargetName == loc.NameOrUniqueName);
                int ax = back?.X ?? 3, ay = (back?.Y ?? 11) - 1;
                exits.Add(new JObject { ["x"] = dx, ["y"] = dy, ["to"] = inside.NameOrUniqueName, ["tx"] = ax, ["ty"] = ay, ["door"] = true, ["open"] = 0, ["close"] = 2600 });
            }
            return exits;
        }

        /// <summary>Named spots the bot looks for in a location.</summary>
        public static JObject Spots(GameLocation loc, List<(int x, int y, string action)> actions)
        {
            var s = new JObject();
            void Add(string name, int x, int y) => s[name] = new JObject { ["x"] = x, ["y"] = y };
            if (loc is Farm farm)
            {
                var bin = farm.buildings.OfType<ShippingBin>().FirstOrDefault();
                if (bin != null)
                    Add("bin", bin.tileX.Value, bin.tileY.Value);
                var mail = farm.GetMainMailboxPosition();
                Add("mailbox", mail.X, mail.Y);
                var door = farm.GetMainFarmHouseEntry();
                Add("house_door", door.X, door.Y);
            }
            if (loc is FarmHouse house)
            {
                var bed = house.GetPlayerBedSpot();
                Add("bed", bed.X, bed.Y);
                var fridge = house.GetFridgePosition();
                if (fridge.HasValue)
                    Add("fridge", fridge.Value.X, fridge.Value.Y);
                var tv = house.furniture.FirstOrDefault(f => f is TV);
                if (tv != null)
                    Add("tv", (int)tv.TileLocation.X, (int)tv.TileLocation.Y);
            }
            if (loc is CommunityCenter cc)
            {
                for (int area = 0; area < 6; area++)
                {
                    if (!cc.shouldNoteAppearInArea(area))
                        continue;
                    var p = ModEntry.Instance.Helper.Reflection.GetMethod(cc, "getNotePosition").Invoke<Point>(area);
                    if (p != Point.Zero)
                        Add($"note_{area}", p.X, p.Y);
                }
            }
            foreach (var (x, y, action) in actions)
            {
                if (action.StartsWith("MineElevator") && s["elevator"] == null)
                    Add("elevator", x, y);
                if ((action == "Mine" || action.StartsWith("Mine ")) && s["ladder"] == null)
                    Add("ladder", x, y);
            }
            // the bus: its ticket machine at the Bus Stop (tile 1057 of the Buildings layer, the game's own check), and
            // the bus door in the desert
            if (loc.Name == "BusStop" || loc.Name == "Desert")
            {
                var layer = loc.Map.GetLayer("Buildings");
                for (int y = 0; layer != null && y < layer.LayerHeight && s["bus"] == null; y++)
                    for (int x = 0; x < layer.LayerWidth && s["bus"] == null; x++)
                        if (loc.getTileIndexAt(x, y, "Buildings", null) == 1057)
                            Add("bus", x, y);
            }
            if (loc.Name == "Mine" || loc is MineShaft)
            {
                var layer = loc.Map.GetLayer("Buildings");
                for (int y = 0; layer != null && y < layer.LayerHeight; y++)
                {
                    for (int x = 0; x < layer.LayerWidth; x++)
                    {
                        int index = loc.getTileIndexAt(x, y, "Buildings", null);
                        if (index == 115 && s["ladder_up"] == null)
                            Add("ladder_up", x, y);
                        if (index == 173 && loc.Name == "Mine" && s["ladder"] == null)
                            Add("ladder", x, y);
                    }
                }
            }
            return s;
        }

        public static JObject Map(string name)
        {
            var loc = Find(name);
            if (loc?.Map == null)
                return Util.Error($"no location called {name}");
            var t = Tiles(loc, out var dig);
            int w = t.GetLength(0), h = t.GetLength(1);
            var rows = new JArray();
            var digRows = new JArray();
            var sb = new StringBuilder(w);
            var db = new StringBuilder(w);
            for (int y = 0; y < h; y++)
            {
                sb.Clear();
                db.Clear();
                for (int x = 0; x < w; x++)
                {
                    sb.Append(t[x, y]);
                    db.Append(dig[x, y] ? '1' : '0');
                }
                rows.Add(sb.ToString());
                digRows.Add(db.ToString());
            }
            var actions = Actions(loc);
            var exits = Exits(loc, actions);
            return new JObject
            {
                ["name"] = loc.NameOrUniqueName,
                ["w"] = w,
                ["h"] = h,
                ["tiles"] = rows,
                ["dig"] = digRows,
                ["refill"] = Refill(loc, w, h),
                ["pots"] = PotTiles(loc, w, h),
                ["warps"] = new JArray(exits.Where(e => !(bool)e["door"])),
                ["doors"] = new JArray(exits.Where(e => (bool)e["door"])),
                ["actions"] = new JArray(actions.Select(a => new JObject { ["x"] = a.x, ["y"] = a.y, ["action"] = a.action })),
                ["spots"] = Spots(loc, actions),
            };
        }

        public static JObject Graph()
        {
            var all = new JObject();
            var seen = new HashSet<string>();
            void Visit(GameLocation loc)
            {
                if (loc?.Map == null || !seen.Add(loc.NameOrUniqueName))
                    return;
                all[loc.NameOrUniqueName] = Exits(loc);
                foreach (var b in loc.buildings)
                    Visit(b.GetIndoors());
            }
            foreach (var loc in Game1.locations)
                Visit(loc);
            return new JObject { ["locations"] = all };
        }
    }
}

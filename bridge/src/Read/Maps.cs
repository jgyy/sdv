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

        /// <summary>Where a warp to a place really leads today: a festival that runs for days beside the valley's life
        /// (the Night Market) puts its own map in the Beach's stead, as the game itself does when the farmer warps.</summary>
        private static string Today(string name)
        {
            try
            {
                foreach (string id in Game1.netWorldState.Value.ActivePassiveFestivals)
                {
                    if (Utility.TryGetPassiveFestivalData(id, out var data) && data.MapReplacements != null && Game1.season == data.Season
                        && Game1.dayOfMonth >= data.StartDay && Game1.dayOfMonth <= data.EndDay && data.MapReplacements.TryGetValue(name, out string other))
                        return other;
                }
            }
            catch (Exception) { }
            return name;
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

        /// <summary>Water to cast a line into: open water (no bridge over it, nothing built on it), or water drawn on
        /// the buildings' layer, which the game fishes in all the same (the pool in the floor of the Night Market's
        /// submarine: read as a wall, the boat had "no water to fish in").</summary>
        private static bool Water(GameLocation loc, int x, int y)
        {
            // (but not a basin that holds no fish: the town's fountain is such water, and all a line brings out of
            // it is wood and stone. Read as water with the rest, it was the nearest "deep water" in town)
            if (loc.doesTileHaveProperty(x, y, "Water", "Buildings") != null)
                return !Fishless(loc, x, y);
            return loc.isWaterTile(x, y) && loc.doesTileHaveProperty(x, y, "Passable", "Buildings") == null && loc.getTileIndexAt(x, y, "Buildings", null) < 0;
        }

        /// <summary>The volcano's lava: 'L' while it flows (the watering can cools a tile of it into ground to walk
        /// on), '.' once cooled; null for anything else.</summary>
        private static char? Lava(GameLocation loc, int x, int y)
        {
            if (!(loc is VolcanoDungeon v))
                return null;
            // (the bridge a parrot builds over the lava at the volcano's mouth: three tiles wide between its rails,
            // drawn on the buildings' layer and walked on all the same. Read as a wall, the mouth had "no way up")
            if (v.level.Value == 0 && x >= 29 && x <= 31 && y >= 34 && y <= 37 && BridgeBuilt(v))
                return '.';
            if (v.isWaterTile(x, y) && !v.CanRefillWateringCanOnTile(x, y))
                return v.IsCooledLava(x, y) ? '.' : 'L';
            return null;
        }

        private static bool BridgeBuilt(VolcanoDungeon v)
        {
            try
            {
                return ModEntry.Instance.Helper.Reflection.GetField<Netcode.NetBool>(v, "bridgeUnlocked").GetValue().Value;
            }
            catch (Exception)
            {
                return false;
            }
        }

        /// <summary>The volcano's own things on a floor: its number, its gates (shut until every switch of theirs is
        /// stepped on) and their switches.</summary>
        private static JObject Volcano(VolcanoDungeon v)
        {
            var gates = new JArray();
            var switches = new JArray();
            foreach (var gate in v.dwarfGates)
            {
                gates.Add(new JArray(gate.tilePosition.Value.X, gate.tilePosition.Value.Y, gate.opened.Value));
                foreach (var pair in gate.switches.Pairs)
                    switches.Add(new JArray(pair.Key.X, pair.Key.Y, pair.Value));
            }
            return new JObject { ["level"] = v.level.Value, ["gates"] = gates, ["switches"] = switches };
        }

        /// <summary>Is this tile in a stretch of the place's water whose own catches are no fish at all?</summary>
        private static bool Fishless(GameLocation loc, int x, int y)
        {
            try
            {
                if (!loc.TryGetFishAreaForTile(new Vector2(x, y), out string id, out _) || id == null)
                    return false;
                var own = loc.GetData()?.Fish?.Where(f => f.FishAreaId == id).ToList();
                if (own == null || own.Count == 0)
                    return false;
                bool IsFish(string item) => item != null && ItemRegistry.GetData(item)?.Category == StardewValley.Object.FishCategory;
                return !own.Any(f => IsFish(f.ItemId) || (f.RandomItemId != null && f.RandomItemId.Any(IsFish)));
            }
            catch (Exception)
            {
                return false;
            }
        }

        /// <summary>A "Passable" of F on the Back layer's own tile: the game's collision stops a farmer there though
        /// <c>isTilePassable</c> lets it by (the island's south-east, one step of shallow water short of the warp,
        /// shut until the resort is mended: walked into fifty-five times).</summary>
        private static bool BackBlocks(GameLocation loc, int x, int y)
        {
            string v = loc.doesTileHaveProperty(x, y, "Passable", "Back");
            return v != null && !v.StartsWith("T", StringComparison.OrdinalIgnoreCase);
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
                    if (Lava(loc, x, y) is char lava)
                        c = lava;
                    else if (Water(loc, x, y))
                        c = '~';
                    else if (!loc.isTilePassable(new Location(x, y), Game1.viewport) || BackBlocks(loc, x, y))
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
            Covered(loc, t);
            return t;
        }

        /// <summary>The big things laid over a place's tiles: stumps and boulders, bushes, furniture, buildings, and on
        /// the farm the mailbox.</summary>
        private static void Covered(GameLocation loc, char[,] t)
        {
            int w = t.GetLength(0), h = t.GetLength(1);
            void Cover(Microsoft.Xna.Framework.Rectangle r, char c)
            {
                for (int y = r.Top; y < r.Bottom; y++)
                    for (int x = r.Left; x < r.Right; x++)
                        if (x >= 0 && y >= 0 && x < w && y < h && t[x, y] != '#')
                            t[x, y] = c;
            }
            foreach (var clump in loc.resourceClumps)
                Cover(new Microsoft.Xna.Framework.Rectangle((int)clump.Tile.X, (int)clump.Tile.Y, clump.width.Value, clump.height.Value), 'R');
            // a bedroom's door with its owners' names ("Door Sam"): a wall to the map, open or shut, as it is to a farmer
            // who is not their friend (the bot opens it for a friend of theirs); lifted off its layer while it stands
            // open, it read as floor, and walks went in
            try
            {
                foreach (var door in loc.interiorDoors.Doors)
                {
                    var p = door.Position;
                    var layer = loc.Map.GetLayer("Buildings");
                    var tile = door.Tile ?? (layer != null && p.X >= 0 && p.Y >= 0 && p.X < w && p.Y < h ? layer.Tiles[p.X, p.Y] : null);
                    if (tile != null && tile.Properties.TryGetValue("Action", out var value) && value != null && value.ToString().StartsWith("Door ") && p.X >= 0 && p.Y >= 0 && p.X < w && p.Y < h)
                        t[p.X, p.Y] = '#';
                }
            }
            catch (Exception)
            {
                // (a door half set up: as the layers have it)
            }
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
            // the island's two turtles are walls of the game's own collision, not of the map: the first shuts the
            // south beach's ways out until the first parrot, the second the way west until the turtle's parrot is
            // paid (walked into for two days, the west's jobs planned behind it: 62 walks jammed at the same tile)
            if (loc is StardewValley.Locations.IslandSouth south)
            {
                var reflection = ModEntry.Instance.Helper.Reflection;
                void Shut(Microsoft.Xna.Framework.Rectangle px)
                {
                    for (int y = px.Top / 64; y <= (px.Bottom - 1) / 64; y++)
                        for (int x = px.Left / 64; x <= (px.Right - 1) / 64; x++)
                            if (x >= 0 && y >= 0 && x < w && y < h)
                                t[x, y] = '#';
                }
                if (reflection.GetField<bool>(south, "_exitsBlocked").GetValue())
                    Shut(reflection.GetField<Microsoft.Xna.Framework.Rectangle>(south, "turtle1Spot").GetValue());
                if (!south.westernTurtleMoved.Value)
                    Shut(reflection.GetField<Microsoft.Xna.Framework.Rectangle>(south, "turtle2Spot").GetValue());
            }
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
            // (and the actions a building brings with it, on tiles the map itself has nothing on: the lumber pile
            // beside the farmhouse, where Mr. Qi's treasure hunt ends, is the farmhouse's own tile)
            foreach (var b in loc.buildings)
            {
                for (int y = b.tileY.Value - 3; y < b.tileY.Value + b.tilesHigh.Value + 3; y++)
                {
                    for (int x = b.tileX.Value - 3; x < b.tileX.Value + b.tilesWide.Value + 3; x++)
                    {
                        if (x < 0 || y < 0 || x >= layer.LayerWidth || y >= layer.LayerHeight)
                            continue;
                        // (a building's own table of action tiles, as the game's click on a building reads it)
                        string action = b.GetData()?.GetActionAtTile(x - b.tileX.Value, y - b.tileY.Value);
                        if (!string.IsNullOrEmpty(action) && !list.Any(a => a.Item1 == x && a.Item2 == y))
                            list.Add((x, y, action));
                    }
                }
            }
            // (and the Night Market's boats, opened by their tile's index alone, as the game's own check reads it: the
            // magic boat's shop (70 of the market's sheet: summer's seeds on the second night) and the travelling
            // cart's (399))
            if (loc.Name == "BeachNightMarket")
            {
                for (int y = 0; y < layer.LayerHeight; y++)
                {
                    for (int x = 0; x < layer.LayerWidth; x++)
                    {
                        int index = loc.getTileIndexAt(x, y, "Buildings", "night market");
                        string name = index == 70 ? "MagicBoat" : index == 399 ? "NightTraveler" : null;
                        if (name != null && !list.Any(a => a.Item1 == x && a.Item2 == y))
                            list.Add((x, y, name));
                    }
                }
            }
            // (and the bedroom doors: an interior door's tile, with its "Door <name>" action, is lifted off the
            // Buildings layer while the door stands open, so the scan above never saw Sam's, Alex's or Marnie's, and
            // walks went into them: "You're not good enough friends ...")
            try
            {
                foreach (var door in loc.interiorDoors.Doors)
                {
                    var p = door.Position;
                    var tile = door.Tile ?? (p.X >= 0 && p.Y >= 0 && p.X < layer.LayerWidth && p.Y < layer.LayerHeight ? layer.Tiles[p.X, p.Y] : null);
                    if (tile != null && tile.Properties.TryGetValue("Action", out var value) && value != null && value.ToString().StartsWith("Door") && !list.Any(a => a.Item1 == p.X && a.Item2 == p.Y))
                        list.Add((p.X, p.Y, value.ToString()));
                }
            }
            catch (Exception)
            {
                // (a door half set up: left out)
            }
            return list;
        }

        private static readonly Dictionary<xTile.Map, List<(int x, int y, string to, int tx, int ty)>> touchWarps = new Dictionary<xTile.Map, List<(int, int, string, int, int)>>();

        /// <summary>The tiles of a map's ground that warp whoever walks onto them ("TouchAction MagicWarp ..." or
        /// "Warp ..."), read once for each map.</summary>
        private static List<(int x, int y, string to, int tx, int ty)> TouchWarps(GameLocation loc)
        {
            if (loc.Map == null)
                return new List<(int, int, string, int, int)>();
            if (touchWarps.TryGetValue(loc.Map, out var kept))
                return kept;
            var list = new List<(int, int, string, int, int)>();
            var back = loc.Map.GetLayer("Back");
            for (int y = 0; back != null && y < back.LayerHeight; y++)
            {
                for (int x = 0; x < back.LayerWidth; x++)
                {
                    if (back.Tiles[x, y] == null)
                        continue;
                    string touch = loc.doesTileHaveProperty(x, y, "TouchAction", "Back");
                    if (string.IsNullOrEmpty(touch))
                        continue;
                    string[] w = touch.Split(' ', StringSplitOptions.RemoveEmptyEntries);
                    if (w.Length >= 4 && (w[0] == "MagicWarp" || w[0] == "Warp") && int.TryParse(w[2], out int tx) && int.TryParse(w[3], out int ty))
                        list.Add((x, y, w[1], tx, ty));
                }
            }
            if (touchWarps.Count > 200)
                touchWarps.Clear();
            touchWarps[loc.Map] = list;
            return list;
        }

        /// <summary>A location's exits: warps walked onto and doors used.</summary>
        public static JArray Exits(GameLocation loc, List<(int x, int y, string action)> actions = null)
        {
            var exits = new JArray();
            foreach (var warp in loc.warps)
                exits.Add(new JObject { ["x"] = warp.X, ["y"] = warp.Y, ["to"] = Today(warp.TargetName), ["tx"] = warp.TargetX, ["ty"] = warp.TargetY, ["door"] = false });
            // (and the tiles that carry whoever steps on them elsewhere: the rune in the cave by the railroad, which
            // is the only way into the witch's swamp)
            foreach (var (x, y, to, tx, ty) in TouchWarps(loc))
                exits.Add(new JObject { ["x"] = x, ["y"] = y, ["to"] = to, ["tx"] = tx, ["ty"] = ty, ["door"] = false });
            // Mr. Qi's Walnut Room: its door in the island's west is a wall tile the game itself answers for (it opens
            // to whoever has found a hundred walnuts), and no map action names it
            if (loc is IslandWest && IslandWest.IsQiWalnutRoomDoorUnlocked(out _))
            {
                var walls = loc.Map.GetLayer("Buildings");
                for (int y = 0; walls != null && y < walls.LayerHeight; y++)
                    for (int x = 0; x < walls.LayerWidth; x++)
                        if (loc.getTileIndexAt(x, y, "Buildings", "untitled tile sheet") == 1470)
                            exits.Add(new JObject { ["x"] = x, ["y"] = y, ["to"] = "QiNutRoom", ["tx"] = 7, ["ty"] = 8, ["door"] = true, ["open"] = 0, ["close"] = 2600 });
            }
            foreach (var (x, y, action) in actions ?? Actions(loc))
            {
                string[] w = action.Split(' ', StringSplitOptions.RemoveEmptyEntries);
                if (w.Length >= 4 && (w[0] == "Warp" || w[0] == "LockedDoorWarp") && int.TryParse(w[1], out int tx) && int.TryParse(w[2], out int ty))
                {
                    var door = new JObject { ["x"] = x, ["y"] = y, ["to"] = w[3], ["tx"] = tx, ["ty"] = ty, ["door"] = true, ["open"] = 0, ["close"] = 2600 };
                    if (w[0] == "LockedDoorWarp" && w.Length >= 6 && int.TryParse(w[4], out int open) && int.TryParse(w[5], out int close))
                    {
                        // (the game's own rules for today, as GameLocation.lockedDoorWarp has them: Willy opens at
                        // eight once he has said so; the town's key opens every door in the valley; Pierre's is shut on
                        // Wednesdays until the community centre is mended. "Closed on Wednesdays." was read three times
                        // over by a round of deliveries that thought the shop open)
                        if (w[3] == "FishShop" && Game1.player.mailReceived.Contains("willyHours"))
                            open = 800;
                        if (Game1.player.HasTownKey && loc.InValleyContext())
                        {
                            open = 0;
                            close = 2600;
                        }
                        else if (w[3] == "SeedShop" && Game1.shortDayNameFromDayOfSeason(Game1.dayOfMonth) == "Wed" && !Utility.HasAnyPlayerSeenEvent("191393"))
                            open = close = 2600;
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
                // the cave of the masteries, in the forest's east: its door opens to a farmer with every skill at ten
                else if (w.Length >= 1 && w[0] == "MasteryRoom" && Game1.player.Level >= 25)
                {
                    exits.Add(new JObject { ["x"] = x, ["y"] = y, ["to"] = "MasteryCave", ["tx"] = 7, ["ty"] = 11, ["door"] = true, ["open"] = 0, ["close"] = 2600 });
                }
                // the back room of Willy's shop, where his boat lies: open to whoever he has written to
                else if (w.Length >= 1 && w[0] == "WarpBoatTunnel" && Game1.MasterPlayer.mailReceived.Contains("willyBackRoomInvitation"))
                {
                    exits.Add(new JObject { ["x"] = x, ["y"] = y, ["to"] = "BoatTunnel", ["tx"] = 6, ["ty"] = 12, ["door"] = true, ["open"] = 0, ["close"] = 2600 });
                }
                // the sewer's grate: a way down for whoever holds the rusty key (the first press only unlocks it)
                else if (w.Length >= 1 && w[0] == "EnterSewer" && Game1.player.hasRustyKey)
                {
                    exits.Add(new JObject { ["x"] = x, ["y"] = y, ["to"] = "Sewer", ["tx"] = 16, ["ty"] = 11, ["door"] = true, ["open"] = 0, ["close"] = 2600 });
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
                // grandpa's shrine (the game's own position for it: pressed there, or a tile to either side)
                var shrine = farm.GetGrandpaShrinePosition();
                Add("shrine", shrine.X, shrine.Y);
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
            // the island trader's counter (tile 2074 of the buildings' layer, the game's own check) and the bar of
            // the resort on the island's beach
            if (loc.Name == "IslandNorth")
            {
                var counters = loc.Map.GetLayer("Buildings");
                for (int y = 0; counters != null && y < counters.LayerHeight && s["trader"] == null; y++)
                    for (int x = 0; x < counters.LayerWidth && s["trader"] == null; x++)
                        if (loc.getTileIndexAt(x, y, "Buildings", "untitled tile sheet") == 2074)
                            Add("trader", x, y);
            }
            if (loc.Name == "IslandSouth")
                Add("bar", 14, 22);
            // the desert's three pillars: the tile between them that takes a prismatic shard for the galaxy sword
            if (loc.Name == "Desert")
            {
                var ground = loc.Map.GetLayer("Back");
                for (int y = 0; ground != null && y < ground.LayerHeight && s["pillars"] == null; y++)
                    for (int x = 0; x < ground.LayerWidth && s["pillars"] == null; x++)
                        if (loc.doesTileHaveProperty(x, y, "TouchAction", "Back") == "legendarySword")
                            Add("pillars", x, y);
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
            // the Night Market's submarine (its door on the pier: tile 653 of the market's own sheet), its travelling
            // cart (399: 877 is the gift giver's), and inside the submarine the captain's lever (217), by the game's
            // own checks
            if (loc.Name == "BeachNightMarket" || loc.Name == "Submarine")
            {
                var layer = loc.Map.GetLayer("Buildings");
                for (int y = 0; layer != null && y < layer.LayerHeight; y++)
                {
                    for (int x = 0; x < layer.LayerWidth; x++)
                    {
                        if (loc.Name == "Submarine")
                        {
                            if (s["lever"] == null && loc.getTileIndexAt(x, y, "Buildings", "submarine tiles") == 217)
                                Add("lever", x, y);
                            continue;
                        }
                        int index = loc.getTileIndexAt(x, y, "Buildings", "night market");
                        if (index == 653 && s["submarine"] == null)
                            Add("submarine", x, y);
                        if (index == 399 && s["cart"] == null)
                            Add("cart", x, y);
                    }
                }
            }
            // the old statue in the Secret Woods (tile 1140 of the Buildings layer, the game's own check): a sweet gem
            // berry held up to it is answered with a stardrop
            if (loc.Name == "Woods")
            {
                var layer = loc.Map.GetLayer("Buildings");
                for (int y = 0; layer != null && y < layer.LayerHeight && s["statue"] == null; y++)
                    for (int x = 0; x < layer.LayerWidth && s["statue"] == null; x++)
                        if (loc.getTileIndexAt(x, y, "Buildings", null) == 1140)
                            Add("statue", x, y);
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

        /// <summary>What a place's map was made of when it was last asked for: the part read off the map's own layers
        /// (water, walls, ground, where the hoe bites, where the can fills, the tiles with an action), kept until the
        /// layers or the buildings change, and the rows as they were last sent.</summary>
        private class Kept
        {
            public xTile.Map Map;
            public long Sig;
            public int Day;
            public char[,] Base;
            public string Dig, Refill, Pots, ActionsJson, Rows;
            public List<(int x, int y, string action)> Actions;
            public char[,] Last;
        }

        private static readonly Dictionary<string, Kept> kept = new Dictionary<string, Kept>();
        private static int checks;
        private static readonly HashSet<string> distrusted = new HashSet<string>();

        /// <summary>A number that changes when the map's own layers do (a tile set or taken away, a property added or
        /// removed), or the buildings standing on it: all that the kept part of a map is read from. An animated tile
        /// counts by what it is, not by the frame it shows.</summary>
        private static long LayersSig(GameLocation loc)
        {
            unchecked
            {
                long h = 1469598103934665603L;
                foreach (string name in new[] { "Back", "Buildings" })
                {
                    var layer = loc.Map.GetLayer(name);
                    if (layer == null)
                        continue;
                    int w = layer.LayerWidth, hh = layer.LayerHeight;
                    var tiles = layer.Tiles;
                    for (int y = 0; y < hh; y++)
                    {
                        for (int x = 0; x < w; x++)
                        {
                            var tile = tiles[x, y];
                            int v = tile == null ? -1 : (tile is xTile.Tiles.StaticTile ? tile.TileIndex * 8 + tile.Properties.Count : System.Runtime.CompilerServices.RuntimeHelpers.GetHashCode(tile));
                            h = (h ^ v) * 1099511628211L;
                        }
                    }
                }
                foreach (var b in loc.buildings)
                {
                    h = (h ^ b.tileX.Value) * 1099511628211L;
                    h = (h ^ b.tileY.Value) * 1099511628211L;
                    h = (h ^ (b.tilesWide.Value * 64 + b.tilesHigh.Value)) * 1099511628211L;
                    h = (h ^ (b.buildingType.Value?.GetHashCode() ?? 0)) * 1099511628211L;
                    h = (h ^ (b.daysOfConstructionLeft.Value > 0 ? 1 : 0)) * 1099511628211L;
                }
                return h;
            }
        }

        /// <summary>The part of a map read off its layers alone: water, walls and bare ground, and where the hoe bites.</summary>
        private static char[,] BaseTiles(GameLocation loc, out bool[,] dig)
        {
            int w = loc.Map.Layers[0].LayerWidth, h = loc.Map.Layers[0].LayerHeight;
            var t = new char[w, h];
            dig = new bool[w, h];
            for (int y = 0; y < h; y++)
            {
                for (int x = 0; x < w; x++)
                {
                    dig[x, y] = loc.doesTileHaveProperty(x, y, "Diggable", "Back") != null;
                    if (Lava(loc, x, y) is char lava)
                        t[x, y] = lava;
                    else if (Water(loc, x, y))
                        t[x, y] = '~';
                    else if (!loc.isTilePassable(new Location(x, y), Game1.viewport) || BackBlocks(loc, x, y))
                        t[x, y] = '#';
                    else
                        t[x, y] = dig[x, y] ? ',' : '.';
                }
            }
            return t;
        }

        /// <summary>What stands and lies on the ground, laid over the kept part: the same answer as <see cref="Tiles"/>
        /// gives, for the cost of the things there are, not of every tile of the map.</summary>
        private static char[,] Overlaid(GameLocation loc, char[,] ground)
        {
            int w = ground.GetLength(0), h = ground.GetLength(1);
            var t = (char[,])ground.Clone();
            foreach (var pair in loc.objects.Pairs)
            {
                int x = (int)pair.Key.X, y = (int)pair.Key.Y;
                if (x >= 0 && y >= 0 && x < w && y < h && t[x, y] != '~' && t[x, y] != '#')
                    t[x, y] = ObjectChar(pair.Value);
            }
            foreach (var pair in loc.terrainFeatures.Pairs)
            {
                int x = (int)pair.Key.X, y = (int)pair.Key.Y;
                // (an object on the tile has the word, as in Tiles)
                if (x >= 0 && y >= 0 && x < w && y < h && (t[x, y] == ',' || t[x, y] == '.') && !loc.objects.ContainsKey(pair.Key))
                    t[x, y] = FeatureChar(pair.Value);
            }
            Covered(loc, t);
            return t;
        }

        /// <summary>Where a map's making goes, in milliseconds since the game began: the layers' signature, the things
        /// laid over the kept ground, the rows written, the exits and spots, and the maps made.</summary>
        public static readonly double[] Ms = new double[5];

        public static JObject Map(string name)
        {
            var loc = Find(name);
            if (loc?.Map == null)
                return Util.Error($"no location called {name}");
            string key = loc.NameOrUniqueName;
            var watch = System.Diagnostics.Stopwatch.StartNew();
            long sig = LayersSig(loc);
            Ms[0] += watch.Elapsed.TotalMilliseconds;
            Ms[4]++;
            int day = Game1.Date.TotalDays;
            if (!kept.TryGetValue(key, out var k) || k.Map != loc.Map || k.Sig != sig || k.Day != day)
            {
                // (a mine floor is a new place every time it is entered: its old self is not kept)
                if (kept.Count > 40)
                    kept.Clear();
                k = new Kept { Map = loc.Map, Sig = sig, Day = day };
                k.Base = BaseTiles(loc, out var dig);
                int bw = k.Base.GetLength(0), bh = k.Base.GetLength(1);
                var digRows = new JArray();
                var db = new StringBuilder(bw);
                for (int y = 0; y < bh; y++)
                {
                    db.Clear();
                    for (int x = 0; x < bw; x++)
                        db.Append(dig[x, y] ? '1' : '0');
                    digRows.Add(db.ToString());
                }
                k.Dig = digRows.ToString(Newtonsoft.Json.Formatting.None);
                k.Refill = Refill(loc, bw, bh).ToString(Newtonsoft.Json.Formatting.None);
                k.Pots = PotTiles(loc, bw, bh).ToString(Newtonsoft.Json.Formatting.None);
                k.Actions = Actions(loc);
                k.ActionsJson = new JArray(k.Actions.Select(a => new JObject { ["x"] = a.x, ["y"] = a.y, ["action"] = a.action })).ToString(Newtonsoft.Json.Formatting.None);
                kept[key] = k;
            }
            double mark1 = watch.Elapsed.TotalMilliseconds;
            var t = Overlaid(loc, k.Base);
            Ms[1] += watch.Elapsed.TotalMilliseconds - mark1;
            int w = t.GetLength(0), h = t.GetLength(1);
            // (the first maps after the game starts are also made the long way, tile by tile, and the two compared: a
            // kept part gone stale would send the farmer walking into things, and says so here instead)
            if (checks < 60 && !distrusted.Contains(key))
            {
                checks++;
                var whole = Tiles(loc, out _);
                if (!Same(whole, t))
                {
                    // (the kept ground gone stale by a change its signature does not see: made afresh and compared
                    // again; only a place that still differs is made the long way from then on. Distrusted at the
                    // first difference, the farm's map was made tile by tile all session, sixty times in ten minutes
                    // of chores: half a second of every second the game ran)
                    k.Base = BaseTiles(loc, out _);
                    k.Rows = null;
                    t = Overlaid(loc, k.Base);
                    if (!Same(whole, t))
                    {
                        for (int y = 0; y < h; y++)
                            for (int x = 0; x < w; x++)
                                if (whole[x, y] != t[x, y])
                                {
                                    ModEntry.Log?.Log($"the kept map of {key} differs from the game at ({x}, {y}): '{t[x, y]}' kept, '{whole[x, y]}' now (water {Water(loc, x, y)}, passable {loc.isTilePassable(new Location(x, y), Game1.viewport)}, object {loc.objects.ContainsKey(new Vector2(x, y))}, buildings {loc.buildings.Count(b => b.occupiesTile(new Vector2(x, y)))}); kept maps are off for this place", StardewModdingAPI.LogLevel.Warn);
                                    x = w;
                                    y = h;
                                }
                        distrusted.Add(key);
                    }
                    else
                        ModEntry.Log?.Log($"the kept map of {key} had gone stale: made afresh", StardewModdingAPI.LogLevel.Trace);
                }
            }
            if (distrusted.Contains(key) || loc is VolcanoDungeon)
                t = Tiles(loc, out _);
            double mark2 = watch.Elapsed.TotalMilliseconds;
            if (k.Rows == null || !Same(t, k.Last))
            {
                var rows = new JArray();
                var sb = new StringBuilder(w);
                for (int y = 0; y < h; y++)
                {
                    sb.Clear();
                    for (int x = 0; x < w; x++)
                        sb.Append(t[x, y]);
                    rows.Add(sb.ToString());
                }
                k.Rows = rows.ToString(Newtonsoft.Json.Formatting.None);
                k.Last = t;
            }
            Ms[2] += watch.Elapsed.TotalMilliseconds - mark2;
            double mark3 = watch.Elapsed.TotalMilliseconds;
            var exits = Exits(loc, k.Actions);
            var spots = Spots(loc, k.Actions);
            Ms[3] += watch.Elapsed.TotalMilliseconds - mark3;
            var answer = new JObject
            {
                ["name"] = key,
                ["w"] = w,
                ["h"] = h,
                ["tiles"] = new JRaw(k.Rows),
                ["dig"] = new JRaw(k.Dig),
                ["refill"] = new JRaw(k.Refill),
                ["pots"] = new JRaw(k.Pots),
                ["warps"] = new JArray(exits.Where(e => !(bool)e["door"])),
                ["doors"] = new JArray(exits.Where(e => (bool)e["door"])),
                ["actions"] = new JRaw(k.ActionsJson),
                ["spots"] = spots,
            };
            if (loc is VolcanoDungeon volcano)
                answer["volcano"] = Volcano(volcano);
            return answer;
        }

        private static bool Same(char[,] a, char[,] b)
        {
            if (b == null || a.GetLength(0) != b.GetLength(0) || a.GetLength(1) != b.GetLength(1))
                return false;
            int w = a.GetLength(0), h = a.GetLength(1);
            for (int y = 0; y < h; y++)
                for (int x = 0; x < w; x++)
                    if (a[x, y] != b[x, y])
                        return false;
            return true;
        }

        /// <summary>The water tiles of a place that lie at least <paramref name="min"/> tiles from any land, as the
        /// game reckons it for a bobber (a rock drawn over water is water to it: the tile map alone cannot say).</summary>
        /// <summary>GET /tiles?location=X&amp;layer=Buildings&amp;index=1,2: where tiles of those sheet indexes lie (some of
        /// the game's map behaviour is keyed on the tile drawn, not on an action: the special charm's truck, the gold
        /// statue's bush).</summary>
        public static JObject Tiles(string name, string layerName, string indexes)
        {
            var loc = Find(name);
            if (loc?.map == null)
                return Util.Error($"no location called {name}");
            var wanted = new HashSet<int>(indexes.Split(',').Select(s => int.TryParse(s.Trim(), out int n) ? n : -1).Where(n => n >= 0));
            var layer = loc.map.GetLayer(string.IsNullOrEmpty(layerName) ? "Buildings" : layerName);
            if (layer == null)
                return Util.Error($"no layer {layerName} in {name}");
            var list = new JArray();
            for (int x = 0; x < layer.LayerWidth; x++)
                for (int y = 0; y < layer.LayerHeight; y++)
                {
                    var t = layer.Tiles[x, y];
                    if (t != null && wanted.Contains(t.TileIndex))
                        list.Add(new JObject { ["x"] = x, ["y"] = y, ["index"] = t.TileIndex, ["sheet"] = t.TileSheet?.Id ?? "" });
                }
            return new JObject { ["tiles"] = list };
        }

        public static JObject Shore(string name, int min)
        {
            var loc = Find(name);
            if (loc?.Map == null)
                return Util.Error($"no location called {name}");
            var layer = loc.Map.Layers[0];
            var tiles = new JArray();
            for (int y = 0; y < layer.LayerHeight; y++)
                for (int x = 0; x < layer.LayerWidth; x++)
                    if (loc.isWaterTile(x, y) && StardewValley.Tools.FishingRod.distanceToLand(x, y, loc) >= min)
                        tiles.Add(new JArray(x, y));
            return new JObject { ["status"] = "ok", ["location"] = loc.NameOrUniqueName, ["min"] = min, ["tiles"] = tiles };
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

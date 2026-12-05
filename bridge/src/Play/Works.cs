// Works: the farm's machines by the hundred. A hall of kegs or jars is walked along its lanes, and at each stop the
// farmer does what a player does there with the mouse: takes what is ready from every machine in reach (the eight
// tiles around), puts a load into each that stands empty, sets machines or seeds down on the free tiles. One request
// for a stop, not three for a machine: the clicks are the game's own (the action button on a tile, an item placed on
// one), each within reach, only sent together.
//
// GET /works reports where the machines stand: every place of the farm's with machines or room for them (the farm,
// its buildings' rooms, the farmhouse, the cellar, the greenhouse), with how many of each kind are ready, working or
// empty, and Robin's sheds.

using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.Xna.Framework;
using Newtonsoft.Json.Linq;
using StardewModdingAPI;
using StardewValley;
using StardewValley.Objects;
using SObject = StardewValley.Object;

namespace SdvBotBridge
{
    internal static class Works
    {
        private static Farmer P => Game1.player;

        /// <summary>Is this a machine the works tend: a big craftable with the game's machine data (a cask keeps its
        /// own rules and is left alone).</summary>
        internal static bool Machine(SObject o)
        {
            return o != null && o.bigCraftable.Value && !(o is Cask) && !(o is Chest) && o.GetMachineData() != null;
        }

        /// <summary>The tiles around the farmer, nearest rows first.</summary>
        internal static IEnumerable<Vector2> Around()
        {
            var at = P.TilePoint;
            for (int dy = -1; dy <= 1; dy++)
                for (int dx = -1; dx <= 1; dx++)
                    if (dx != 0 || dy != 0)
                        yield return new Vector2(at.X + dx, at.Y + dy);
        }

        /// <summary>A slot holding nothing that a machine would take for a load: a tool, or an empty one.</summary>
        private static int FreeHand()
        {
            int empty = -1;
            for (int i = 0; i < P.Items.Count && i < P.MaxItems; i++)
            {
                if (P.Items[i] is Tool)
                    return i;
                if (P.Items[i] == null && empty < 0)
                    empty = i;
            }
            return empty;
        }

        /// <summary>The first slot holding this item (the plainest of it first: what a machine makes of a gold-starred
        /// fruit is what it makes of a plain one).</summary>
        internal static int SlotOf(string id)
        {
            int best = -1;
            for (int i = 0; i < P.Items.Count && i < P.MaxItems; i++)
            {
                var item = P.Items[i];
                if (item != null && item.QualifiedItemId == id && (best < 0 || item.Quality < P.Items[best].Quality))
                    best = i;
            }
            return best;
        }

        /// <summary>Tend every machine in reach: what is ready is taken (while the pack has room for it), and each
        /// machine standing empty is given a load of the first thing carried that the bot names for its kind
        /// ("feeds": {"Keg": ["(O)454"], ...}).</summary>
        public static JObject Tend(JObject body)
        {
            if (Actions.Busy() is JObject busy)
                return busy;
            var loc = Game1.currentLocation;
            var feeds = body["feeds"] as JObject ?? new JObject();
            int was = P.CurrentToolIndex;
            int taken = 0, loaded = 0, full = 0, seen = 0;
            P.controller = null;
            P.Halt();
            foreach (var v in Around())
            {
                if (!loc.objects.TryGetValue(v, out var o) || !Machine(o))
                    continue;
                seen++;
                if (o.readyForHarvest.Value && o.heldObject.Value != null)
                {
                    if (!P.couldInventoryAcceptThisItem(o.heldObject.Value))
                    {
                        full++;
                        continue;
                    }
                    int hand = FreeHand();
                    if (hand >= 0)
                        P.CurrentToolIndex = hand;
                    var held = o.heldObject.Value;
                    Game1.tryToCheckAt(v, P);
                    if (o.heldObject.Value != held || !o.readyForHarvest.Value)
                        taken++;
                }
                if (o.heldObject.Value != null || o.readyForHarvest.Value || o.MinutesUntilReady > 0)
                    continue;
                foreach (var id in (feeds[o.Name] as JArray ?? new JArray()).Select(t => (string)t))
                {
                    int slot = SlotOf(id);
                    if (slot < 0)
                        continue;
                    P.CurrentToolIndex = slot;
                    Game1.tryToCheckAt(v, P);
                    if (o.heldObject.Value != null || o.MinutesUntilReady > 0)
                    {
                        loaded++;
                        break;
                    }
                }
            }
            int free = FreeHand();
            P.CurrentToolIndex = was >= 0 && was < P.Items.Count && !(P.Items[was] is SObject) ? was : free >= 0 ? free : was;
            return new JObject { ["status"] = "ok", ["seen"] = seen, ["taken"] = taken, ["loaded"] = loaded, ["full"] = full };
        }

        /// <summary>Set the carried thing of this id down on each of the tiles given that is in reach, as a player
        /// placing one after another does: machines on a hall's floor, seeds in tilled ground.</summary>
        public static JObject SetDown(JObject body)
        {
            if (Actions.Busy() is JObject busy)
                return busy;
            string id = Util.Str(body, "id");
            var loc = Game1.currentLocation;
            int placed = 0;
            var refused = new JArray();
            P.controller = null;
            P.Halt();
            foreach (var t in body["tiles"] as JArray ?? new JArray())
            {
                int x = (int)t[0], y = (int)t[1];
                int slot = SlotOf(id);
                if (slot < 0)
                    break;
                if (Math.Abs(x - P.TilePoint.X) > 1 || Math.Abs(y - P.TilePoint.Y) > 1)
                {
                    refused.Add(new JArray(x, y));
                    continue;
                }
                P.CurrentToolIndex = slot;
                if (P.ActiveObject == null)
                    break;
                if (Utility.tryToPlaceItem(loc, P.ActiveObject, x * 64 + 32, y * 64 + 32))
                    placed++;
                else
                    refused.Add(new JArray(x, y));
            }
            int free = FreeHand();
            if (free >= 0)
                P.CurrentToolIndex = free;
            return new JObject { ["status"] = "ok", ["placed"] = placed, ["refused"] = refused, ["left"] = P.Items.CountId(id) };
        }

        /// <summary>Till with a hoe charged to `power` (an iridium hoe's fourth power breaks six tiles by three ahead of
        /// the farmer), as a player who held the button down lets it go. The game charges a held tool only while it sees
        /// the button down, which no request can hold: the bot stands the charging time out first (six tenths of a second
        /// a power), then the swing is begun here at that power and let go at once.</summary>
        public static JObject Till(JObject body)
        {
            if (Actions.Busy() is JObject busy)
                return busy;
            if (!Actions.Select(Util.Int(body, "slot", -1)) || !(P.CurrentTool is StardewValley.Tools.Hoe hoe))
                return Util.Error("no hoe in that slot");
            var target = new Point(Util.Int(body, "x"), Util.Int(body, "y"));
            if (Util.Distance(P.TilePoint, target) != 1)
                return Util.Error($"({target.X}, {target.Y}) is not beside the farmer");
            P.controller = null;
            P.Halt();
            P.faceDirection(Util.Facing(P.TilePoint, target));
            P.lastClick = new Vector2(target.X * 64 + 32, target.Y * 64 + 32);
            Game1.wasMouseVisibleThisFrame = false;
            int power = Math.Clamp(Util.Int(body, "power", 0), 0, hoe.UpgradeLevel);
            P.BeginUsingTool();
            P.toolPower.Value = power;
            P.EndUsingTool();
            return Util.Ok($"at power {power}");
        }

        /// <summary>One place's machines by kind: how many stand there, are ready, stand empty, and the minutes until
        /// the next is ready.</summary>
        private static JObject Count(GameLocation loc)
        {
            var kinds = new Dictionary<string, int[]>();
            foreach (var pair in loc.objects.Pairs)
            {
                var o = pair.Value;
                if (!Machine(o))
                    continue;
                if (!kinds.TryGetValue(o.Name, out var n))
                    kinds[o.Name] = n = new[] { 0, 0, 0, int.MaxValue };
                n[0]++;
                bool ready = o.readyForHarvest.Value && o.heldObject.Value != null;
                if (ready)
                    n[1]++;
                else if (o.heldObject.Value == null && o.MinutesUntilReady <= 0)
                    n[2]++;
                else if (o.MinutesUntilReady > 0)
                    n[3] = Math.Min(n[3], o.MinutesUntilReady);
            }
            var machines = new JObject();
            foreach (var kv in kinds)
                machines[kv.Key] = new JObject { ["n"] = kv.Value[0], ["ready"] = kv.Value[1], ["empty"] = kv.Value[2], ["soonest"] = kv.Value[3] == int.MaxValue ? -1 : kv.Value[3] };
            return machines;
        }

        /// <summary>GET /works: the farm's places for machines.</summary>
        public static JObject Report()
        {
            if (!Context.IsWorldReady)
                return Util.Error("no save is loaded");
            var halls = new JArray();
            void Look(GameLocation loc, string building, int x, int y, int days)
            {
                if (loc == null)
                    return;
                halls.Add(new JObject
                {
                    ["location"] = loc.NameOrUniqueName,
                    ["building"] = building,
                    ["x"] = x,
                    ["y"] = y,
                    ["days"] = days,
                    ["machines"] = Count(loc),
                    ["things"] = loc.objects.Count(),
                });
            }
            var farm = Game1.getFarm();
            Look(farm, "", 0, 0, 0);
            foreach (var b in farm.buildings)
            {
                int days = Math.Max(b.daysOfConstructionLeft.Value, 0) + Math.Max(b.daysUntilUpgrade.Value, 0);
                string type = b.buildingType.Value ?? "";
                if (type.EndsWith("Shed"))
                    Look(b.GetIndoors(), type, b.tileX.Value, b.tileY.Value, days);
            }
            Look(Game1.getLocationFromName("Cellar"), "", 0, 0, 0);
            Look(Game1.getLocationFromName("Greenhouse"), "", 0, 0, 0);
            bool robin = P.daysUntilHouseUpgrade.Value >= 0 || farm.buildings.Any(b => b.daysOfConstructionLeft.Value > 0 || b.daysUntilUpgrade.Value > 0);
            // the crops standing and those ripe, where the farmer grows them; and what lies on the farm to be picked up
            var crops = new JObject();
            var ripe = new JObject();
            foreach (var loc in new[] { farm, Game1.getLocationFromName("Greenhouse"), Game1.getLocationFromName("IslandWest") })
            {
                if (loc == null)
                    continue;
                int standing = 0, ready = 0;
                foreach (var feature in loc.terrainFeatures.Values)
                {
                    if (feature is StardewValley.TerrainFeatures.HoeDirt dirt && dirt.crop != null && !dirt.crop.dead.Value)
                    {
                        standing++;
                        if (dirt.readyForHarvest())
                            ready++;
                    }
                }
                crops[loc.NameOrUniqueName] = standing;
                ripe[loc.NameOrUniqueName] = ready;
            }
            int forage = farm.objects.Values.Count(o => o.IsSpawnedObject);
            return new JObject { ["halls"] = halls, ["robin_busy"] = robin, ["crops"] = crops, ["ripe"] = ripe, ["forage"] = forage };
        }
    }
}

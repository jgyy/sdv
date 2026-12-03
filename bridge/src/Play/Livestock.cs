// Farm animals: Robin builds the coop and barn (as her building menu does), Marnie sells the animals, and the bot tends
// them: the animal door, the feed trough. Petting, eggs and milk are the ordinary action and tool buttons.

using System.Linq;
using Microsoft.Xna.Framework;
using Newtonsoft.Json.Linq;
using StardewValley;
using StardewValley.Characters;
using StardewValley.Buildings;

namespace SdvBotBridge
{
    internal static class Livestock
    {
        private static Farmer P => Game1.player;

        /// <summary>The farm's animal buildings and animals.</summary>
        public static JObject State()
        {
            var farm = Game1.getFarm();
            var buildings = new JArray(farm.buildings.Where(b => b.GetData()?.ValidOccupantTypes?.Count > 0).Select(b =>
            {
                var house = b.GetIndoors() as AnimalHouse;
                return new JObject
                {
                    ["type"] = b.buildingType.Value,
                    ["location"] = house?.NameOrUniqueName ?? "",
                    ["days_left"] = System.Math.Max(b.daysOfConstructionLeft.Value, 0),
                    ["x"] = b.tileX.Value,
                    ["y"] = b.tileY.Value,
                    ["door_open"] = b.animalDoorOpen.Value,
                    ["animals"] = house?.animalsThatLiveHere.Count ?? 0,
                    ["capacity"] = house?.animalLimit.Value ?? 0,
                    ["blocked"] = house != null && b.daysOfConstructionLeft.Value <= 0 && Blocker(farm, b) != null,
                };
            }));
            var animals = new JArray(farm.getAllFarmAnimals().Select(a => new JObject
            {
                ["type"] = a.type.Value,
                ["location"] = a.currentLocation?.NameOrUniqueName ?? "",
                ["x"] = a.TilePoint.X,
                ["y"] = a.TilePoint.Y,
                ["petted"] = a.wasPet.Value,
                ["fullness"] = a.fullness.Value,
                ["happiness"] = a.happiness.Value,
                ["friendship"] = a.friendshipTowardFarmer.Value,
                ["adult"] = a.isAdult(),
                ["produce"] = !string.IsNullOrEmpty(a.currentProduce.Value),
            }));
            // the stable: days of building left (0: standing), or none
            var stable = farm.buildings.FirstOrDefault(b => b.buildingType.Value == "Stable");
            // (and the Junimo huts, with what their Junimos have brought in)
            var huts = new JArray(farm.buildings.OfType<StardewValley.Buildings.JunimoHut>().Select(h => new JObject
            {
                ["x"] = h.tileX.Value,
                ["y"] = h.tileY.Value,
                ["items"] = h.GetOutputChest()?.Items.Count(i => i != null) ?? 0,
            }));
            // (and the fish ponds: their fish, how many, and what is ready to be taken out)
            var ponds = new JArray(farm.buildings.OfType<StardewValley.Buildings.FishPond>().Select(f => new JObject
            {
                ["x"] = f.tileX.Value,
                ["y"] = f.tileY.Value,
                ["days_left"] = System.Math.Max(f.daysOfConstructionLeft.Value, 0),
                ["fish"] = string.IsNullOrEmpty(f.fishType.Value) ? "" : "(O)" + f.fishType.Value,
                ["population"] = f.currentOccupants.Value,
                ["room"] = f.maxOccupants.Value,
                ["output"] = f.output.Value?.QualifiedItemId ?? "",
            }));
            return new JObject { ["buildings"] = buildings, ["animals"] = animals, ["hay"] = farm.piecesOfHay.Value, ["hay_room"] = farm.GetHayCapacity(), ["stable"] = stable == null ? null : System.Math.Max(stable.daysOfConstructionLeft.Value, 0), ["huts"] = huts, ["ponds"] = ponds };
        }

        /// <summary>The building standing on another's doorstep, if one does.</summary>
        private static Building Blocker(Farm farm, Building b)
        {
            var at = new Vector2(b.tileX.Value + b.humanDoor.X, b.tileY.Value + b.humanDoor.Y + 1);
            var other = farm.getBuildingAt(at);
            return other == b ? null : other;
        }

        /// <summary>Pet the animal at (or next to) a tile within the farmer's reach, as a click on it does. A click's
        /// tile misses the small coop animals whenever they stand between tiles; the animal itself does not.</summary>
        public static JObject Pet(JObject body)
        {
            var p = Game1.player;
            var loc = Game1.currentLocation;
            var at = new Point(Util.Int(body, "x"), Util.Int(body, "y"));
            var animal = loc?.animals.Values
                .Where(a => !a.wasPet.Value && Util.Distance(a.TilePoint, at) <= 1 && Util.Distance(a.TilePoint, p.TilePoint) <= 2)
                .OrderBy(a => Util.Distance(a.TilePoint, at))
                .FirstOrDefault();
            if (animal == null)
                return Util.Error($"no animal to pet at ({at.X}, {at.Y})");
            p.faceDirection(Util.Facing(p.TilePoint, animal.TilePoint));
            animal.pet(p);
            return new JObject { ["status"] = "ok", ["petted"] = animal.wasPet.Value, ["name"] = animal.displayName };
        }

        /// <summary>The farmer's horse wherever it is (one from a stable, not yet named, counts too).</summary>
        public static Horse FindHorse()
        {
            var p = Game1.player;
            if (p.mount != null)
                return p.mount;
            bool mine(Character c) => c is Horse h && (h.ownerId.Value == p.UniqueMultiplayerID || h.ownerId.Value == 0) && h.rider == null;
            // where it usually is: by the farmer, or at its stable; anywhere else is looked for once in a while
            foreach (var loc in new[] { Game1.currentLocation, Game1.getFarm() })
            {
                var here = loc?.characters.FirstOrDefault(mine);
                if (here != null)
                    return (Horse)here;
            }
            if (Game1.ticks - searchedAt < 120)
                return lastFound?.currentLocation != null ? lastFound : null;
            searchedAt = Game1.ticks;
            Horse found = null;
            Utility.ForEachLocation(loc =>
            {
                foreach (var c in loc.characters)
                {
                    if (c is Horse h && (h.ownerId.Value == p.UniqueMultiplayerID || h.ownerId.Value == 0) && h.rider == null)
                    {
                        found = h;
                        return false;
                    }
                }
                return true;
            }, true, false);
            lastFound = found;
            return found;
        }

        private static int searchedAt = -1000;
        private static Horse lastFound;

        public static JObject HorseInfo()
        {
            var h = FindHorse();
            if (h == null)
                return null;
            return new JObject
            {
                ["location"] = h.currentLocation?.NameOrUniqueName ?? "",
                ["x"] = h.TilePoint.X,
                ["y"] = h.TilePoint.Y,
                ["named"] = !string.IsNullOrEmpty(h.Name),
            };
        }

        /// <summary>Get on the horse standing next to the farmer, as a click on it does (an unnamed one asks for a
        /// name first).</summary>
        public static JObject Mount()
        {
            var p = Game1.player;
            if (p.mount != null)
                return Util.Error("already riding");
            var h = FindHorse();
            if (h == null || h.currentLocation != Game1.currentLocation)
                return Util.Error("no horse here");
            if (Util.Distance(h.TilePoint, p.TilePoint) > 2)
                return Util.Error($"the horse is at ({h.TilePoint.X}, {h.TilePoint.Y}), out of reach");
            p.controller = null;
            p.Halt();
            bool did = h.checkAction(p, Game1.currentLocation);
            return new JObject { ["status"] = "ok", ["did"] = did, ["riding"] = p.mount != null };
        }

        public static JObject Dismount()
        {
            var p = Game1.player;
            if (p.mount == null)
                return Util.Error("not riding");
            p.controller = null;
            p.Halt();
            p.mount.dismount();
            return Util.Ok();
        }

        /// <summary>Have Robin move the building that stands on another's doorstep (moving costs nothing).</summary>
        public static JObject Move()
        {
            if (Game1.currentLocation?.NameOrUniqueName != "ScienceHouse")
                return Util.Error("building moves are ordered at Robin's");
            var farm = Game1.getFarm();
            var blocker = farm.buildings.Select(b => b.GetIndoors() is AnimalHouse ? Blocker(farm, b) : null).FirstOrDefault(b => b != null);
            if (blocker == null)
                return Util.Error("no doorstep is blocked");
            foreach (var site in Sites(farm))
            {
                if (!Roomy(farm, site, blocker.tilesWide.Value, blocker.tilesHigh.Value, blocker))
                    continue;
                blocker.tileX.Value = site.X;
                blocker.tileY.Value = site.Y;
                for (int y = site.Y; y < site.Y + blocker.tilesHigh.Value; y++)
                    for (int x = site.X; x < site.X + blocker.tilesWide.Value; x++)
                        farm.terrainFeatures.Remove(new Vector2(x, y));
                farm.OnBuildingMoved(blocker);
                return new JObject { ["status"] = "ok", ["x"] = site.X, ["y"] = site.Y };
            }
            return Util.Error("no room on the farm to move it to");
        }

        /// <summary>Tiles to try, nearest the farmhouse door first.</summary>
        private static System.Collections.Generic.IEnumerable<Point> Sites(Farm farm)
        {
            var door = farm.GetMainFarmHouseEntry();
            var map = farm.Map.Layers[0];
            return Enumerable.Range(1, map.LayerWidth - 2)
                .SelectMany(x => Enumerable.Range(1, map.LayerHeight - 2).Select(y => new Point(x, y)))
                .OrderBy(p => (p.X - door.X) * (p.X - door.X) + (p.Y - door.Y - 8) * (p.Y - door.Y - 8));
        }

        /// <summary>Order a building from Robin, as her menu does: pay, hand over the materials, mark the site.</summary>
        public static JObject Build(JObject body)
        {
            string type = Util.Str(body, "building");
            if (!DataLoader.Buildings(Game1.content).TryGetValue(type, out var data))
                return Util.Error($"no building called {type}");
            // (the Wizard's own: ordered from the book in his tower by whoever brought him the magic ink, and raised
            // at once, as his menu does it)
            bool wizard = data.Builder == "Wizard";
            if (Game1.currentLocation?.NameOrUniqueName != (wizard ? "WizardHouse" : "ScienceHouse"))
                return Util.Error(wizard ? "the Wizard's buildings are ordered in his tower" : "building is ordered at Robin's");
            if (wizard && !P.hasMagicInk && !P.mailReceived.Contains("hasPickedUpMagicInk"))
                return Util.Error("the Wizard builds for the magic ink only");
            if (!string.IsNullOrEmpty(data.BuildCondition) && !GameStateQuery.CheckConditions(data.BuildCondition, Game1.getFarm(), P))
                return Util.Error($"not to be built yet ({data.BuildCondition})");
            var farm = Game1.getFarm();
            if (!wizard && (P.daysUntilHouseUpgrade.Value >= 0 || farm.buildings.Any(b => b.daysOfConstructionLeft.Value > 0 || b.daysUntilUpgrade.Value > 0)))
                return Util.Error("Robin is busy");
            if (P.Money < data.BuildCost)
                return Util.Error("not enough money");
            var materials = data.BuildMaterials;
            if (materials != null && materials.Any(m => P.Items.CountId(m.ItemId) < m.Amount))
                return Util.Error("not enough materials");
            // a site chosen by the bot, for a building with no door (a Junimo hut set in the field, among the crops it
            // is to reap): its own tiles clear, empty tilled soil and grass taken up
            if (body["x"] != null && body["y"] != null)
            {
                var at = new Point(Util.Int(body, "x"), Util.Int(body, "y"));
                string why = Bare(farm, at, data.Size.X, data.Size.Y);
                if (why != null)
                    return Util.Error($"the site at {at.X},{at.Y} is not clear: {why}");
                for (int y = at.Y; y < at.Y + data.Size.Y; y++)
                    for (int x = at.X; x < at.X + data.Size.X; x++)
                        farm.terrainFeatures.Remove(new Vector2(x, y));
                if (!farm.buildStructure(type, new Vector2(at.X, at.Y), P, out var placed, magicalConstruction: wizard, skipSafetyChecks: true))
                    return Util.Error($"the game would not build at {at.X},{at.Y}");
                placed.daysOfConstructionLeft.Value = data.BuildDays;
                if (data.BuildDays > 0)
                    Game1.netWorldState.Value.MarkUnderConstruction(wizard ? "Wizard" : "Robin", placed);
                P.Money -= data.BuildCost;
                foreach (var m in materials ?? new())
                    P.Items.ReduceId(m.ItemId, m.Amount);
                return new JObject { ["status"] = "ok", ["x"] = at.X, ["y"] = at.Y };
            }
            // the first free site, nearest the farmhouse first, with its doorstep clear
            int roomy = 0;
            foreach (var site in Sites(farm))
            {
                if (!Roomy(farm, site, data.Size.X, data.Size.Y, null))
                    continue;
                roomy++;
                if (!farm.buildStructure(type, new Vector2(site.X, site.Y), P, out var built, magicalConstruction: wizard, skipSafetyChecks: true))
                    continue;
                for (int y = site.Y; y < site.Y + data.Size.Y; y++)
                    for (int x = site.X; x < site.X + data.Size.X; x++)
                        farm.terrainFeatures.Remove(new Vector2(x, y));
                built.daysOfConstructionLeft.Value = data.BuildDays;
                if (data.BuildDays > 0)
                    Game1.netWorldState.Value.MarkUnderConstruction(wizard ? "Wizard" : "Robin", built);
                P.Money -= data.BuildCost;
                foreach (var m in materials ?? new())
                    P.Items.ReduceId(m.ItemId, m.Amount);
                return new JObject { ["status"] = "ok", ["x"] = site.X, ["y"] = site.Y };
            }
            return Util.Error($"no room on the farm for it ({roomy} sites refused)");
        }

        /// <summary>
        /// Clear, buildable ground under the footprint and the row in front of it (the doors). (The game's own check
        /// answers for the location the farmer stands in, which is Robin's house here, so it is not used.)
        /// </summary>
        private static bool Roomy(Farm farm, Point at, int w, int h, Building moving)
        {
            // no building's doorstep (the rows in front of it) is built over, and a doorstep two deep is left
            if (farm.buildings.Any(b => b != moving && at.X < b.tileX.Value + b.tilesWide.Value + 1 && at.X + w + 1 > b.tileX.Value
                && at.Y < b.tileY.Value + b.tilesHigh.Value + 2 && at.Y + h + 2 > b.tileY.Value))
                return false;
            for (int y = at.Y; y <= at.Y + h; y++)
            {
                for (int x = at.X; x < at.X + w; x++)
                {
                    var v = new Vector2(x, y);
                    if (!farm.isTileOnMap(v) || farm.isWaterTile(x, y) || farm.objects.ContainsKey(v) || (farm.getBuildingAt(v) != null && farm.getBuildingAt(v) != moving)
                        || (farm.terrainFeatures.TryGetValue(v, out var f) && f is not StardewValley.TerrainFeatures.Grass)
                        || farm.getLargeTerrainFeatureAt(x, y) != null || farm.resourceClumps.Any(c => c.occupiesTile(x, y))
                        || farm.getTileIndexAt(x, y, "Buildings", null) >= 0
                        || (farm.doesTileHaveProperty(x, y, "Diggable", "Back") == null && farm.doesTileHaveProperty(x, y, "Buildable", "Back") == null))
                        return false;
                }
            }
            return true;
        }

        /// <summary>Why a footprint is not clear for a doorless building (null: it is): nothing on it but grass or tilled
        /// soil with no crop, no building or its doorstep, buildable ground.</summary>
        private static string Bare(Farm farm, Point at, int w, int h)
        {
            if (farm.buildings.Any(b => at.X < b.tileX.Value + b.tilesWide.Value && at.X + w > b.tileX.Value && at.Y < b.tileY.Value + b.tilesHigh.Value + 1 && at.Y + h > b.tileY.Value))
                return "a building or its doorstep";
            for (int y = at.Y; y < at.Y + h; y++)
            {
                for (int x = at.X; x < at.X + w; x++)
                {
                    var v = new Vector2(x, y);
                    if (!farm.isTileOnMap(v) || farm.isWaterTile(x, y) || farm.getTileIndexAt(x, y, "Buildings", null) >= 0)
                        return $"ground ({x},{y})";
                    if (farm.objects.TryGetValue(v, out var o))
                        return $"{o.Name} ({x},{y})";
                    if (farm.terrainFeatures.TryGetValue(v, out var f) && !(f is StardewValley.TerrainFeatures.Grass) && !(f is StardewValley.TerrainFeatures.HoeDirt d && d.crop == null))
                        return $"{f.GetType().Name} ({x},{y})";
                    if (farm.getLargeTerrainFeatureAt(x, y) != null || farm.resourceClumps.Any(c => c.occupiesTile(x, y)))
                        return $"a bush or a clump ({x},{y})";
                    if (farm.doesTileHaveProperty(x, y, "Diggable", "Back") == null && farm.doesTileHaveProperty(x, y, "Buildable", "Back") == null)
                        return $"unbuildable ({x},{y})";
                }
            }
            return null;
        }

        /// <summary>Have Robin enlarge a coop or barn, as her menu does: pay, hand over the materials, mark it.</summary>
        public static JObject Upgrade(JObject body)
        {
            string type = Util.Str(body, "building");
            if (Game1.currentLocation?.NameOrUniqueName != "ScienceHouse")
                return Util.Error("upgrades are ordered at Robin's");
            if (!DataLoader.Buildings(Game1.content).TryGetValue(type, out var data) || string.IsNullOrEmpty(data.BuildingToUpgrade))
                return Util.Error($"nothing upgrades to {type}");
            var farm = Game1.getFarm();
            if (P.daysUntilHouseUpgrade.Value >= 0 || farm.buildings.Any(b => b.daysOfConstructionLeft.Value > 0 || b.daysUntilUpgrade.Value > 0))
                return Util.Error("Robin is busy");
            var old = farm.buildings.FirstOrDefault(b => b.buildingType.Value == data.BuildingToUpgrade);
            if (old == null)
                return Util.Error($"no {data.BuildingToUpgrade} to upgrade");
            if (P.Money < data.BuildCost)
                return Util.Error("not enough money");
            var materials = data.BuildMaterials;
            if (materials != null && materials.Any(m => P.Items.CountId(m.ItemId) < m.Amount))
                return Util.Error("not enough materials");
            old.upgradeName.Value = type;
            old.daysUntilUpgrade.Value = System.Math.Max(data.BuildDays, 1);
            Game1.netWorldState.Value.MarkUnderConstruction("Robin", old);
            P.Money -= data.BuildCost;
            foreach (var m in materials ?? new())
                P.Items.ReduceId(m.ItemId, m.Amount);
            return Util.Ok();
        }

        /// <summary>Is a building of this type, or an enlargement of it?</summary>
        private static bool AtLeast(string type, string needed)
        {
            int Tier(string t) => t.StartsWith("Deluxe ") ? 3 : t.StartsWith("Big ") ? 2 : 1;
            string Family(string t) => t.Replace("Deluxe ", "").Replace("Big ", "");
            return Family(type) == Family(needed) && Tier(type) >= Tier(needed);
        }

        /// <summary>Buy an animal from Marnie into the first building of the right kind with room.</summary>
        public static JObject Buy(JObject body)
        {
            string type = Util.Str(body, "type");
            if (Game1.currentLocation?.NameOrUniqueName != "AnimalShop")
                return Util.Error("animals are bought at Marnie's");
            if (!DataLoader.FarmAnimals(Game1.content).TryGetValue(type, out var data))
                return Util.Error($"no animal called {type}");
            int price = data.PurchasePrice * 2;
            if (P.Money < price)
                return Util.Error("not enough money");
            var home = Game1.getFarm().buildings.FirstOrDefault(b => b.daysOfConstructionLeft.Value <= 0
                && b.GetData()?.ValidOccupantTypes?.Contains(data.House) == true
                && (string.IsNullOrEmpty(data.RequiredBuilding) || AtLeast(b.buildingType.Value, data.RequiredBuilding))
                && b.GetIndoors() is AnimalHouse h && !h.isFull());
            if (home == null)
                return Util.Error("no building with room for it");
            var animal = new FarmAnimal(type, Game1.Multiplayer.getNewID(), P.UniqueMultiplayerID);
            animal.Name = animal.displayName = Names.Pick();
            ((AnimalHouse)home.GetIndoors()).adoptAnimal(animal);
            P.Money -= price;
            return Util.Ok($"bought {type} {animal.Name}");
        }

        /// <summary>Open the animal doors (they graze outside and come home by themselves).</summary>
        public static JObject OpenDoors()
        {
            if (Game1.currentLocation is not Farm farm)
                return Util.Error("the doors are on the farm");
            int opened = 0;
            foreach (var b in farm.buildings)
            {
                if (b.daysOfConstructionLeft.Value <= 0 && b.GetData()?.ValidOccupantTypes?.Count > 0 && !b.animalDoorOpen.Value)
                {
                    b.ToggleAnimalDoor(P);
                    opened++;
                }
            }
            return new JObject { ["status"] = "ok", ["opened"] = opened };
        }

        /// <summary>Empty the fish pond whose top-left tile is (x, y), as the "empty the pond" button of its menu does
        /// once answered Yes: its fish are thrown out onto the ground beside it (a pond keeping a fish that makes nothing
        /// wanted is given another).</summary>
        public static JObject EmptyPond(JObject body)
        {
            if (Game1.currentLocation is not Farm farm)
                return Util.Error("the ponds are on the farm");
            int x = Util.Int(body, "x"), y = Util.Int(body, "y");
            var pond = farm.buildings.OfType<StardewValley.Buildings.FishPond>().FirstOrDefault(f => f.tileX.Value == x && f.tileY.Value == y);
            if (pond == null)
                return Util.Error($"no fish pond at ({x}, {y})");
            // (the menu shows the button only for a finished pond with fish in it)
            if (pond.daysOfConstructionLeft.Value > 0 || pond.currentOccupants.Value <= 0)
                return Util.Error("the pond has no fish to empty");
            string was = pond.fishType.Value ?? "";
            pond.ClearPond();
            return new JObject { ["status"] = "ok", ["emptied"] = was };
        }

        /// <summary>Hay carried onto the empty trough tiles of the building the farmer is in.</summary>
        public static JObject Feed()
        {
            if (Game1.currentLocation is not AnimalHouse house)
                return Util.Error("not in an animal building");
            int put = 0;
            int limit = house.animalsThatLiveHere.Count - house.numberOfObjectsWithName("Hay");
            var layer = house.Map.GetLayer("Back");
            for (int y = 0; y < layer.LayerHeight && put < limit; y++)
            {
                for (int x = 0; x < layer.LayerWidth && put < limit; x++)
                {
                    var v = new Vector2(x, y);
                    if (house.doesTileHaveProperty(x, y, "Trough", "Back") == null || house.objects.ContainsKey(v) || P.Items.CountId("(O)178") <= 0)
                        continue;
                    house.objects.Add(v, ItemRegistry.Create<StardewValley.Object>("(O)178"));
                    P.Items.ReduceId("(O)178", 1);
                    put++;
                }
            }
            return new JObject { ["status"] = "ok", ["fed"] = put };
        }
    }
}

// Farm animals: Robin builds the coop and barn (as her building menu does), Marnie sells the animals, and the bot tends
// them: the animal door, the feed trough. Petting, eggs and milk are the ordinary action and tool buttons.

using System.Linq;
using Microsoft.Xna.Framework;
using Newtonsoft.Json.Linq;
using StardewValley;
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
                ["adult"] = a.isAdult(),
                ["produce"] = !string.IsNullOrEmpty(a.currentProduce.Value),
            }));
            return new JObject { ["buildings"] = buildings, ["animals"] = animals };
        }

        /// <summary>The building standing on another's doorstep, if one does.</summary>
        private static Building Blocker(Farm farm, Building b)
        {
            var at = new Vector2(b.tileX.Value + b.humanDoor.X, b.tileY.Value + b.humanDoor.Y + 1);
            var other = farm.getBuildingAt(at);
            return other == b ? null : other;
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
            if (Game1.currentLocation?.NameOrUniqueName != "ScienceHouse")
                return Util.Error("building is ordered at Robin's");
            if (!DataLoader.Buildings(Game1.content).TryGetValue(type, out var data))
                return Util.Error($"no building called {type}");
            var farm = Game1.getFarm();
            if (P.daysUntilHouseUpgrade.Value >= 0 || farm.buildings.Any(b => b.daysOfConstructionLeft.Value > 0 || b.daysUntilUpgrade.Value > 0))
                return Util.Error("Robin is busy");
            if (P.Money < data.BuildCost)
                return Util.Error("not enough money");
            var materials = data.BuildMaterials;
            if (materials != null && materials.Any(m => P.Items.CountId(m.ItemId) < m.Amount))
                return Util.Error("not enough materials");
            // the first free site, nearest the farmhouse first, with its doorstep clear
            int roomy = 0;
            foreach (var site in Sites(farm))
            {
                if (!Roomy(farm, site, data.Size.X, data.Size.Y, null))
                    continue;
                roomy++;
                if (!farm.buildStructure(type, new Vector2(site.X, site.Y), P, out var built, magicalConstruction: false, skipSafetyChecks: true))
                    continue;
                for (int y = site.Y; y < site.Y + data.Size.Y; y++)
                    for (int x = site.X; x < site.X + data.Size.X; x++)
                        farm.terrainFeatures.Remove(new Vector2(x, y));
                built.daysOfConstructionLeft.Value = data.BuildDays;
                Game1.netWorldState.Value.MarkUnderConstruction("Robin", built);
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
            animal.Name = animal.displayName = $"Animal{Game1.getFarm().getAllFarmAnimals().Count + 1}";
            ((AnimalHouse)home.GetIndoors()).adoptAnimal(animal);
            P.Money -= price;
            return Util.Ok();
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

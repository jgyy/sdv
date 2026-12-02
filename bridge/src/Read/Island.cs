// GET /island: Ginger Island as the game keeps it. For every island location: the parrots' perches (what each one
// builds, for how many golden walnuts, and whether it is done), the bushes that still hold a walnut, the spots where
// one lies buried, and the tiles that ask a question when walked onto (the boat home). And the walnuts themselves:
// how many were found in all, and how many are in hand to pay the parrots with.

using System;
using System.Linq;
using Microsoft.Xna.Framework;
using Newtonsoft.Json.Linq;
using StardewValley;
using StardewValley.BellsAndWhistles;
using StardewValley.Locations;
using StardewValley.TerrainFeatures;

namespace SdvBotBridge
{
    internal static class Island
    {
        public static JObject Report()
        {
            if (!Context())
                return Util.Error("no save is loaded");
            var places = new JObject();
            Utility.ForEachLocation(loc =>
            {
                if (loc is IslandLocation island)
                    places[loc.NameOrUniqueName] = Place(island);
                return true;
            });
            if (Game1.currentLocation is IslandLocation here && places[here.NameOrUniqueName] == null)
                places[here.NameOrUniqueName] = Place(here);
            var world = Game1.netWorldState.Value;
            return new JObject
            {
                ["status"] = "ok",
                ["found"] = world.GoldenWalnutsFound,
                ["walnuts"] = world.GoldenWalnuts,
                ["golden_parrot"] = Game1.MasterPlayer.hasOrWillReceiveMail("activateGoldenParrotsTonight") || world.ActivatedGoldenParrot,
                ["visited"] = Game1.MasterPlayer.hasOrWillReceiveMail("Visited_Island"),
                ["places"] = places,
                ["sources"] = Sources(),
            };
        }

        /// <summary>The walnuts given by doing things rather than finding them: the limited drops counted so far
        /// (fishing, farming, the volcano's stones and monsters, the mussel stones...), the one-off nuts collected, the
        /// frog's requests filled, the shrine's four pedestals, the gorilla's banana.</summary>
        public static JObject Sources()
        {
            var team = Game1.player.team;
            var limited = new JObject();
            foreach (var kv in team.limitedNutDrops.Pairs)
                limited[kv.Key] = kv.Value;
            var o = new JObject { ["limited"] = limited, ["collected"] = new JArray(team.collectedNutTracker.ToArray()) };
            if (Game1.getLocationFromName("IslandFarmCave") is IslandFarmCave cave)
                o["gourmand"] = cave.gourmandRequestsFulfilled.Value;
            if (Game1.getLocationFromName("IslandEast") is IslandEast east)
                o["banana_shrine"] = east.bananaShrineComplete.Value;
            if (Game1.getLocationFromName("IslandShrine") is IslandShrine shrine)
            {
                var pedestals = new JArray();
                foreach (var ped in new[] { shrine.northPedestal, shrine.southPedestal, shrine.eastPedestal, shrine.westPedestal })
                {
                    if (ped == null)
                        continue;
                    pedestals.Add(new JObject
                    {
                        ["x"] = (int)ped.TileLocation.X,
                        ["y"] = (int)ped.TileLocation.Y,
                        ["wants"] = ped.requiredItem.Value?.QualifiedItemId,
                        ["holds"] = ped.heldObject.Value?.QualifiedItemId,
                        ["match"] = ped.match.Value,
                    });
                }
                o["shrine"] = new JObject { ["finished"] = shrine.puzzleFinished.Value, ["pedestals"] = pedestals };
            }
            return o;
        }

        private static bool Context() => StardewModdingAPI.Context.IsWorldReady;

        /// <summary>The same without the bushes and the buried: what a day's planning asks.</summary>
        public static JObject Summary()
        {
            var perches = new JArray();
            Utility.ForEachLocation(loc =>
            {
                if (loc is IslandLocation island)
                    foreach (JObject p in (JArray)Place(island)["perches"])
                    {
                        p["place"] = loc.NameOrUniqueName;
                        perches.Add(p);
                    }
                return true;
            });
            var world = Game1.netWorldState.Value;
            return new JObject
            {
                ["found"] = world.GoldenWalnutsFound,
                ["walnuts"] = world.GoldenWalnuts,
                ["golden_parrot"] = Game1.MasterPlayer.hasOrWillReceiveMail("activateGoldenParrotsTonight") || world.ActivatedGoldenParrot,
                ["visited"] = Game1.MasterPlayer.hasOrWillReceiveMail("Visited_Island"),
                ["perches"] = perches,
            };
        }

        private static JObject Place(IslandLocation loc)
        {
            var perches = new JArray();
            foreach (var p in loc.parrotUpgradePerches)
            {
                bool available;
                try
                {
                    available = p.IsAvailable();
                }
                catch (Exception)
                {
                    available = false;
                }
                perches.Add(new JObject
                {
                    ["name"] = p.upgradeName.Value,
                    ["x"] = p.tilePosition.Value.X,
                    ["y"] = p.tilePosition.Value.Y,
                    ["nuts"] = p.requiredNuts.Value,
                    ["state"] = p.currentState.Value.ToString(),
                    ["mail"] = p.requiredMail.Value,
                    ["available"] = available,
                });
            }
            var team = Game1.player.team;
            var bushes = new JArray();
            foreach (var bush in loc.largeTerrainFeatures.OfType<Bush>())
            {
                // (a walnut bush with its walnut still on it)
                if (bush.size.Value == 4 && bush.tileSheetOffset.Value == 1)
                    bushes.Add(new JArray((int)bush.Tile.X, (int)bush.Tile.Y));
            }
            var buried = new JArray();
            foreach (var point in loc.buriedNutPoints)
            {
                if (!team.collectedNutTracker.Contains($"Buried_{loc.Name}_{point.X}_{point.Y}"))
                    buried.Add(new JArray(point.X, point.Y));
            }
            return new JObject { ["perches"] = perches, ["bushes"] = bushes, ["buried"] = buried };
        }
    }
}

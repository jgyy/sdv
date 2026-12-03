// GET /progress: what Perfection is made of, counted the way the game counts it (Utility.percentGameComplete and the
// functions it calls). GET /npcs: where every villager is and how the player stands with them.

using System;
using System.Collections.Generic;
using System.Linq;
using Newtonsoft.Json.Linq;
using StardewValley;
using StardewValley.Extensions;
using StardewValley.GameData.Objects;
using StardewValley.ItemTypeDefinitions;
using StardewValley.Locations;
using SObject = StardewValley.Object;

namespace SdvBotBridge
{
    internal static class Progress
    {
        public static readonly string[] Stardrops = { "CF_Fair", "CF_Fish", "CF_Mines", "CF_Sewer", "museumComplete", "CF_Spouse", "CF_Statue" };

        private static JObject Collection(IEnumerable<string> done, IEnumerable<string> missing) => new JObject { ["done"] = new JArray(done), ["missing"] = new JArray(missing) };

        public static JObject Report()
        {
            var p = Game1.player;
            var objects = ItemRegistry.GetObjectTypeDefinition().GetAllData().ToList();
            // shipping collection
            var shipDone = new List<string>();
            var shipMissing = new List<string>();
            foreach (var d in objects)
            {
                if (!SObject.isPotentialBasicShipped(d.ItemId, d.Category, d.ObjectType))
                    continue;
                (p.basicShipped.ContainsKey(d.ItemId) ? shipDone : shipMissing).Add(d.ItemId);
            }
            // fish
            var fishDone = new List<string>();
            var fishMissing = new List<string>();
            foreach (var d in objects)
            {
                if (d.ObjectType != "Fish" || (d.RawData is ObjectData od && od.ExcludeFromFishingCollection))
                    continue;
                (p.fishCaught.ContainsKey(d.QualifiedItemId) ? fishDone : fishMissing).Add(d.ItemId);
            }
            // cooking: by what each recipe makes
            var cookDone = new List<string>();
            var cookMissing = new List<string>();
            foreach (var pair in CraftingRecipe.cookingRecipes)
            {
                string[] fields = pair.Value.Split('/');
                string yields = fields.Length > 2 ? fields[2].Split(' ')[0] : "";
                (p.recipesCooked.ContainsKey(yields) ? cookDone : cookMissing).Add(pair.Key);
            }
            // crafting
            var craftDone = new List<string>();
            var craftMissing = new List<string>();
            foreach (var name in CraftingRecipe.craftingRecipes.Keys)
            {
                if (name == "Wedding Ring")
                    continue;
                (p.craftingRecipes.TryGetValue(name, out int n) && n > 0 ? craftDone : craftMissing).Add(name);
            }
            // friends
            var friends = new JArray();
            foreach (var pair in Game1.characterData)
            {
                var data = pair.Value;
                bool counts = data.PerfectionScore && !GameStateQuery.IsImmutablyFalse(data.CanSocialize);
                p.friendshipData.TryGetValue(pair.Key, out var f);
                int max = data.CanBeRomanced ? 2000 : 2500;
                friends.Add(new JObject
                {
                    ["name"] = pair.Key,
                    ["points"] = f?.Points ?? 0,
                    ["max"] = max,
                    ["gifts_week"] = f?.GiftsThisWeek ?? 0,
                    ["gifted_today"] = (f?.GiftsToday ?? 0) > 0,
                    ["talked_today"] = f?.TalkedToToday ?? false,
                    ["status"] = f == null ? "" : f.Status.ToString().ToLowerInvariant(),
                    ["perfection"] = counts,
                    ["met"] = f != null,
                });
            }
            // monsters
            var monsters = new JArray();
            foreach (var pair in DataLoader.MonsterSlayerQuests(Game1.content))
            {
                int killed = pair.Value.Targets?.Sum(t => Game1.stats.getMonstersKilled(t)) ?? 0;
                monsters.Add(new JObject { ["key"] = pair.Key, ["killed"] = killed, ["count"] = pair.Value.Count });
            }
            // the Community Center
            var bundles = new JObject();
            foreach (var pair in Game1.netWorldState.Value.Bundles.Pairs)
                bundles[pair.Key.ToString()] = new JArray(pair.Value);
            var cc = Game1.getLocationFromName("CommunityCenter") as CommunityCenter;
            // the museum
            var museum = Game1.getLocationFromName("ArchaeologyHouse") as LibraryMuseum;
            var donated = museum?.museumPieces.Values.ToList() ?? new List<string>();
            var museumMissing = objects.Where(d => LibraryMuseum.IsItemSuitableForDonation(d.QualifiedItemId, true)).Select(d => d.ItemId);
            var flags = new JArray(Snapshot.Flags.Where(f => p.mailReceived.Contains(f) || Game1.MasterPlayer.mailReceived.Contains(f)));
            // the secret notes that say where the museum's two strange dolls are buried (the ground gives them up
            // only to one who has read the note), and whether each was dug up
            foreach (int note in new[] { 17, 18 })
            {
                if (p.secretNotesSeen.Contains(note))
                    flags.Add($"secretNote{note}");
                if (p.mailReceived.Contains($"SecretNote{note}_done"))
                    flags.Add($"secretNote{note}_done");
            }
            // the greenhouse's bed of taro (grown ahead for Caroline's order): plants, ripe ones, sprinklers
            if (Game1.getLocationFromName("Greenhouse") is GameLocation glass)
            {
                int sown = 0, ripe = 0, sprinklers = 0, berries = 0, berriesRipe = 0;
                foreach (var feature in glass.terrainFeatures.Values)
                    if (feature is StardewValley.TerrainFeatures.HoeDirt soil && soil.crop != null && !soil.crop.dead.Value && soil.crop.indexOfHarvest.Value == "830")
                    {
                        sown++;
                        if (soil.readyForHarvest())
                            ripe++;
                    }
                    // (and its patch of strawberries, grown out of their spring for the raccoons and the collections)
                    else if (feature is StardewValley.TerrainFeatures.HoeDirt berry && berry.crop != null && !berry.crop.dead.Value && berry.crop.indexOfHarvest.Value == "400")
                    {
                        berries++;
                        if (berry.readyForHarvest())
                            berriesRipe++;
                    }
                flags.Add($"berrySown{berries}");
                flags.Add($"berryReady{berriesRipe}");
                foreach (var thing in glass.objects.Values)
                    if (thing.QualifiedItemId == "(O)645")
                        sprinklers++;
                flags.Add($"taroSown{sown}");
                flags.Add($"taroReady{ripe}");
                flags.Add($"glassSprinklers{sprinklers}");
            }
            // (and the island farm's pineapples, for the same order)
            if (Game1.getLocationFromName("IslandWest") is GameLocation isle)
            {
                int sown = 0, ripe = 0, sprinklers = 0;
                foreach (var feature in isle.terrainFeatures.Values)
                    if (feature is StardewValley.TerrainFeatures.HoeDirt soil && soil.crop != null && !soil.crop.dead.Value && soil.crop.indexOfHarvest.Value == "832")
                    {
                        sown++;
                        if (soil.readyForHarvest())
                            ripe++;
                    }
                foreach (var thing in isle.objects.Values)
                    if (thing.QualifiedItemId == "(O)645")
                        sprinklers++;
                flags.Add($"pineSown{sown}");
                flags.Add($"pineReady{ripe}");
                flags.Add($"pineSprinklers{sprinklers}");
            }
            // the books of the "Well-read" achievement that were read, and whether the bookseller is in town today
            foreach (string book in new[] { "Book_Trash", "Book_Crabbing", "Book_Bombs", "Book_Roe", "Book_WildSeeds", "Book_Woodcutting", "Book_Defense", "Book_Friendship", "Book_Void", "Book_Speed", "Book_Marlon", "Book_PriceCatalogue", "Book_Diamonds", "Book_Mystery", "Book_AnimalCatalogue", "Book_Speed2", "Book_Artifact", "Book_Horse", "Book_Grass" })
                if (p.stats.Get(book) > 0)
                    flags.Add($"read:{book}");
            if (Utility.getDaysOfBooksellerThisSeason().Contains(Game1.dayOfMonth))
                flags.Add("booksellerToday");
            // (and in how many days he comes next this season, for the gold put by for his books; his random book is
            // sold from the third year)
            var bookDays = Utility.getDaysOfBooksellerThisSeason().Where(d => d >= Game1.dayOfMonth).ToList();
            if (bookDays.Count > 0)
                flags.Add($"booksellerIn{bookDays.Min() - Game1.dayOfMonth}");
            if (Game1.year >= 3)
                flags.Add("yearThree");
            // the island's journal scraps read (the tenth says where an ostrich egg is buried), and that egg dug up
            int scraps = p.secretNotesSeen.Count(n => n >= 1001 && n <= 1011);
            flags.Add($"journalScraps{scraps}");
            if (p.secretNotesSeen.Contains(1010))
                flags.Add("journalScrap10");
            if (p.hasOrWillReceiveMail("Island_N_BuriedTreasure"))
                flags.Add("Island_N_BuriedTreasure");
            if (p.eventsSeen.Contains("611439"))
                flags.Add("ccIntroSeen");
            // the island's field office: the professor's cave blown open, and each of the eleven fossil pieces given
            if (p.hasOrWillReceiveMail("islandNorthCaveOpened") || (Game1.getLocationFromName("IslandNorth") as StardewValley.Locations.IslandNorth)?.caveOpened.Value == true)
                flags.Add("islandNorthCaveOpened");
            if (Game1.getLocationFromName("IslandFieldOffice") is StardewValley.Locations.IslandFieldOffice office)
            {
                for (int piece = 0; piece < office.piecesDonated.Count; piece++)
                    if (office.piecesDonated[piece])
                        flags.Add($"fossil{piece}");
                // (and its two surveys: the purple flowers counted, then the purple starfish)
                if (office.plantsRestoredLeft.Value)
                    flags.Add("surveyFlowers");
                if (office.plantsRestoredRight.Value)
                    flags.Add("surveyStarfish");
                // (and which fossils its case still has a free place for)
                for (int id = 820; id <= 828; id++)
                {
                    // (a place in the case names the thing it takes by its number)
                    int piece = id;
                    // (the list is empty until the first piece is given: eleven places in all)
                    for (int spot = 0; spot < 11; spot++)
                        if (!(spot < office.piecesDonated.Count && office.piecesDonated[spot]) && StardewValley.Menus.FieldOfficeMenu.getDonationPieceIndexNeededForSpot(spot) == piece)
                        {
                            flags.Add($"fossilWanted{id}");
                            break;
                        }
                }
            }
            // Willy has handed over the first fishing rod
            if (p.eventsSeen.Contains("739330"))
                flags.Add("rodGiven");
            return new JObject
            {
                ["percent"] = Utility.percentGameComplete(),
                ["livestock"] = Livestock.State(),
                ["shipped"] = Collection(shipDone, shipMissing),
                ["fish"] = Collection(fishDone, fishMissing),
                ["cooking"] = new JObject { ["done"] = new JArray(cookDone), ["missing"] = new JArray(cookMissing), ["known"] = new JArray(p.cookingRecipes.Keys) },
                ["crafting"] = new JObject { ["done"] = new JArray(craftDone), ["missing"] = new JArray(craftMissing), ["known"] = new JArray(p.craftingRecipes.Keys) },
                ["friends"] = friends,
                ["farmer_level"] = p.Level,
                ["stardrops"] = new JObject(Stardrops.Select(s => new JProperty(s, p.hasOrWillReceiveMail(s)))),
                ["walnuts"] = Game1.netWorldState.Value.GoldenWalnutsFound,
                ["obelisks"] = Utility.GetObeliskTypesBuilt(),
                ["gold_clock"] = Game1.IsBuildingConstructed("Gold Clock"),
                ["island"] = Island.Summary(),
                // the masteries: levels earned and levels spent at the cave's pedestals, and which skills (farming,
                // fishing, foraging, mining, combat: the game's order) have theirs
                ["mastery"] = new JObject
                {
                    ["level"] = StardewValley.Menus.MasteryTrackerMenu.getCurrentMasteryLevel(),
                    ["spent"] = (int)Game1.stats.Get("masteryLevelsSpent"),
                    ["claimed"] = new JArray(Enumerable.Range(0, 5).Select(skill => Game1.player.stats.Get(StardewValley.Constants.StatKeys.Mastery(skill)) > 0)),
                },
                // every building standing on the farm, by its type; and grandpa's verdict (candles lit at his shrine),
                // with whether his statue has been taken from it, and the points he would count today (four candles from 12)
                ["built"] = new JArray(Game1.getFarm().buildings.Where(b => b.daysOfConstructionLeft.Value <= 0).Select(b => b.buildingType.Value)),
                ["grandpa"] = new JObject { ["score"] = Game1.getFarm().grandpaScore.Value, ["note"] = Game1.getFarm().hasSeenGrandpaNote, ["statue"] = Utility.doesItemExistAnywhere("(BC)160"), ["points"] = Utility.getGrandpaScore() },
                ["monsters"] = monsters,
                ["monsters_done"] = p.hasCompletedAllMonsterSlayerQuests.Value,
                ["cc"] = new JObject
                {
                    ["bundles"] = bundles,
                    ["areas"] = cc == null ? new JArray() : new JArray(cc.areasComplete.ToArray()),
                    // which areas show a note to put things in (they appear as others are finished)
                    ["notes"] = cc == null ? new JArray() : new JArray(Enumerable.Range(0, 6).Select(a => cc.shouldNoteAppearInArea(a))),
                    ["unlocked"] = p.mailReceived.Contains("ccDoorUnlock") && p.eventsSeen.Contains("611439"),
                    ["can_read"] = p.hasOrWillReceiveMail("canReadJunimoText"),
                    ["joja"] = p.mailReceived.Contains("JojaMember"),
                    ["complete"] = cc != null && cc.areAllAreasComplete(),
                },
                ["museum"] = Collection(donated, museumMissing),
                ["money"] = p.Money,
                ["qi_gems"] = p.QiGems,
                ["earned"] = (long)p.totalMoneyEarned,
                ["flags"] = flags,
                ["quests"] = Quests.Report(),
                ["achievements"] = Achievements(p),
                ["house"] = p.HouseUpgradeLevel,
                ["children"] = p.getChildrenCount(),
                // the farmer's sex: only one of the other sex is courted to marry
                ["male"] = p.IsMale,
                ["crops_shipped"] = new JObject(Polyculture.Select(id => new JProperty(id, p.basicShipped.TryGetValue(id, out int n) ? n : 0))),
                // the pet, the children, the spouse, the raccoons, Joja, the special items and powers, the secret notes,
                // what is worn
                ["extra"] = Extra.Report(),
            };
        }

        /// <summary>The crops "Polyculture" counts fifteen shipped of each (the game's own list).</summary>
        private static readonly string[] Polyculture =
        {
            "24", "188", "190", "192", "248", "250", "252", "254", "256", "258", "260", "262", "264", "266", "268", "270", "272", "274", "276", "278",
            "280", "282", "284", "300", "304", "398", "400", "433",
        };

        /// <summary>Every achievement, earned or not: the game's own list (the collections' page), and the ones only
        /// the platform shows, told from what each is awarded for.</summary>
        private static JArray Achievements(Farmer p)
        {
            var a = new JArray();
            foreach (var pair in DataLoader.Achievements(Game1.content))
            {
                string[] f = pair.Value.Split('^');
                a.Add(new JObject { ["id"] = pair.Key, ["name"] = f[0], ["what"] = f.Length > 1 ? f[1] : "", ["earned"] = p.achievements.Contains(pair.Key) });
            }
            void Add(string name, string what, bool earned) => a.Add(new JObject { ["id"] = -1, ["name"] = name, ["what"] = what, ["earned"] = earned });
            int[] skills = { p.FarmingLevel, p.FishingLevel, p.ForagingLevel, p.MiningLevel, p.CombatLevel };
            Add("Prairie King", "Beat 'Journey of the Prairie King'.", p.stats.Get("completedPrairieKing") > 0);
            Add("Fector's Challenge", "Beat 'Journey Of The Prairie King' without dying.", p.stats.Get("completedPrairieKingWithoutDying") > 0);
            Add("The Bottom", "Reach the lowest level of the mines.", p.deepestMineLevel >= 120);
            Add("Local Legend", "Restore the Pelican Town Community Center.", p.hasCompletedCommunityCenter());
            Add("Joja Co. Member Of The Year", "Purchase all Joja Community Development projects.", Utility.hasFinishedJojaRoute());
            Add("Mystery Of The Stardrops", "Find every stardrop.", Utility.foundAllStardrops(p));
            Add("Full House", "Get married and have two kids.", p.isMarriedOrRoommates() && p.getChildrenCount() >= 2);
            Add("Singular Talent", "Reach level 10 in a skill.", skills.Any(s => s >= 10));
            Add("Master Of The Five Ways", "Reach level 10 in every skill.", skills.All(s => s >= 10));
            Add("Protector Of The Valley", "Complete all of the Adventure Guild Monster Slayer goals.", p.hasCompletedAllMonsterSlayerQuests.Value);
            return a;
        }

        private static JArray Schedule(NPC npc)
        {
            var a = new JArray();
            try
            {
                var sched = npc.Schedule;
                if (sched == null)
                    return a;
                foreach (var kv in sched.OrderBy(k => k.Key))
                {
                    var d = kv.Value;
                    if (d == null)
                        continue;
                    a.Add(new JArray(kv.Key, d.targetLocationName ?? "", d.targetTile.X, d.targetTile.Y));
                }
            }
            catch (Exception)
            {
                // (a schedule half built by the game is left out)
            }
            return a;
        }

        public static JObject Npcs()
        {
            var list = new JArray();
            var p = Game1.player;
            Utility.ForEachVillager(npc =>
            {
                p.friendshipData.TryGetValue(npc.Name, out var f);
                list.Add(new JObject
                {
                    ["name"] = npc.Name,
                    ["location"] = npc.currentLocation?.NameOrUniqueName ?? "",
                    ["x"] = npc.TilePoint.X,
                    ["y"] = npc.TilePoint.Y,
                    ["talked_today"] = f?.TalkedToToday ?? false,
                    ["gifted_today"] = (f?.GiftsToday ?? 0) > 0,
                    ["gifts_week"] = f?.GiftsThisWeek ?? 0,
                    ["points"] = f?.Points ?? 0,
                    ["birthday"] = npc.isBirthday(),
                    ["can_gift"] = npc.CanReceiveGifts(),
                    // where today's schedule takes them: [time, location, x, y], in order
                    ["schedule"] = Schedule(npc),
                });
                return true;
            }, false);
            return new JObject { ["npcs"] = list };
        }
    }
}

// GET /progress's "extra": what a full game holds beyond Perfection's eleven parts: the pet and the children and how
// close each is, the spouse, the raccoons' requests, Joja's development projects (with the Community Center's areas),
// the special items and powers, the secret notes and journal scraps, and what the farmer wears.

using System;
using System.Collections.Generic;
using System.Linq;
using Newtonsoft.Json.Linq;
using StardewValley;
using StardewValley.Characters;
using StardewValley.Locations;
using StardewValley.TokenizableStrings;

namespace SdvBotBridge
{
    internal static class Extra
    {
        public static JObject Report()
        {
            var p = Game1.player;
            var o = new JObject();
            void Part(string name, Func<JToken> read)
            {
                try
                {
                    o[name] = read();
                }
                catch (Exception ex)
                {
                    o[name] = new JObject { ["error"] = ex.Message };
                }
            }
            Part("pets", () => Pets(p));
            // where the machines stand (the farm, its sheds, the cellar, the greenhouse) and how many are ready
            Part("works", () => Works.Report());
            // what lies in the Lost and Found at the mayor's (tools thrown away come back there)
            Part("lost_found", () => new JArray(p.team.returnedDonations.Where(i => i != null).Select(i => new JObject { ["id"] = i.QualifiedItemId, ["name"] = i.Name, ["tool"] = i is Tool })));
            Part("children", () => Children(p));
            Part("spouse", () => Spouse(p));
            Part("raccoons", () => Raccoons());
            Part("joja", () => Joja(p));
            Part("powers", () => Powers());
            Part("notes", () => Notes(p));
            Part("gear", () => Gear(p));
            return o;
        }

        /// <summary>The cat or dog (or more, from Marnie's licences): friendship (1,000 at most), petted today, and its
        /// water bowl (filled today, where it stands).</summary>
        private static JArray Pets(Farmer p)
        {
            var list = new JArray();
            foreach (var pet in Utility.getAllPets())
            {
                int today = Game1.Date.TotalDays;
                bool petted = pet.lastPetDay.TryGetValue(p.UniqueMultiplayerID, out int day) && day == today;
                var bowl = pet.GetPetBowl();
                list.Add(new JObject
                {
                    ["name"] = pet.Name,
                    ["type"] = pet.petType.Value,
                    ["points"] = pet.friendshipTowardFarmer.Value,
                    ["max"] = 1000,
                    ["petted"] = petted,
                    ["location"] = pet.currentLocation?.NameOrUniqueName ?? "",
                    ["x"] = pet.TilePoint.X,
                    ["y"] = pet.TilePoint.Y,
                    ["bowl"] = bowl == null ? null : new JObject
                    {
                        ["watered"] = bowl.watered.Value,
                        ["x"] = bowl.tileX.Value,
                        ["y"] = bowl.tileY.Value,
                        ["w"] = bowl.tilesWide.Value,
                        ["h"] = bowl.tilesHigh.Value,
                    },
                });
            }
            return list;
        }

        /// <summary>The farmer's children: age (0 newborn, 1 baby, 2 crawler, 3 toddler: a child talks from 2 on, 20
        /// points a day), friendship and whether they were talked to today.</summary>
        private static JArray Children(Farmer p)
        {
            var list = new JArray();
            foreach (var child in p.getChildren())
            {
                p.friendshipData.TryGetValue(child.Name, out var f);
                list.Add(new JObject
                {
                    ["name"] = child.Name,
                    ["age"] = child.Age,
                    ["days_old"] = child.daysOld.Value,
                    ["male"] = child.Gender == Gender.Male,
                    ["points"] = f?.Points ?? 0,
                    ["met"] = f != null,
                    ["talked_today"] = f?.TalkedToToday ?? false,
                    ["location"] = child.currentLocation?.NameOrUniqueName ?? "",
                    ["x"] = child.TilePoint.X,
                    ["y"] = child.TilePoint.Y,
                });
            }
            return list;
        }

        /// <summary>The one married (or a roommate): friendship (14 hearts = 3,500), days married, a baby on the way.</summary>
        private static JToken Spouse(Farmer p)
        {
            if (string.IsNullOrEmpty(p.spouse))
                return JValue.CreateNull();
            p.friendshipData.TryGetValue(p.spouse, out var f);
            return new JObject
            {
                ["name"] = p.spouse,
                ["points"] = f?.Points ?? 0,
                ["max"] = 3500,
                ["days_married"] = p.GetDaysMarried(),
                ["roommate"] = f?.RoommateMarriage ?? false,
                ["baby_in_days"] = f?.NextBirthingDate == null ? -1 : f.DaysUntilBirthing,
                ["children"] = p.getChildrenCount(),
            };
        }

        /// <summary>The raccoon family behind the Forest's giant stump: mended or not, requests filled (8 babies, the
        /// "Good Neighbors" achievement, need 9 fed), days since the last, and today's request's wants.</summary>
        private static JObject Raccoons()
        {
            var forest = Game1.getLocationFromName("Forest") as Forest;
            var world = Game1.netWorldState.Value;
            int fed = world.TimesFedRaccoons;
            int since = Game1.Date.TotalDays - world.DaysPlayedWhenLastRaccoonBundleWasFinished;
            var o = new JObject
            {
                ["stump_fixed"] = forest?.stumpFixed.Value ?? false,
                ["fed"] = fed,
                ["days_since_fed"] = since,
                ["season_of_request"] = world.SeasonOfCurrentRacconBundle,
                ["raccoon_here"] = forest?.characters.Any(c => c is Raccoon r && !r.mrs_raccoon.Value) ?? false,
                ["mrs_here"] = forest?.characters.Any(c => c is Raccoon r && r.mrs_raccoon.Value) ?? false,
            };
            if (forest?.stumpFixed.Value == true)
            {
                var wants = new JArray();
                var bundle = NextBundle(world);
                o["season_pending"] = world.SeasonOfCurrentRacconBundle == -1;
                for (int i = 0; i < bundle.ingredients.Count; i++)
                {
                    var ing = bundle.ingredients[i];
                    wants.Add(new JObject
                    {
                        ["id"] = ing.id,
                        ["stack"] = ing.stack,
                        ["quality"] = ing.quality,
                        ["of"] = ing.preservesId ?? "",
                        ["category"] = ing.category ?? 0,
                        ["done"] = ing.completed,
                    });
                }
                o["wants"] = wants;
                // (and the requests still to come, reckoned as the game will reckon them, in this season: what they ask
                // for can be put by before they are asked)
                var upcoming = new JArray();
                int had = world.SeasonOfCurrentRacconBundle;
                try
                {
                    world.SeasonOfCurrentRacconBundle = (Game1.seasonIndex + (Game1.dayOfMonth > 21 ? 1 : 0)) % 4;
                    for (int k = fed + 1; k < 9; k++)
                    {
                        var next = Raccoon.GetBundle(k);
                        upcoming.Add(new JObject
                        {
                            ["wants"] = new JArray(next.ingredients.Select(ing => new JObject
                            {
                                ["id"] = ing.id,
                                ["stack"] = ing.stack,
                                ["quality"] = ing.quality,
                                ["of"] = ing.preservesId ?? "",
                                ["category"] = ing.category ?? 0,
                                ["done"] = false,
                            })),
                        });
                    }
                }
                catch (Exception) { }
                finally
                {
                    world.SeasonOfCurrentRacconBundle = had;
                }
                o["upcoming"] = upcoming;
            }
            return o;
        }

        /// <summary>The raccoons' request: between two the game keeps no season for it (-1, set as a request is filled)
        /// and reckons one as Mr. Raccoon is next talked to; the same reckoning here, put back at once. (Asked with
        /// -1, the game's own <c>GetBundle</c> read past its arrays, and the bot saw no wants at all.)</summary>
        private static StardewValley.Menus.Bundle NextBundle(StardewValley.Network.NetWorldState world)
        {
            int had = world.SeasonOfCurrentRacconBundle;
            if (had != -1)
                return Raccoon.GetBundle();
            world.SeasonOfCurrentRacconBundle = (Game1.seasonIndex + (Game1.dayOfMonth > 21 ? 1 : 0)) % 4;
            try
            {
                return Raccoon.GetBundle();
            }
            finally
            {
                world.SeasonOfCurrentRacconBundle = had;
            }
        }

        private static readonly string[] JojaAreas = { "Vault", "BoilerRoom", "CraftsRoom", "Pantry", "FishTank" };

        /// <summary>Joja: membership (offered once Lewis has shown the Community Center, never once it is restored),
        /// each development project (done the Community Center's way or Joja's, button number on the form, price), the
        /// warehouse's opening (event 502261: the platform's "Joja Co. Member Of The Year") and the movie theater.</summary>
        private static JObject Joja(Farmer p)
        {
            var master = Game1.MasterPlayer;
            bool Has(string mail) => master.mailReceived.Contains(mail) || master.mailForTomorrow.Contains(mail) || master.mailForTomorrow.Contains(mail + "%&NL&%");
            var areas = new JArray();
            // (the form's buttons: 0 bus, 1 minecarts, 2 bridge, 3 greenhouse, 4 panning; prices as the form gives them)
            int[] button = { 0, 1, 2, 3, 4 };
            int[] prices = { 40000, 15000, 25000, 35000, 20000 };
            for (int i = 0; i < JojaAreas.Length; i++)
            {
                string a = JojaAreas[i];
                areas.Add(new JObject
                {
                    ["area"] = a,
                    ["cc"] = Has("cc" + a),
                    ["joja"] = Has("joja" + a),
                    ["button"] = button[i],
                    ["price"] = prices[i],
                });
            }
            bool member = Has("JojaMember");
            return new JObject
            {
                ["member"] = member,
                ["can_join"] = !member && p.eventsSeen.Contains("611439") && !master.mailReceived.Contains("ccIsComplete"),
                ["cc_complete"] = master.mailReceived.Contains("ccIsComplete"),
                ["bulletin_done"] = Has("ccBulletin"),
                ["areas"] = areas,
                ["route_done"] = Utility.hasFinishedJojaRoute(),
                ["warehouse_event"] = p.eventsSeen.Contains("502261"),
                ["cc_event"] = p.eventsSeen.Contains("191393"),
                ["theater_bought"] = Has("ccMovieTheater"),
                ["theater_open"] = Game1.getLocationFromName("MovieTheater") != null && master.mailReceived.Contains("ccMovieTheater"),
                ["theater_seen"] = p.achievements.Contains(36),
            };
        }

        /// <summary>The collections' "special items and powers": each with whether it is had (the game's own test).</summary>
        private static JArray Powers()
        {
            var list = new JArray();
            foreach (var pair in DataLoader.Powers(Game1.content))
            {
                bool had = false;
                try
                {
                    had = GameStateQuery.CheckConditions(pair.Value.UnlockedCondition);
                }
                catch (Exception)
                {
                    // (a condition the game cannot read now: not had)
                }
                list.Add(new JObject
                {
                    ["id"] = pair.Key,
                    ["name"] = TokenParser.ParseText(pair.Value.DisplayName) ?? pair.Key,
                    ["condition"] = pair.Value.UnlockedCondition ?? "",
                    ["had"] = had,
                });
            }
            return list;
        }

        /// <summary>The secret notes (the valley's, numbered below 1000) and the island's journal scraps (1000 on) read,
        /// with those still to find, and whether notes can turn up at all yet (the magnifying glass).</summary>
        private static JObject Notes(Farmer p)
        {
            var all = DataLoader.SecretNotes(Game1.content).Keys.ToList();
            var seen = new HashSet<int>(p.secretNotesSeen);
            // (the notes whose spot has given its thing up: the game notes each in the mail; and the island's buried
            // treasures that journal scraps point at)
            var done = new JArray(Enumerable.Range(1, 30).Where(n => p.mailReceived.Contains($"SecretNote{n}_done")));
            var dug = new JArray(new[] { "Island_W_BuriedTreasure", "Island_Secret_BuriedTreasure", "Island_N_BuriedTreasure" }.Where(m => p.mailReceived.Contains(m) || Game1.MasterPlayer.mailReceived.Contains(m)));
            return new JObject
            {
                ["glass"] = p.hasMagnifyingGlass,
                ["done"] = done,
                ["dug"] = dug,
                ["seen"] = new JArray(seen.OrderBy(n => n)),
                ["missing"] = new JArray(all.Where(n => !seen.Contains(n)).OrderBy(n => n)),
                ["notes_total"] = all.Count(n => n < 1000),
                ["scraps_total"] = all.Count(n => n >= 1000),
            };
        }

        /// <summary>What the farmer wears: hat, shirt, trousers, boots, both rings and the trinkets.</summary>
        private static JObject Gear(Farmer p)
        {
            static JToken Item(Item i) => i == null ? JValue.CreateNull() : new JObject { ["id"] = i.QualifiedItemId, ["name"] = i.Name };
            return new JObject
            {
                ["hat"] = Item(p.hat.Value),
                ["shirt"] = Item(p.shirtItem.Value),
                ["pants"] = Item(p.pantsItem.Value),
                ["boots"] = Item(p.boots.Value),
                ["left_ring"] = Item(p.leftRing.Value),
                ["right_ring"] = Item(p.rightRing.Value),
                ["trinkets"] = new JArray(p.trinketItems.Where(t => t != null).Select(t => Item(t))),
            };
        }

        /// <summary>Where an item of this name is, anywhere: the pack, every location's chests, fridges and machines,
        /// lying on the ground, the Lost and Found, Clint's bench. (A tool that went missing is looked for so.)</summary>
        public static JObject Find(string name)
        {
            var hits = new JArray();
            bool Match(Item i) => i != null && (i.Name.Contains(name ?? "", StringComparison.OrdinalIgnoreCase) || i.QualifiedItemId.Contains(name ?? "", StringComparison.OrdinalIgnoreCase));
            foreach (var i in Game1.player.Items.Where(Match))
                hits.Add($"pack: {i.Name} {i.QualifiedItemId}");
            if (Game1.player.toolBeingUpgraded.Value is Item up && Match(up))
                hits.Add($"Clint: {up.Name}");
            foreach (var i in Game1.player.team.returnedDonations.Where(Match))
                hits.Add($"lost and found: {i.Name}");
            Utility.ForEachLocation(loc =>
            {
                foreach (var pair in loc.objects.Pairs)
                {
                    if (pair.Value is StardewValley.Objects.Chest chest)
                        foreach (var i in chest.Items.Where(Match))
                            hits.Add($"{loc.NameOrUniqueName} chest {pair.Key}: {i.Name} {i.QualifiedItemId}");
                    if (pair.Value.heldObject.Value is Item held && Match(held))
                        hits.Add($"{loc.NameOrUniqueName} held in {pair.Value.Name} {pair.Key}: {held.Name}");
                }
                if (loc is StardewValley.Locations.FarmHouse house && house.fridge.Value != null)
                    foreach (var i in house.fridge.Value.Items.Where(Match))
                        hits.Add($"{loc.NameOrUniqueName} fridge: {i.Name}");
                foreach (var d in loc.debris)
                    if (d.item is Item di && Match(di))
                        hits.Add($"{loc.NameOrUniqueName} on the ground at {d.Chunks.FirstOrDefault()?.position.Value / 64f}: {di.Name}");
                return true;
            });
            return Util.Ok(hits.Count == 0 ? $"no {name} anywhere" : string.Join("; ", hits));
        }
    }
}

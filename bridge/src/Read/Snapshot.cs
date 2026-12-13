// GET /state: what the player can see right now.

using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using Microsoft.Xna.Framework;
using Newtonsoft.Json.Linq;
using StardewModdingAPI;
using StardewValley;
using StardewValley.Buildings;
using StardewValley.GameData.Crops;
using StardewValley.Locations;
using StardewValley.Menus;
using StardewValley.Monsters;
using StardewValley.Objects;
using StardewValley.TerrainFeatures;
using StardewValley.Tools;
using SObject = StardewValley.Object;

namespace SdvBotBridge
{
    internal static class Snapshot
    {
        /// <summary>Mail and event flags the bot plans by.</summary>
        public static readonly string[] Flags =
        {
            "ccDoorUnlock", "wizardJunimoNote", "canReadJunimoText", "landslideDone", "ccPantry", "ccCraftsRoom", "ccFishTank",
            "ccBoilerRoom", "ccVault", "ccBulletin", "ccIsComplete", "JojaMember", "jojaVault", "jojaPantry", "willyBoatFixed",
            "willyBackRoomInvitation", "beenToWoods", "guildMember", "museumComplete", "Beat_PK", "seenBoatJourney", "gotGoldenScythe",
            "hasPickedUpMagicInk", "galaxySword", "leoMoved", "willyBoatHull", "willyBoatAnchor", "willyBoatTicketMachine", "raccoonTreeFallen", "raccoonMovedIn",
            "TH_Tunnel", "TH_Railroad", "TH_MayorFridge", "TH_SandDragon", "TH_LumberPile", "OpenedSewer", "krobusUnseal",
            "witchStatueGone", "henchmanGone", "birdieQuestBegun", "birdieQuestFinished", "willyHours", "GotCrabbingBook",
        };

        public static JObject State()
        {
            bool ready = Context.IsWorldReady;
            var o = new JObject
            {
                ["tick"] = Game1.ticks,
                ["ready"] = ready,
                ["title"] = Game1.activeClickableMenu is TitleMenu && !ready,
                ["menu"] = Menus.Describe(Game1.activeClickableMenu),
            };
            if (!ready)
            {
                o["saves"] = Saves();
                return o;
            }
            o["game_id"] = Game1.uniqueIDForThisGame.ToString();
            o["time"] = Time();
            o["player"] = Player();
            o["watch"] = Watch.Json();
            o["inventory"] = Inventory();
            o["event"] = Event();
            o["festival"] = Festival.State();
            o["fishing"] = Fishing.State();
            o["minigame"] = Arcade.Status();
            o["arcade_save"] = Arcade.Saved();
            o["here"] = Here(Game1.currentLocation);
            return o;
        }

        /// <summary>Save folders, the most recently played first: by when the save itself was last written, not its
        /// folder (folders that Steam's cloud has just brought to a machine are all of the same minute, and the
        /// farm of a year ago was loaded for the one played yesterday; the files keep their own times).</summary>
        public static JArray Saves()
        {
            var list = new JArray();
            try
            {
                string root = Constants.SavesPath;
                if (!Directory.Exists(root))
                    return list;
                var saves = new DirectoryInfo(root).GetDirectories().Where(d => File.Exists(Path.Combine(d.FullName, d.Name)));
                foreach (var dir in saves.OrderByDescending(d => File.GetLastWriteTimeUtc(Path.Combine(d.FullName, d.Name))).ThenByDescending(d => d.LastWriteTimeUtc))
                    list.Add(dir.Name);
            }
            catch (Exception)
            {
            }
            return list;
        }

        public static string Weather()
        {
            if (Game1.isLightning)
                return "storm";
            if (Game1.isRaining)
                return Game1.isGreenRain ? "greenrain" : "rain";
            if (Game1.isSnowing)
                return "snow";
            if (Game1.isDebrisWeather)
                return "wind";
            return "sun";
        }

        /// <summary>Every chest on the farm, in the farmhouse and in the farm's buildings, with what it holds.</summary>
        public static JObject Chests()
        {
            var list = new JArray();
            void Look(GameLocation loc)
            {
                if (loc == null)
                    return;
                foreach (var pair in loc.objects.Pairs)
                {
                    if (!(pair.Value is Chest chest) || !chest.playerChest.Value)
                        continue;
                    list.Add(new JObject
                    {
                        ["location"] = loc.NameOrUniqueName,
                        ["x"] = (int)pair.Key.X,
                        ["y"] = (int)pair.Key.Y,
                        ["items"] = new JArray(chest.Items.Select((it, i) => (JToken)Util.ItemJson(it, i)).Where(j => j != null)),
                    });
                }
            }
            var farm = Game1.getFarm();
            Look(farm);
            foreach (var b in farm.buildings)
                Look(b.GetIndoors());
            Look(Game1.getLocationFromName("FarmHouse"));
            return new JObject { ["chests"] = list };
        }

        /// <summary>A location's cutscenes (key: id and preconditions) not yet seen, and the mail received.</summary>
        public static JObject Events(string location)
        {
            if (!Context.IsWorldReady)
                return Util.Error("no save is loaded");
            var p = Game1.player;
            var keys = new JArray();
            try
            {
                var data = Game1.content.Load<System.Collections.Generic.Dictionary<string, string>>("Data\\Events\\" + location);
                foreach (var key in data.Keys)
                {
                    if (!p.eventsSeen.Contains(key.Split('/')[0]))
                        keys.Add(key);
                }
            }
            catch (Exception ex)
            {
                return Util.Error(ex.Message);
            }
            return new JObject
            {
                ["unseen"] = keys,
                ["seen"] = new JArray(p.eventsSeen),
                ["mail"] = new JArray(p.mailReceived),
                ["mailbox"] = new JArray(Game1.mailbox),
            };
        }

        private static JObject Time()
        {
            return new JObject
            {
                ["time"] = Game1.timeOfDay,
                ["day"] = Game1.dayOfMonth,
                ["season"] = Game1.currentSeason,
                ["year"] = Game1.year,
                ["weather"] = Weather(),
                ["tomorrow"] = Game1.weatherForTomorrow,
                ["luck"] = Game1.player.DailyLuck,
                ["festival"] = Utility.isFestivalDay() ? (Game1.whereIsTodaysFest ?? "") : "",
                ["days_played"] = (long)Game1.stats.DaysPlayed,
            };
        }

        private static JObject Player()
        {
            var p = Game1.player;
            var flags = new JArray();
            if (Game1.mailbox.Count > 0)
                flags.Add("mail_waiting");
            foreach (var f in Flags)
            {
                if (p.mailReceived.Contains(f) || Game1.MasterPlayer.mailReceived.Contains(f))
                    flags.Add(f);
            }
            // the yellow "!" marks: the journal's (a new quest, or a reward to claim) and the Help Wanted board's
            if (p.hasNewQuestActivity()) flags.Add("quest_news");
            if (Game1.CanAcceptDailyQuest()) flags.Add("board_news");
            if (p.hasRustyKey) flags.Add("rusty_key");
            if (p.hasSkullKey) flags.Add("skull_key");
            if (p.hasClubCard) flags.Add("club_card");
            if (p.hasDarkTalisman) flags.Add("dark_talisman");
            if (p.hasMagicInk) flags.Add("magic_ink");
            if (p.HasTownKey) flags.Add("town_key");
            if (p.canUnderstandDwarves) flags.Add("dwarvish");
            if (p.hasSpecialCharm) flags.Add("special_charm");
            if (p.hasMagnifyingGlass) flags.Add("magnifying_glass");
            var upgrading = p.toolBeingUpgraded.Value;
            return new JObject
            {
                ["name"] = p.Name,
                ["location"] = p.currentLocation?.NameOrUniqueName ?? "",
                ["x"] = p.TilePoint.X,
                ["y"] = p.TilePoint.Y,
                ["facing"] = p.FacingDirection,
                ["stamina"] = p.Stamina,
                ["max_stamina"] = p.MaxStamina,
                ["health"] = p.health,
                ["max_health"] = p.maxHealth,
                ["money"] = p.Money,
                ["slot"] = p.CurrentToolIndex,
                ["can_move"] = p.CanMove && !p.isEating,
                ["eating"] = p.isEating,
                ["using_tool"] = p.UsingTool,
                ["walking"] = p.controller != null,
                ["running"] = p.running,
                // what makes the farmer faster: the buffs' speed, a horse under them, and which buffs are on (food, drink)
                ["buff_speed"] = p.buffs.Speed,
                ["riding"] = p.isRidingHorse(),
                ["horse"] = Livestock.HorseInfo(),
                ["buffs"] = new JArray(p.buffs.AppliedBuffs.Keys),
                ["skills"] = new JObject
                {
                    ["farming"] = p.FarmingLevel,
                    ["fishing"] = p.FishingLevel,
                    ["foraging"] = p.ForagingLevel,
                    ["mining"] = p.MiningLevel,
                    ["combat"] = p.CombatLevel,
                    ["luck"] = p.LuckLevel,
                },
                ["house"] = p.HouseUpgradeLevel,
                ["backpack"] = p.MaxItems,
                // the boots worn: their name, and their defence and immunity together (-1: barefoot)
                ["boots"] = p.boots.Value?.Name,
                ["worn"] = p.boots.Value == null ? -1 : p.boots.Value.defenseBonus.Value + p.boots.Value.immunityBonus.Value,
                // the rings on each hand, the hat, the trinket (ids; "" for none), and whether a trinket can be worn
                ["rings"] = new JArray(p.leftRing.Value?.QualifiedItemId ?? "", p.rightRing.Value?.QualifiedItemId ?? ""),
                ["hat"] = p.hat.Value?.QualifiedItemId ?? "",
                ["trinket"] = p.trinketItems.Count > 0 && p.trinketItems[0] != null ? p.trinketItems[0].QualifiedItemId : "",
                ["trinket_slot"] = p.stats.Get("trinketSlots") > 0,
                ["deepest_mine"] = Math.Min(120, p.deepestMineLevel),
                ["deepest_skull"] = Math.Max(0, MineShaft.lowestLevelReached - 120),
                ["upgrading"] = upgrading == null ? null : new JObject { ["tool"] = upgrading.Name, ["days"] = p.daysLeftForToolUpgrade.Value },
                ["house_upgrade_days"] = p.daysUntilHouseUpgrade.Value,
                ["flags"] = flags,
                // what holds the farmer still around a warp, for the log
                ["fade"] = $"black={Game1.fadeToBlack} in={Game1.fadeIn} alpha={Game1.fadeToBlackAlpha:0.00} global={Game1.globalFade} req={Game1.locationRequest != null} pause={Game1.pauseTime:0} freeze={p.freezePause} event={Game1.eventUp} menu={Game1.activeClickableMenu?.GetType().Name} newday={Game1.newDay} nonwarp={Game1.nonWarpFade}",
            };
        }

        private static JArray Inventory()
        {
            var items = new JArray();
            var inv = Game1.player.Items;
            // eating the last of a stack can leave an empty item holding its slot: gone, as the game's own clicks do
            for (int i = 0; i < inv.Count; i++)
            {
                if (inv[i] != null && inv[i].Stack <= 0 && inv[i] is not Tool && !Game1.player.isEating)
                    inv[i] = null;
            }
            for (int i = 0; i < Game1.player.MaxItems; i++)
                items.Add(i < inv.Count ? (JToken)Util.ItemJson(inv[i], i) ?? JValue.CreateNull() : JValue.CreateNull());
            return items;
        }

        private static JToken Event()
        {
            var ev = Game1.CurrentEvent;
            if (!Game1.eventUp || ev == null)
                return JValue.CreateNull();
            // ending: skipped or finished, and fading out; it goes away by itself once the screen is black
            return new JObject { ["id"] = ev.id, ["skippable"] = ev.skippable, ["festival"] = ev.isFestival, ["ending"] = ev.skipped || Game1.eventOver };
        }

        /// <summary>A placed object's kind, as the bot sorts them.</summary>
        public static string Kind(SObject obj)
        {
            if (obj is Chest)
                return "chest";
            if (obj is CrabPot)
                return "crabpot";
            if (obj is BreakableContainer)
                return "container";
            if (obj.IsBreakableStone())
                return "stone";
            if (obj.IsWeeds())
                return "weed";
            if (obj.IsTwig())
                return "twig";
            if (obj.IsSpawnedObject)
                return "forage";
            if (obj.IsSprinkler())
                return "sprinkler";
            if (obj.IsScarecrow())
                return "scarecrow";
            if (obj.QualifiedItemId == "(O)590")
                return "artifact";
            if (obj.bigCraftable.Value && (obj.GetMachineData() != null || obj.heldObject.Value != null || obj.MinutesUntilReady > 0))
                return "machine";
            return "other";
        }

        private static bool Ginger(Crop crop) => crop.forageCrop.Value && crop.whichForageCrop.Value == "2";

        private static JObject CropJson(HoeDirt dirt)
        {
            var crop = dirt.crop;
            int days = 0;
            var phases = crop.phaseDays;
            for (int i = crop.currentPhase.Value; i < phases.Count - 1; i++)
                days += phases[i] - (i == crop.currentPhase.Value ? crop.dayOfCurrentPhase.Value : 0);
            var data = crop.GetData();
            return new JObject
            {
                ["seed"] = crop.netSeedIndex.Value,
                // (the island's ginger grows wild as a "forage crop" that only a hoe brings up: the game calls it not
                // ready for harvest, and names no harvest. Told as the ginger it is, and ready)
                ["harvest"] = Ginger(crop) ? "829" : crop.indexOfHarvest.Value,
                ["phase"] = crop.currentPhase.Value,
                ["phases"] = Math.Max(0, phases.Count - 1),
                ["ready"] = dirt.readyForHarvest() || Ginger(crop),
                ["dead"] = crop.dead.Value,
                ["regrow"] = data?.RegrowDays ?? -1,
                ["scythe"] = crop.GetHarvestMethod() == HarvestMethod.Scythe,
                ["trellis"] = crop.raisedSeeds.Value,
                ["days_left"] = Math.Max(0, days),
            };
        }

        private static string ClumpKind(int index)
        {
            return index switch
            {
                600 => "stump",
                602 => "log",
                672 => "boulder",
                622 => "meteorite",
                752 or 754 or 756 or 758 => "rock",
                _ => "other",
            };
        }

        // the lines kept for the place the farmer stands in (see Here)
        private static GameLocation keptPlace;
        private static readonly Dictionary<Vector2, (long sig, string json, string spot)> keptObjects = new Dictionary<Vector2, (long, string, string)>();
        private static readonly Dictionary<Vector2, (long sig, string json)> keptDirt = new Dictionary<Vector2, (long, string)>();
        private static string objectsJson, dirtJson;
        private static int objectsCount, dirtCount;
        private static long objectsSum, dirtSum;
        // Each of the two long lists carries a stamp, new whenever the list is written afresh (and never one of an
        // earlier run of the game: they start from the clock). The bot says which stamps it holds, and a list it holds
        // already is left out of the answer: on a farm in crop the two were a hundred and fifty thousand characters
        // at every look, three hundred looks a second, read through by the bot each time while the game stood still
        // for it.
        private static long stamp = DateTime.UtcNow.Ticks, objectsStamp, dirtStamp;
        public static long HeldObjects, HeldDirt;
        /// <summary>The tiles of tilled ground changed at each recent stamp (stamp, changed, gone): a look that holds one
        /// of those stamps is sent only what changed since. (Each watering stroke wrote the farm's 941 tiles out again,
        /// two hundred thousand characters a look, three and a half milliseconds of the game's thread and as many of
        /// the bot's.)</summary>
        private static readonly List<(long stamp, HashSet<Vector2> changed, HashSet<Vector2> gone)> dirtHistory = new List<(long, HashSet<Vector2>, HashSet<Vector2>)>();
        private const int DirtHistory = 64;

        /// <summary>A monster as the bot sees it. One that no blade can hurt says so: a mummy struck down lies
        /// crumbled for ten seconds with its health whole again, and rises unless a blast ends it ("downed"); the
        /// cavern's armoured bugs and the volcano's spikers take nothing from any blow ("immune").</summary>
        private static JObject Foe(Monster m)
        {
            var o = new JObject { ["name"] = m.Name, ["x"] = m.TilePoint.X, ["y"] = m.TilePoint.Y, ["health"] = m.Health, ["max_health"] = m.MaxHealth };
            if (m is Mummy mummy && mummy.reviveTimer.Value > 0)
                o["downed"] = true;
            if ((m is Bug bug && bug.isArmoredBug.Value) || m is Spiker)
                o["immune"] = true;
            return o;
        }

        public static JObject Here(GameLocation loc)
        {
            var o = new JObject
            {
                ["name"] = loc.NameOrUniqueName,
                ["outdoors"] = loc.IsOutdoors,
                ["farm"] = loc is Farm,
                ["mine_level"] = loc is MineShaft ms ? ms.mineLevel : 0,
                ["width"] = loc.Map?.Layers[0].LayerWidth ?? 0,
                ["height"] = loc.Map?.Layers[0].LayerHeight ?? 0,
            };
            // (the things standing on a farm and its tilled ground are hundreds, looked at a hundred times a second and
            // changed by a tool's stroke at a time: each one's line is written once and kept until the thing itself
            // changes. Written out afresh at every look, they were half of what the game's own thread did on the farm)
            if (!ReferenceEquals(keptPlace, loc))
            {
                keptPlace = loc;
                keptObjects.Clear();
                keptDirt.Clear();
                dirtHistory.Clear();
                objectsJson = dirtJson = null;
            }
            var spots = new JArray();
            unchecked
            {
                long sum = 0;
                int n = 0;
                bool changed = false;
                foreach (var pair in loc.objects.Pairs)
                {
                    var obj = pair.Value;
                    long sig = 17;
                    sig = sig * 31 + (obj.QualifiedItemId?.GetHashCode() ?? 0);
                    sig = sig * 31 + (obj.readyForHarvest.Value ? 1 : 0);
                    sig = sig * 31 + obj.MinutesUntilReady;
                    sig = sig * 31 + (obj.heldObject.Value?.QualifiedItemId?.GetHashCode() ?? 0);
                    sig = sig * 31 + (obj.IsSpawnedObject ? 1 : 0);
                    sig = sig * 31 + (obj is CrabPot pot && pot.bait.Value != null ? 1 : 0);
                    if (!keptObjects.TryGetValue(pair.Key, out var was) || was.sig != sig)
                    {
                        int x = (int)pair.Key.X, y = (int)pair.Key.Y;
                        string kind = Kind(obj);
                        string spot = kind == "artifact" ? "artifact" : obj.QualifiedItemId == "(O)SeedSpot" ? "seed" : null;
                        string json = spot != null ? null : new JObject
                        {
                            ["x"] = x,
                            ["y"] = y,
                            ["id"] = obj.QualifiedItemId,
                            ["name"] = obj.Name,
                            ["kind"] = kind,
                            // (an auto-grabber is never "ready for harvest": what it took lies in the chest it holds)
                            ["ready"] = obj.readyForHarvest.Value || (obj.QualifiedItemId == "(BC)165" && obj.heldObject.Value is StardewValley.Objects.Chest grabbed && grabbed.Items.Any(i => i != null)),
                            ["minutes"] = obj.MinutesUntilReady,
                            ["held"] = obj.heldObject.Value?.QualifiedItemId,
                            ["bait"] = obj is CrabPot p2 && p2.bait.Value != null,
                        }.ToString(Newtonsoft.Json.Formatting.None);
                        was = (sig, json, spot);
                        keptObjects[pair.Key] = was;
                        changed = true;
                    }
                    if (was.spot != null)
                        spots.Add(new JObject { ["x"] = (int)pair.Key.X, ["y"] = (int)pair.Key.Y, ["kind"] = was.spot });
                    sum += sig * (((long)pair.Key.X * 7919) ^ ((long)pair.Key.Y * 104729) ^ 0x5bd1e995);
                    n++;
                }
                if (changed || objectsJson == null || n != objectsCount || sum != objectsSum)
                {
                    // (a thing taken away leaves its line behind: the kept lines are those of what stands now)
                    if (keptObjects.Count != n)
                        foreach (var gone in keptObjects.Keys.Where(v => !loc.objects.ContainsKey(v)).ToList())
                            keptObjects.Remove(gone);
                    var sb = new System.Text.StringBuilder(n * 140 + 2).Append('[');
                    bool first = true;
                    foreach (var pair in loc.objects.Pairs)
                    {
                        if (!keptObjects.TryGetValue(pair.Key, out var line) || line.json == null)
                            continue;
                        if (!first)
                            sb.Append(',');
                        sb.Append(line.json);
                        first = false;
                    }
                    objectsJson = sb.Append(']').ToString();
                    objectsCount = n;
                    objectsSum = sum;
                    objectsStamp = ++stamp;
                }
            }
            o["objects_v"] = objectsStamp;
            if (HeldObjects != objectsStamp)
                o["objects"] = new JRaw(objectsJson);
            var trees = new JArray();
            var grass = new JArray();
            long dirtTotal = 0;
            int dirtSeen = 0;
            bool dirtChanged = false;
            var dirtNow = new HashSet<Vector2>();
            foreach (var pair in loc.terrainFeatures.Pairs)
            {
                int x = (int)pair.Key.X, y = (int)pair.Key.Y;
                switch (pair.Value)
                {
                    case HoeDirt hd:
                        unchecked
                        {
                            long sig = 17 + hd.state.Value;
                            sig = sig * 31 + (hd.fertilizer.Value?.GetHashCode() ?? 0);
                            var crop = hd.crop;
                            if (crop != null)
                            {
                                sig = sig * 31 + (crop.netSeedIndex.Value?.GetHashCode() ?? 0);
                                sig = sig * 31 + crop.currentPhase.Value;
                                sig = sig * 31 + crop.dayOfCurrentPhase.Value;
                                sig = sig * 31 + (crop.fullyGrown.Value ? 1 : 0) + (crop.dead.Value ? 2 : 0) + (crop.raisedSeeds.Value ? 4 : 0) + 8;
                            }
                            if (!keptDirt.TryGetValue(pair.Key, out var was) || was.sig != sig)
                            {
                                was = (sig, new JObject
                                {
                                    ["x"] = x,
                                    ["y"] = y,
                                    ["watered"] = hd.isWatered(),
                                    ["fertilizer"] = hd.fertilizer.Value ?? "",
                                    ["crop"] = hd.crop == null ? null : CropJson(hd),
                                }.ToString(Newtonsoft.Json.Formatting.None));
                                keptDirt[pair.Key] = was;
                                dirtChanged = true;
                                dirtNow.Add(pair.Key);
                            }
                            dirtTotal += sig * (((long)x * 7919) ^ ((long)y * 104729) ^ 0x5bd1e995);
                            dirtSeen++;
                        }
                        break;
                    // (a felled tree's stump stands until the axe takes it too: told apart, as no tapper goes on it)
                    // (and moss on it: a swing of a blade beside it takes one or two, for the statue of blessings)
                    case Tree t:
                        trees.Add(new JObject { ["x"] = x, ["y"] = y, ["kind"] = t.stump.Value ? "stump" : "tree", ["seed"] = t.hasSeed.Value, ["stage"] = t.growthStage.Value, ["tapped"] = t.tapped.Value, ["fruit"] = 0, ["species"] = t.treeType.Value, ["moss"] = t.hasMoss.Value });
                        break;
                    case Grass:
                        grass.Add(Util.Pos(x, y));
                        break;
                    case FruitTree ft:
                        trees.Add(new JObject { ["x"] = x, ["y"] = y, ["kind"] = "fruit", ["stage"] = ft.growthStage.Value, ["tapped"] = false, ["fruit"] = ft.fruit.Count });
                        break;
                }
            }
            if (dirtChanged || dirtJson == null || dirtSeen != dirtCount || dirtTotal != dirtSum)
            {
                var dirtGone = new HashSet<Vector2>();
                if (keptDirt.Count != dirtSeen)
                    foreach (var gone in keptDirt.Keys.Where(v => !(loc.terrainFeatures.TryGetValue(v, out var tf) && tf is HoeDirt)).ToList())
                    {
                        keptDirt.Remove(gone);
                        dirtGone.Add(gone);
                    }
                var sb = new System.Text.StringBuilder(dirtSeen * 200 + 2).Append('[');
                bool first = true;
                foreach (var pair in loc.terrainFeatures.Pairs)
                {
                    if (!(pair.Value is HoeDirt) || !keptDirt.TryGetValue(pair.Key, out var line))
                        continue;
                    if (!first)
                        sb.Append(',');
                    sb.Append(line.json);
                    first = false;
                }
                dirtJson = sb.Append(']').ToString();
                dirtCount = dirtSeen;
                dirtSum = dirtTotal;
                dirtStamp = ++stamp;
                dirtHistory.Add((dirtStamp, dirtNow, dirtGone));
                if (dirtHistory.Count > DirtHistory)
                    dirtHistory.RemoveAt(0);
            }
            o["dirt_v"] = dirtStamp;
            if (HeldDirt != dirtStamp)
            {
                // (the changes since the stamp the bot holds, when it is a recent one and they are few; else the whole)
                int from = dirtHistory.FindIndex(h => h.stamp == HeldDirt);
                var changed = new HashSet<Vector2>();
                var gone = new HashSet<Vector2>();
                for (int j = from + 1; from >= 0 && j < dirtHistory.Count; j++)
                {
                    foreach (var c in dirtHistory[j].changed)
                    {
                        changed.Add(c);
                        gone.Remove(c);
                    }
                    foreach (var g in dirtHistory[j].gone)
                    {
                        gone.Add(g);
                        changed.Remove(g);
                    }
                }
                if (from >= 0 && changed.Count + gone.Count < Math.Max(8, dirtCount / 2))
                {
                    var delta = new System.Text.StringBuilder(changed.Count * 200 + 2).Append('[');
                    bool next = false;
                    foreach (var c in changed)
                    {
                        if (!keptDirt.TryGetValue(c, out var line))
                            continue;
                        if (next)
                            delta.Append(',');
                        delta.Append(line.json);
                        next = true;
                    }
                    o["dirt_base"] = HeldDirt;
                    o["dirt_delta"] = new JRaw(delta.Append(']').ToString());
                    o["dirt_gone"] = new JArray(gone.Select(g => new JArray((int)g.X, (int)g.Y)));
                }
                else
                    o["dirt"] = new JRaw(dirtJson);
            }
            o["trees"] = trees;
            o["grass"] = grass;
            // bushes with berries to shake off
            // (and the farmer's own tea bushes in leaf: a planted bush is a terrain feature, not a large one)
            o["bushes"] = new JArray(loc.largeTerrainFeatures.OfType<Bush>()
                .Where(b => b.size.Value == Bush.mediumBush && b.tileSheetOffset.Value == 1 && b.inBloom())
                .Concat(loc.terrainFeatures.Values.OfType<Bush>().Where(b => b.size.Value == Bush.greenTeaBush && b.tileSheetOffset.Value == 1))
                .Select(b => new JObject { ["x"] = (int)b.Tile.X, ["y"] = (int)b.Tile.Y }));
            o["clumps"] = new JArray(loc.resourceClumps.Select(c => new JObject
            {
                ["x"] = (int)c.Tile.X,
                ["y"] = (int)c.Tile.Y,
                ["w"] = c.width.Value,
                ["h"] = c.height.Value,
                ["kind"] = ClumpKind(c.parentSheetIndex.Value),
            }));
            o["npcs"] = new JArray(loc.characters.Where(c => c is not Monster).Select(c => new JObject { ["name"] = c.Name, ["x"] = c.TilePoint.X, ["y"] = c.TilePoint.Y, ["villager"] = c.IsVillager }));
            o["monsters"] = new JArray(loc.characters.OfType<Monster>().Select(Foe));
            // (the Night Market's submarine: under water its door is shut, and a line can be cast, or the lever asked
            // to rise, only on the bottom with the curtain drawn back from the pool)
            if (loc is StardewValley.Locations.Submarine boat)
                o["submarine"] = new JObject { ["submerged"] = boat.submerged.Value, ["ascending"] = boat.ascending.Value, ["fishable"] = boat.canFishHere() };
            o["animals"] = new JArray(loc.animals.Values.Select(a => new JObject
            {
                ["name"] = a.displayName,
                ["x"] = a.TilePoint.X,
                ["y"] = a.TilePoint.Y,
                ["type"] = a.type.Value,
                ["petted"] = a.wasPet.Value,
                ["produce"] = !string.IsNullOrEmpty(a.currentProduce.Value),
            }));
            var debris = new JArray();
            foreach (var d in loc.debris)
            {
                if (d.item == null || d.Chunks.Count == 0)
                    continue;
                var pos = d.Chunks[0].position.Value;
                debris.Add(new JObject { ["x"] = (int)(pos.X / 64), ["y"] = (int)(pos.Y / 64), ["id"] = d.item.QualifiedItemId });
            }
            o["debris"] = debris;
            if (loc is MineShaft)
            {
                var ladders = new JArray();
                var shafts = new JArray();
                int w = loc.Map.Layers[0].LayerWidth, h = loc.Map.Layers[0].LayerHeight;
                for (int y = 0; y < h; y++)
                {
                    for (int x = 0; x < w; x++)
                    {
                        int index = loc.getTileIndexAt(x, y, "Buildings", null);
                        if (index == 173)
                            ladders.Add(Util.Pos(x, y));
                        else if (index == 174)
                            shafts.Add(Util.Pos(x, y));
                    }
                }
                o["ladders"] = ladders;
                o["shafts"] = shafts;
            }
            if (loc.orePanPoint.Value != Point.Zero)
                spots.Add(new JObject { ["x"] = loc.orePanPoint.X, ["y"] = loc.orePanPoint.Y, ["kind"] = "panning" });
            o["spots"] = spots;
            if (loc is Farm farm)
            {
                var bin = farm.buildings.OfType<ShippingBin>().FirstOrDefault();
                if (bin != null)
                    o["bin"] = Util.Pos(bin.tileX.Value, bin.tileY.Value);
            }
            return o;
        }
    }
}

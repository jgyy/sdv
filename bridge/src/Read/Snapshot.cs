// GET /state: what the player can see right now.

using System;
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
            "hasPickedUpMagicInk",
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
            o["inventory"] = Inventory();
            o["event"] = Event();
            o["festival"] = Festival.State();
            o["fishing"] = Fishing.State();
            o["here"] = Here(Game1.currentLocation);
            return o;
        }

        /// <summary>Save folders, the most recently played first.</summary>
        public static JArray Saves()
        {
            var list = new JArray();
            try
            {
                string root = Constants.SavesPath;
                if (!Directory.Exists(root))
                    return list;
                foreach (var dir in new DirectoryInfo(root).GetDirectories().OrderByDescending(d => d.LastWriteTimeUtc))
                {
                    if (File.Exists(Path.Combine(dir.FullName, dir.Name)))
                        list.Add(dir.Name);
                }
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
                ["harvest"] = crop.indexOfHarvest.Value,
                ["phase"] = crop.currentPhase.Value,
                ["phases"] = Math.Max(0, phases.Count - 1),
                ["ready"] = dirt.readyForHarvest(),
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
            var objects = new JArray();
            var spots = new JArray();
            foreach (var pair in loc.objects.Pairs)
            {
                var obj = pair.Value;
                int x = (int)pair.Key.X, y = (int)pair.Key.Y;
                string kind = Kind(obj);
                if (kind == "artifact")
                {
                    spots.Add(new JObject { ["x"] = x, ["y"] = y, ["kind"] = "artifact" });
                    continue;
                }
                if (obj.QualifiedItemId == "(O)SeedSpot")
                {
                    spots.Add(new JObject { ["x"] = x, ["y"] = y, ["kind"] = "seed" });
                    continue;
                }
                objects.Add(new JObject
                {
                    ["x"] = x,
                    ["y"] = y,
                    ["id"] = obj.QualifiedItemId,
                    ["name"] = obj.Name,
                    ["kind"] = kind,
                    ["ready"] = obj.readyForHarvest.Value,
                    ["minutes"] = obj.MinutesUntilReady,
                    ["held"] = obj.heldObject.Value?.QualifiedItemId,
                    ["bait"] = obj is CrabPot pot && pot.bait.Value != null,
                });
            }
            o["objects"] = objects;
            var dirt = new JArray();
            var trees = new JArray();
            var grass = new JArray();
            foreach (var pair in loc.terrainFeatures.Pairs)
            {
                int x = (int)pair.Key.X, y = (int)pair.Key.Y;
                switch (pair.Value)
                {
                    case HoeDirt hd:
                        dirt.Add(new JObject
                        {
                            ["x"] = x,
                            ["y"] = y,
                            ["watered"] = hd.isWatered(),
                            ["fertilizer"] = hd.fertilizer.Value ?? "",
                            ["crop"] = hd.crop == null ? null : CropJson(hd),
                        });
                        break;
                    // (a felled tree's stump stands until the axe takes it too: told apart, as no tapper goes on it)
                    case Tree t:
                        trees.Add(new JObject { ["x"] = x, ["y"] = y, ["kind"] = t.stump.Value ? "stump" : "tree", ["stage"] = t.growthStage.Value, ["tapped"] = t.tapped.Value, ["fruit"] = 0, ["species"] = t.treeType.Value });
                        break;
                    case Grass:
                        grass.Add(Util.Pos(x, y));
                        break;
                    case FruitTree ft:
                        trees.Add(new JObject { ["x"] = x, ["y"] = y, ["kind"] = "fruit", ["stage"] = ft.growthStage.Value, ["tapped"] = false, ["fruit"] = ft.fruit.Count });
                        break;
                }
            }
            o["dirt"] = dirt;
            o["trees"] = trees;
            o["grass"] = grass;
            // bushes with berries to shake off
            o["bushes"] = new JArray(loc.largeTerrainFeatures.OfType<Bush>()
                .Where(b => b.size.Value == Bush.mediumBush && b.tileSheetOffset.Value == 1 && b.inBloom())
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
            o["monsters"] = new JArray(loc.characters.OfType<Monster>().Select(m => new JObject { ["name"] = m.Name, ["x"] = m.TilePoint.X, ["y"] = m.TilePoint.Y, ["health"] = m.Health, ["max_health"] = m.MaxHealth }));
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

// GET /quests: the journal (each quest with what it asks for), the board's quest of the day and the special orders.
// The quest actions: claiming the rewards of finished quests (the journal's reward button), accepting the board's quest
// of the day (the Help Wanted notice's accept button), and restoring a Community Center area whose bundles are all
// done but whose restoration never ran.

using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.Xna.Framework;
using Newtonsoft.Json.Linq;
using StardewValley;
using StardewValley.Locations;
using StardewValley.Quests;
using StardewValley.SpecialOrders;

namespace SdvBotBridge
{
    internal static class Quests
    {
        private static Farmer P => Game1.player;

        public static JObject Report()
        {
            var list = new JArray();
            foreach (var q in P.questLog)
                list.Add(Describe(q));
            var daily = Game1.questOfTheDay;
            var orders = new JArray();
            foreach (var o in P.team.specialOrders)
            {
                orders.Add(new JObject
                {
                    ["key"] = o.questKey.Value,
                    ["name"] = o.GetName(),
                    ["state"] = o.questState.Value.ToString(),
                    ["days_left"] = o.GetDaysLeft(),
                    ["objectives"] = new JArray(o.objectives.Select(ob => new JObject
                    {
                        ["type"] = ob.GetType().Name,
                        ["text"] = ob.GetDescription(),
                        ["done"] = ob.GetCount(),
                        ["count"] = ob.GetMaxCount(),
                        ["complete"] = ob.IsComplete(),
                        // a delivery: to whom; a hunt: which monsters (their names, comma-separated); and the context
                        // tags an item must carry (any one set of them) to be delivered, caught, gathered or shipped
                        ["target"] = ob is StardewValley.SpecialOrders.Objectives.DeliverObjective dl ? dl.targetName.Value
                            : ob is StardewValley.SpecialOrders.Objectives.SlayObjective sl ? string.Join(",", sl.targetNames) : null,
                        ["tags"] = ob switch
                        {
                            StardewValley.SpecialOrders.Objectives.DeliverObjective d => new JArray(d.acceptableContextTagSets.ToList()),
                            StardewValley.SpecialOrders.Objectives.FishObjective f => new JArray(f.acceptableContextTagSets.ToList()),
                            StardewValley.SpecialOrders.Objectives.CollectObjective c => new JArray(c.acceptableContextTagSets.ToList()),
                            StardewValley.SpecialOrders.Objectives.ShipObjective s => new JArray(s.acceptableContextTagSets.ToList()),
                            StardewValley.SpecialOrders.Objectives.DonateObjective dn => new JArray(dn.acceptableContextTagSets.ToList()),
                            _ => null,
                        },
                        // a drop box: where it stands (the tile whose action opens it), and every object it takes
                        ["box"] = ob is StardewValley.SpecialOrders.Objectives.DonateObjective box ? DropBox(box) : null,
                    })),
                });
            }
            return new JObject
            {
                ["quests"] = list,
                // the board's notice, while it has not been taken today
                ["daily"] = daily == null || P.acceptedDailyQuest.Value ? null : Describe(daily),
                ["special_orders"] = orders,
                ["available_orders"] = new JArray(P.team.availableSpecialOrders.Select(o => o.questKey.Value)),
                // (what each order on the board would ask to be gathered, "key:tag": Caroline's names one of three
                // island crops, drawn when the board is set out, and only one of them stands ripe for it)
                ["available_asks"] = new JArray(P.team.availableSpecialOrders.SelectMany(o => o.objectives.OfType<StardewValley.SpecialOrders.Objectives.CollectObjective>().SelectMany(c => c.acceptableContextTagSets.Select(t => $"{o.questKey.Value}:{t}")))),
                ["completed_orders"] = new JArray(P.team.completedSpecialOrders.ToList()),
            };
        }

        public static JObject Describe(Quest q)
        {
            var o = new JObject
            {
                ["id"] = q.id.Value,
                ["type"] = q.GetType().Name,
                ["title"] = q.GetName(),
                ["objective"] = string.Join(" ", q.GetObjectiveDescriptions() ?? new List<string>()),
                ["completed"] = q.completed.Value,
                ["daily"] = q.dailyQuest.Value,
                ["days_left"] = q.daysLeft.Value,
                ["reward"] = q.GetMoneyReward(),
                ["has_reward"] = q.HasMoneyReward(),
                ["new"] = q.showNew.Value,
            };
            switch (q)
            {
                case ItemDeliveryQuest d:
                    o["item"] = d.ItemId.Value;
                    o["count"] = d.number.Value;
                    o["target"] = d.target.Value;
                    break;
                case LostItemQuest l:
                    o["item"] = l.ItemId.Value;
                    o["target"] = l.npcName.Value;
                    o["location"] = l.locationOfItem.Value;
                    o["x"] = l.tileX.Value;
                    o["y"] = l.tileY.Value;
                    o["found"] = l.itemFound.Value;
                    break;
                case CraftingQuest c:
                    o["item"] = c.ItemId.Value;
                    break;
                case FishingQuest f:
                    o["item"] = f.ItemId.Value;
                    o["count"] = f.numberToFish.Value;
                    o["done"] = f.numberFished.Value;
                    o["target"] = f.target.Value;
                    break;
                case SlayMonsterQuest s:
                    o["monster"] = s.monsterName.Value;
                    o["count"] = s.numberToKill.Value;
                    o["done"] = s.numberKilled.Value;
                    o["target"] = s.target.Value;
                    break;
                case ResourceCollectionQuest r:
                    o["item"] = r.ItemId.Value;
                    o["count"] = r.number.Value;
                    o["done"] = r.numberCollected.Value;
                    o["target"] = r.target.Value;
                    break;
                case SocializeQuest so:
                    o["targets"] = new JArray(so.whoToGreet.ToList());
                    break;
                case GoSomewhereQuest g:
                    o["location"] = g.whereToGo.Value;
                    break;
            }
            return o;
        }

        /// <summary>The journal's reward button, for every finished quest: the gold paid, the quest gone from the log.</summary>
        public static JObject ClaimRewards()
        {
            int claimed = 0;
            int gold = 0;
            // (as opening the journal does: every quest and order read, so its "!" goes)
            int read = 0;
            foreach (var q in P.questLog)
            {
                if (q.showNew.Value)
                    read++;
                q.MarkAsViewed();
            }
            foreach (var order in P.team.specialOrders)
            {
                if (!order.IsHidden() && order.ShouldDisplayAsNew())
                {
                    order.MarkAsViewed();
                    read++;
                }
            }
            foreach (var q in P.questLog.ToList())
            {
                if (!q.completed.Value)
                    continue;
                if (q.HasMoneyReward())
                {
                    int reward = q.GetMoneyReward();
                    P.Money += reward;
                    gold += reward;
                    q.OnMoneyRewardClaimed();
                }
                P.questLog.Remove(q);
                claimed++;
            }
            // special orders: the journal pays them the same way once they are done
            foreach (var order in P.team.specialOrders.ToList())
            {
                if (order.questState.Value != SpecialOrderStatus.Complete || !order.HasMoneyReward())
                    continue;
                int reward = order.GetMoneyReward();
                P.Money += reward;
                gold += reward;
                order.OnMoneyRewardClaimed();
                claimed++;
            }
            if (claimed == 0 && read == 0)
                return Util.Error("no finished quests");
            if (claimed > 0)
                Game1.playSound("purchaseRepeat");
            return new JObject { ["status"] = "ok", ["claimed"] = claimed, ["gold"] = gold, ["read"] = read };
        }

        /// <summary>The Help Wanted notice's accept button, from in front of the board.</summary>
        public static JObject AcceptDaily()
        {
            var q = Game1.questOfTheDay;
            if (q == null || P.acceptedDailyQuest.Value)
                return Util.Error("no quest on the board today");
            if (!NearAction("Billboard"))
                return Util.Error("not at the board");
            q.dailyQuest.Value = true;
            q.dayQuestAccepted.Value = Game1.Date.TotalDays;
            q.accepted.Value = true;
            q.canBeCancelled.Value = true;
            q.daysLeft.Value = 2;
            // (new in the journal, as any quest just taken: the bot reads it and plans for it at once)
            q.showNew.Value = true;
            P.questLog.Add(q);
            P.acceptedDailyQuest.Set(true);
            (Game1.currentLocation as Town)?.checkedBoard();
            return new JObject { ["status"] = "ok", ["quest"] = Describe(q) };
        }

        /// <summary>A drop box of an order: its location and tile, and the objects it accepts (bare ids).</summary>
        private static JObject DropBox(StardewValley.SpecialOrders.Objectives.DonateObjective box)
        {
            var o = new JObject { ["id"] = box.dropBox.Value, ["location"] = box.dropBoxGameLocation.Value };
            var loc = Game1.getLocationFromName(box.dropBoxGameLocation.Value);
            var layer = loc?.Map?.GetLayer("Buildings");
            for (int y = 0; layer != null && y < layer.LayerHeight && o["x"] == null; y++)
            {
                for (int x = 0; x < layer.LayerWidth; x++)
                {
                    string a = loc.doesTileHaveProperty(x, y, "Action", "Buildings");
                    if (a != null && a.StartsWith("DropBox ") && a.Substring(8).Trim() == box.dropBox.Value)
                    {
                        o["x"] = x;
                        o["y"] = y;
                        break;
                    }
                }
            }
            // (tried at gold quality: an order for gold-starred crops takes the crop, and the box itself looks at the star)
            var accepts = new JArray();
            foreach (string id in ItemRegistry.GetObjectTypeDefinition().GetAllIds())
            {
                try
                {
                    var item = ItemRegistry.Create("(O)" + id, 1, 2, true);
                    if (item != null && box.IsValidItem(item))
                        accepts.Add(id);
                }
                catch (Exception)
                {
                }
            }
            o["accepts"] = accepts;
            return o;
        }

        /// <summary>Into the drop box the farmer stands by: everything carried that an order under way takes there, as
        /// its menu would let a player put in (no more than the order still asks for), and the menu's close.</summary>
        public static JObject Donate()
        {
            var loc = Game1.currentLocation;
            var at = P.TilePoint;
            string box = null;
            for (int dx = -2; dx <= 2 && box == null; dx++)
                for (int dy = -2; dy <= 2 && box == null; dy++)
                {
                    string a = loc?.doesTileHaveProperty(at.X + dx, at.Y + dy, "Action", "Buildings");
                    if (a != null && a.StartsWith("DropBox "))
                        box = a.Substring(8).Trim();
                }
            if (box == null)
                return Util.Error("not at a drop box");
            int given = 0;
            foreach (var order in P.team.specialOrders)
            {
                if (!order.UsesDropBox(box))
                    continue;
                for (int i = 0; i < P.Items.Count; i++)
                {
                    var item = P.Items[i];
                    if (item == null || !order.HighlightAcceptableItems(item))
                        continue;
                    // (never the island's fossils: a leg and a mummified frog the field office waited for went into
                    // Gunther's box as "bone items")
                    if (item.ItemId.Length == 3 && string.CompareOrdinal(item.ItemId, "820") >= 0 && string.CompareOrdinal(item.ItemId, "828") <= 0)
                        continue;
                    int n = Math.Min(item.Stack, order.GetAcceptCount(item));
                    if (n <= 0)
                        continue;
                    var part = item.getOne();
                    part.Stack = n;
                    var same = order.donatedItems.FirstOrDefault(d => d != null && d.canStackWith(part) && d.Stack + n <= d.maximumStackSize());
                    if (same != null)
                        same.Stack += n;
                    else
                        order.donatedItems.Add(part);
                    item.Stack -= n;
                    if (item.Stack <= 0)
                        P.Items[i] = null;
                    given += n;
                    order.UpdateDonationCounts();
                }
                order.ConfirmCompleteDonations();
            }
            return given > 0 ? new JObject { ["status"] = "ok", ["given"] = given } : Util.Error($"nothing carried goes into the {box} box");
        }

        /// <summary>The town board's accept button for one of its two orders, from in front of the board.</summary>
        public static JObject AcceptOrder(string key)
        {
            // (the town's board, or the one in Mr. Qi's Walnut Room: each gives one order at a time of its own kind)
            string type = NearAction("QiChallengeBoard") ? "Qi" : NearAction("SpecialOrders") ? "" : null;
            if (type == null)
                return Util.Error("not at a special orders board");
            var team = P.team;
            if (team.specialOrders.Any(o => o.orderType.Value == type))
                return Util.Error("an order from the board is under way already");
            var order = team.availableSpecialOrders.FirstOrDefault(o => o.questKey.Value == key && o.orderType.Value == type);
            if (order == null)
                return Util.Error($"the board has no order {key}");
            team.acceptedSpecialOrderTypes.Add(order.orderType.Value);
            team.AddSpecialOrder(order.questKey.Value, order.generationSeed.Value);
            Game1.playSound("newArtifact");
            return Util.Ok($"accepted {key}");
        }

        private static bool NearAction(string action)
        {
            var loc = Game1.currentLocation;
            var at = P.TilePoint;
            for (int dx = -2; dx <= 2; dx++)
            {
                for (int dy = -2; dy <= 2; dy++)
                {
                    string a = loc?.doesTileHaveProperty(at.X + dx, at.Y + dy, "Action", "Buildings");
                    if (a != null && a.StartsWith(action))
                        return true;
                }
            }
            return false;
        }

        /// <summary>The Community Center's areas whose bundles are all done, by the bundles' own record.</summary>
        public static List<int> FinishedAreas(CommunityCenter cc)
        {
            var byArea = new Dictionary<int, List<int>>();
            foreach (string key in Game1.netWorldState.Value.BundleData.Keys)
            {
                string[] parts = key.Split('/');
                if (parts.Length != 2 || !int.TryParse(parts[1], out int index))
                    continue;
                int area = CommunityCenter.getAreaNumberFromName(parts[0]);
                if (area < 0 || area > 5)
                    continue;
                if (!byArea.TryGetValue(area, out var list))
                    byArea[area] = list = new List<int>();
                list.Add(index);
            }
            return byArea.Where(kv => kv.Value.Count > 0 && kv.Value.All(cc.isBundleComplete)).Select(kv => kv.Key).ToList();
        }

        /// <summary>An area whose last bundle was filled in the same frame as another one never had its restoration run
        /// (the game checks the other bundles before their completion lands): mark it complete and pay its reward, as
        /// the note's own code does, and play the restoration when the farmer is in the building.</summary>
        public static JObject RestoreAreas()
        {
            if (!(Game1.getLocationFromName("CommunityCenter") is CommunityCenter cc))
                return Util.Error("no Community Center");
            var restored = new JArray();
            foreach (int area in FinishedAreas(cc))
            {
                if (cc.areasComplete[area])
                    continue;
                cc.markAreaAsComplete(area);
                cc.areaCompleteReward(area);
                restored.Add(area);
            }
            if (restored.Count == 0)
                return Util.Error("no area waits for its restoration");
            if (Game1.currentLocation == cc)
                cc.restoreAreaCutscene((int)restored.Last());
            return new JObject { ["status"] = "ok", ["restored"] = restored };
        }
    }
}

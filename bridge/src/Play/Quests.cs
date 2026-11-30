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
                        // a delivery: to whom, and the context tags an item must carry (any one set of them)
                        ["target"] = (ob as StardewValley.SpecialOrders.Objectives.DeliverObjective)?.targetName.Value,
                        ["tags"] = ob is StardewValley.SpecialOrders.Objectives.DeliverObjective d ? new JArray(d.acceptableContextTagSets.ToList()) : null,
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

        /// <summary>The town board's accept button for one of its two orders, from in front of the board.</summary>
        public static JObject AcceptOrder(string key)
        {
            if (!NearAction("SpecialOrders"))
                return Util.Error("not at the special orders board");
            var team = P.team;
            if (team.specialOrders.Any(o => o.orderType.Value == ""))
                return Util.Error("an order from the board is under way already");
            var order = team.availableSpecialOrders.FirstOrDefault(o => o.questKey.Value == key && o.orderType.Value == "");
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

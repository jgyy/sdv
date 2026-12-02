// Small helpers: answers, items as JSON, directions.

using System;
using Microsoft.Xna.Framework;
using Newtonsoft.Json.Linq;
using StardewValley;
using StardewValley.Objects;
using StardewValley.Tools;
using SObject = StardewValley.Object;

namespace SdvBotBridge
{
    internal static class Util
    {
        public static JObject Ok(string message = null)
        {
            var o = new JObject { ["status"] = "ok" };
            if (message != null)
                o["message"] = message;
            return o;
        }

        public static JObject Error(string message) => new JObject { ["status"] = "error", ["error"] = message };

        public static int Int(JObject body, string key, int fallback = 0)
        {
            var t = body[key];
            if (t == null || t.Type == JTokenType.Null)
                return fallback;
            try
            {
                return (int)Math.Round((double)t);
            }
            catch (Exception)
            {
                return fallback;
            }
        }

        public static string Str(JObject body, string key) => body[key]?.Type == JTokenType.String ? (string)body[key] : body[key]?.ToString() ?? "";

        public static bool Bool(JObject body, string key, bool fallback = false)
        {
            var t = body[key];
            if (t == null || t.Type == JTokenType.Null)
                return fallback;
            return t.Type == JTokenType.Boolean ? (bool)t : Int(body, key) != 0;
        }

        /// <summary>The tool class names the bot knows.</summary>
        public static string ToolKind(Item item)
        {
            return item switch
            {
                Hoe => "Hoe",
                WateringCan => "WateringCan",
                Pickaxe => "Pickaxe",
                Axe => "Axe",
                FishingRod => "FishingRod",
                MeleeWeapon => "MeleeWeapon",
                Slingshot => "Slingshot",
                Pan => "Pan",
                Shears => "Shears",
                MilkPail => "MilkPail",
                Tool => "Tool",
                _ => null,
            };
        }

        public static JObject ItemJson(Item item, int slot)
        {
            if (item == null)
                return null;
            string type = item switch
            {
                Furniture => "furniture",
                SObject o when o.bigCraftable.Value => "big",
                SObject => "object",
                MeleeWeapon => "weapon",
                Tool => "tool",
                Ring => "ring",
                Boots => "boots",
                Hat => "hat",
                _ => "other",
            };
            var j = new JObject
            {
                ["slot"] = slot,
                ["id"] = item.QualifiedItemId,
                ["name"] = item.Name,
                ["display"] = item.DisplayName,
                ["type"] = type,
                ["stack"] = item.Stack,
                ["quality"] = item.Quality,
                ["category"] = item.Category,
            };
            if (item is SObject obj)
            {
                j["price"] = obj.Price;
                j["edibility"] = obj.Edibility;
                // what a flavoured good was made of (a jelly's fruit, a smoked fish's fish): the raccoons ask by it
                if (!string.IsNullOrEmpty(obj.preservedParentSheetIndex.Value))
                    j["of"] = obj.preservedParentSheetIndex.Value;
            }
            else
            {
                j["price"] = 0;
                j["edibility"] = -300;
            }
            // boots: what wearing them is worth (their defence and immunity together)
            if (item is Boots boots)
                j["wear"] = boots.defenseBonus.Value + boots.immunityBonus.Value;
            string tool = ToolKind(item);
            if (tool != null)
            {
                j["tool"] = tool;
                j["level"] = item is Tool t ? t.UpgradeLevel : 0;
                // a weapon's mean damage per blow (its level and price say nothing of it)
                if (item is StardewValley.Tools.MeleeWeapon mw)
                    j["damage"] = (mw.minDamage.Value + mw.maxDamage.Value) / 2;
                if (item is FishingRod rod)
                {
                    // bait on it (-1: this rod takes none)
                    j["bait"] = rod.UpgradeLevel < 2 ? -1 : rod.GetBait()?.Stack ?? 0;
                }
                if (item is WateringCan can)
                {
                    j["water"] = can.IsBottomless ? can.waterCanMax : can.WaterLeft;
                    j["water_max"] = can.waterCanMax;
                }
            }
            return j;
        }

        /// <summary>The direction (0 up, 1 right, 2 down, 3 left) from one tile towards another.</summary>
        public static int Facing(Point from, Point to)
        {
            int dx = to.X - from.X, dy = to.Y - from.Y;
            if (Math.Abs(dy) >= Math.Abs(dx))
                return dy < 0 ? 0 : 2;
            return dx > 0 ? 1 : 3;
        }

        public static Point Step(Point p, int dir)
        {
            return ((dir % 4 + 4) % 4) switch
            {
                0 => new Point(p.X, p.Y - 1),
                1 => new Point(p.X + 1, p.Y),
                2 => new Point(p.X, p.Y + 1),
                _ => new Point(p.X - 1, p.Y),
            };
        }

        public static int Distance(Point a, Point b) => Math.Abs(a.X - b.X) + Math.Abs(a.Y - b.Y);

        public static JArray Pos(int x, int y) => new JArray(x, y);

        /// <summary>FNV-1a (64 bits) in hex: the bot computes the same over the installed DLL to tell builds apart.</summary>
        public static string Fnv1a(byte[] bytes)
        {
            unchecked
            {
                ulong h = 0xcbf29ce484222325UL;
                foreach (byte b in bytes)
                {
                    h ^= b;
                    h *= 0x100000001b3UL;
                }
                return h.ToString("x16");
            }
        }
    }
}

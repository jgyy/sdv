// GET /data?name=...: the game's own data, in the shapes src/data/*.rs reads. Read from the loaded assets, so other
// mods' edits and new game versions come through.

using System;
using System.Collections.Generic;
using System.Linq;
using Newtonsoft.Json.Linq;
using StardewValley;
using StardewValley.Extensions;
using StardewValley.GameData.Crops;
using StardewValley.Locations;

namespace SdvBotBridge
{
    internal static class DataExport
    {
        /// <summary>The legendary fish: one spot each, never fished for by chance.</summary>
        private static readonly HashSet<string> Legendary = new HashSet<string> { "159", "160", "163", "682", "775", "898", "899", "900", "901", "902" };

        /// <summary>Raw game data as JSON: a sheet of strings, or (failing that) any data asset whatever its type
        /// (the shops' data is not strings).</summary>
        private static JObject Raw(string path)
        {
            try
            {
                return JObject.FromObject(Game1.content.Load<Dictionary<string, string>>(path));
            }
            catch (InvalidCastException)
            {
                var asset = Game1.content.Load<object>(path);
                var token = JToken.FromObject(asset, Newtonsoft.Json.JsonSerializer.CreateDefault(new Newtonsoft.Json.JsonSerializerSettings { ReferenceLoopHandling = Newtonsoft.Json.ReferenceLoopHandling.Ignore }));
                return token as JObject ?? new JObject { ["value"] = token };
            }
        }

        public static JObject Set(string name, string path = null)
        {
            return name switch
            {
                // (any of the game's text tables by asset name, e.g. Data/Events/Town: for looking things up)
                "raw" => Wrap(Raw(path ?? "")),
                "powers" => Wrap(JObject.FromObject(DataLoader.Powers(Game1.content))),
                "secret_notes" => Wrap(JObject.FromObject(DataLoader.SecretNotes(Game1.content))),
                "objects" => Objects(),
                "crops" => Crops(),
                "fish" => Fish(),
                "cooking" => Recipes(CraftingRecipe.cookingRecipes, true),
                "crafting" => Recipes(CraftingRecipe.craftingRecipes, false),
                "bundles" => new JObject { ["value"] = JObject.FromObject(Game1.netWorldState.Value.BundleData) },
                "villagers" => Villagers(),
                "tastes" => new JObject { ["value"] = JObject.FromObject(DataLoader.NpcGiftTastes(Game1.content)) },
                "monsters" => Monsters(),
                "museum" => Museum(),
                // (raw game data, for looking things up: what each shop sells, what each special order asks)
                "shops" => Wrap(JObject.FromObject(DataLoader.Shops(Game1.content))),
                // (where each fish bites within a place: the legendary ones have one stretch of water each)
                "locations" => Wrap(JObject.FromObject(DataLoader.Locations(Game1.content))),
                "quests" => Wrap(JObject.FromObject(DataLoader.Quests(Game1.content))),
                "mail" => Wrap(JObject.FromObject(DataLoader.Mail(Game1.content))),
                "special_orders" => Wrap(JObject.FromObject(DataLoader.SpecialOrders(Game1.content))),
                // (what each building costs, who builds it and on what condition)
                "buildings" => Wrap(JObject.FromObject(DataLoader.Buildings(Game1.content))),
                _ => Util.Error($"no data set called {name}"),
            };
        }

        private static JObject Wrap(JToken value) => new JObject { ["value"] = value };

        private static JObject Objects()
        {
            var prices = ShopPrices();
            var o = new JObject();
            foreach (var pair in Game1.objectData)
            {
                var d = pair.Value;
                o[pair.Key] = new JObject
                {
                    ["name"] = d.Name,
                    ["category"] = d.Category,
                    ["price"] = d.Price,
                    ["edibility"] = d.Edibility,
                    ["type"] = d.Type,
                    ["tags"] = new JArray(d.ContextTags ?? new List<string>()),
                    // (where it is sold and for how much: what a delivery asks for can sometimes simply be bought)
                    ["shops"] = prices.TryGetValue(pair.Key, out var shops) ? JObject.FromObject(shops) : new JObject(),
                };
            }
            return Wrap(o);
        }

        /// <summary>Where each object is sold and for how much: object id -> shop id -> price.</summary>
        private static Dictionary<string, Dictionary<string, int>> ShopPrices()
        {
            var prices = new Dictionary<string, Dictionary<string, int>>();
            foreach (var shop in DataLoader.Shops(Game1.content))
            {
                foreach (var item in shop.Value.Items ?? new List<StardewValley.GameData.Shops.ShopItemData>())
                {
                    string id = item.ItemId;
                    if (string.IsNullOrEmpty(id) || !id.StartsWith("(O)") || item.IsRecipe)
                        continue;
                    string bare = id.Substring(3);
                    int price = item.Price;
                    if (price < 0)
                    {
                        try
                        {
                            price = ItemRegistry.Create(id).salePrice();
                        }
                        catch (Exception)
                        {
                            continue;
                        }
                    }
                    // (what the counter really asks: the entry's own modifiers, then the shop's (Pierre doubles every
                    // price his list gives outright: sunflower seeds are listed at 100 and sold at 200))
                    try
                    {
                        float asked = price;
                        if (item.PriceModifiers != null && item.PriceModifiers.Count > 0)
                            asked = Utility.ApplyQuantityModifiers(asked, item.PriceModifiers, item.PriceModifierMode);
                        if (!item.IgnoreShopPriceModifiers && shop.Value.PriceModifiers != null && shop.Value.PriceModifiers.Count > 0)
                            asked = Utility.ApplyQuantityModifiers(asked, shop.Value.PriceModifiers, shop.Value.PriceModifierMode);
                        price = (int)Math.Round(asked);
                    }
                    catch (Exception)
                    {
                    }
                    if (!prices.TryGetValue(bare, out var byShop))
                        prices[bare] = byShop = new Dictionary<string, int>();
                    if (!byShop.ContainsKey(shop.Key) || byShop[shop.Key] > price)
                        byShop[shop.Key] = price;
                }
            }
            return prices;
        }

        private static JObject Crops()
        {
            var prices = ShopPrices();
            var o = new JObject();
            foreach (var pair in Game1.cropData)
            {
                var d = pair.Value;
                prices.TryGetValue(pair.Key, out var shops);
                o[pair.Key] = new JObject
                {
                    ["harvest"] = d.HarvestItemId,
                    ["seasons"] = new JArray(d.Seasons.Select(s => s.ToString().ToLowerInvariant())),
                    ["phases"] = new JArray(d.DaysInPhase),
                    ["regrow"] = d.RegrowDays,
                    ["min"] = d.HarvestMinStack,
                    ["max"] = d.HarvestMaxStack,
                    ["extra"] = d.ExtraHarvestChance,
                    ["scythe"] = d.HarvestMethod == HarvestMethod.Scythe,
                    ["trellis"] = d.IsRaised,
                    ["paddy"] = d.IsPaddyCrop,
                    ["shops"] = shops == null ? new JObject() : JObject.FromObject(shops),
                };
            }
            return Wrap(o);
        }

        private static JObject Fish()
        {
            // where each fish bites, from every location's fish list
            var haunts = new Dictionary<string, JArray>();
            foreach (var loc in DataLoader.Locations(Game1.content))
            {
                foreach (var spawn in loc.Value.Fish ?? new List<StardewValley.GameData.Locations.SpawnFishData>())
                {
                    string id = spawn.ItemId;
                    if (string.IsNullOrEmpty(id) || !id.StartsWith("(O)"))
                        continue;
                    string bare = id.Substring(3);
                    if (!haunts.TryGetValue(bare, out var list))
                        haunts[bare] = list = new JArray();
                    var h = new JObject { ["name"] = loc.Key };
                    if (spawn.Season.HasValue)
                        h["seasons"] = new JArray(spawn.Season.Value.ToString().ToLowerInvariant());
                    // where in the place it bites: the bobber's or the farmer's own stretch (a goby only at the
                    // foot of the forest's river, a legend only for one standing on its bank), and the part of the
                    // water its kind keeps to. A place's waters are tried in the order they are listed, and one
                    // with no bounds takes whatever the ones before it left ("River": not the lake)
                    JArray Rect(Microsoft.Xna.Framework.Rectangle r) => new JArray(r.X, r.Y, r.Width, r.Height);
                    if (spawn.BobberPosition.HasValue)
                        h["bobber"] = Rect(spawn.BobberPosition.Value);
                    if (spawn.PlayerPosition.HasValue)
                        h["player"] = Rect(spawn.PlayerPosition.Value);
                    if (spawn.FishAreaId != null && loc.Value.FishAreas != null)
                    {
                        var before = new JArray();
                        foreach (var area in loc.Value.FishAreas)
                        {
                            if (area.Key == spawn.FishAreaId)
                            {
                                if (area.Value.Position.HasValue)
                                    h["within"] = Rect(area.Value.Position.Value);
                                break;
                            }
                            if (area.Value.Position.HasValue)
                                before.Add(Rect(area.Value.Position.Value));
                        }
                        if (before.Count > 0)
                            h["outside"] = before;
                    }
                    if (spawn.MinDistanceFromShore > 0)
                        h["shore"] = spawn.MinDistanceFromShore;
                    list.Add(h);
                }
            }
            var o = new JObject();
            foreach (var pair in DataLoader.Fish(Game1.content))
            {
                string[] f = pair.Value.Split('/');
                var fish = new JObject { ["name"] = f[0], ["legendary"] = Legendary.Contains(pair.Key) };
                if (f.Length > 1 && f[1] == "trap")
                {
                    fish["trap"] = true;
                    fish["water"] = f.Length > 4 ? f[4] : "";
                }
                else if (f.Length > 12)
                {
                    fish["difficulty"] = int.TryParse(f[1], out int d) ? d : 0;
                    fish["behavior"] = f[2];
                    var times = new JArray();
                    string[] t = f[5].Split(' ', StringSplitOptions.RemoveEmptyEntries);
                    for (int i = 0; i + 1 < t.Length; i += 2)
                        times.Add(new JArray(int.Parse(t[i]), int.Parse(t[i + 1])));
                    fish["times"] = times;
                    fish["seasons"] = new JArray(f[6].Split(' ', StringSplitOptions.RemoveEmptyEntries));
                    fish["weather"] = f[7];
                    fish["min_level"] = int.TryParse(f[12], out int lvl) ? lvl : 0;
                }
                fish["locations"] = haunts.TryGetValue(pair.Key, out var where) ? where : new JArray();
                o[pair.Key] = fish;
            }
            return Wrap(o);
        }

        private static JObject Recipes(Dictionary<string, string> recipes, bool cooking)
        {
            var o = new JObject();
            foreach (var pair in recipes)
            {
                string[] f = pair.Value.Split('/');
                var ingredients = new JArray();
                string[] words = f[0].Split(' ', StringSplitOptions.RemoveEmptyEntries);
                for (int i = 0; i + 1 < words.Length; i += 2)
                    ingredients.Add(new JArray(words[i], int.TryParse(words[i + 1], out int n) ? n : 1));
                string[] yields = (f.Length > 2 ? f[2] : "").Split(' ', StringSplitOptions.RemoveEmptyEntries);
                var r = new JObject
                {
                    ["ingredients"] = ingredients,
                    ["yields"] = yields.Length > 0 ? yields[0] : "",
                    ["count"] = yields.Length > 1 && int.TryParse(yields[1], out int c) ? c : 1,
                };
                if (cooking)
                {
                    r["unlock"] = f.Length > 3 ? f[3] : "";
                }
                else
                {
                    r["big"] = f.Length > 3 && f[3] == "true";
                    r["unlock"] = f.Length > 4 ? f[4] : "";
                }
                o[pair.Key] = r;
            }
            return Wrap(o);
        }

        private static JObject Villagers()
        {
            var o = new JObject();
            foreach (var pair in Game1.characterData)
            {
                var d = pair.Value;
                o[pair.Key] = new JObject
                {
                    ["birth_season"] = d.BirthSeason?.ToString().ToLowerInvariant(),
                    ["birth_day"] = d.BirthDay,
                    ["romance"] = d.CanBeRomanced,
                    ["perfection"] = d.PerfectionScore && !GameStateQuery.IsImmutablyFalse(d.CanSocialize),
                };
            }
            return Wrap(o);
        }

        private static JObject Monsters()
        {
            var o = new JObject();
            foreach (var pair in DataLoader.MonsterSlayerQuests(Game1.content))
                o[pair.Key] = new JObject { ["targets"] = new JArray(pair.Value.Targets ?? new List<string>()), ["count"] = pair.Value.Count };
            return Wrap(o);
        }

        private static JObject Museum()
        {
            var ids = ItemRegistry.GetObjectTypeDefinition().GetAllData().Where(d => LibraryMuseum.IsItemSuitableForDonation(d.QualifiedItemId, false)).Select(d => d.ItemId);
            return Wrap(new JArray(ids));
        }
    }
}

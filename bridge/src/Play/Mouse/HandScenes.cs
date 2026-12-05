// Scenes out in the world: the thing picked on the toolbar, the pointer on the tile, villager or animal it is for, and
// the click. (A tool aims where the action says, not where the pointer is.)

using System.Collections.Generic;
using System.Linq;
using Microsoft.Xna.Framework;
using Newtonsoft.Json.Linq;
using StardewValley;
using StardewValley.Buildings;
using StardewValley.Monsters;
using StardewValley.Objects;
using StardewValley.Tools;

namespace SdvBotBridge
{
    internal static partial class Scenes
    {
        /// <summary>Monsters this near (tiles) leave no time for a show.</summary>
        private const int Danger = 5;
        /// <summary>The glide to someone who may walk off is kept short.</summary>
        private const double Quick = 130;

        private static IEnumerable<Beat> UseTool(JObject body)
        {
            int slot = Util.Int(body, "slot", -1), x = Util.Int(body, "x"), y = Util.Int(body, "y");
            if (slot < 0 || slot >= P.Items.Count || !(P.Items[slot] is Tool))
                return null;
            // a fight: the click is shown where it lands, the swing is not kept waiting
            if (Game1.currentLocation.characters.OfType<Monster>().Any(m => m.Health > 0 && Util.Distance(m.TilePoint, P.TilePoint) <= Danger))
            {
                Actions.Select(slot);
                Pointer.Move(Tile(x, y)());
                Pointer.Click(false);
                return null;
            }
            return Swing(body, slot, x, y);
        }

        private static IEnumerable<Beat> Swing(JObject body, int slot, int x, int y)
        {
            foreach (var b in Pick(slot))
                yield return b;
            foreach (var b in ClickThenRun(body, Tile(x, y)))
                yield return b;
        }

        private static IEnumerable<Beat> Interact(JObject body)
        {
            int x = Util.Int(body, "x"), y = Util.Int(body, "y");
            if (body["slot"] != null)
                foreach (var b in Pick(Util.Int(body, "slot", -1)))
                    yield return b;
            var who = Standing(x, y);
            foreach (var b in ClickThenRun(body, who != null ? Body(who) : Tile(x, y), true, who != null ? Quick : 380))
                yield return b;
        }

        private static IEnumerable<Beat> Place(JObject body)
        {
            foreach (var b in Pick(Util.Int(body, "slot", -1)))
                yield return b;
            foreach (var b in ClickThenRun(body, Tile(Util.Int(body, "x"), Util.Int(body, "y"))))
                yield return b;
        }

        private static IEnumerable<Beat> Choose(JObject body)
        {
            foreach (var b in Pick(Util.Int(body, "slot", -1), false))
                yield return b;
            Show.Result = Show.Run(body);
        }

        /// <summary>Taken in hand with one request, eaten with the next (see Hands.Eat): the first is the pick, the
        /// second the click.</summary>
        private static IEnumerable<Beat> Eat(JObject body)
        {
            int slot = Util.Int(body, "slot", -1);
            if (P.CurrentToolIndex != slot)
            {
                foreach (var b in Pick(slot, false))
                    yield return b;
            }
            else
            {
                foreach (var b in Click(Body(P), true))
                    yield return b;
            }
            Show.Result = Show.Run(body);
        }

        private static IEnumerable<Beat> Use(JObject body)
        {
            foreach (var b in Pick(Util.Int(body, "slot", -1), false))
                yield return b;
            foreach (var b in ClickThenRun(body, Body(P), true))
                yield return b;
        }

        private static IEnumerable<Beat> Pet(JObject body)
        {
            int x = Util.Int(body, "x"), y = Util.Int(body, "y");
            var who = Standing(x, y);
            return ClickThenRun(body, who != null ? Body(who) : Tile(x, y), true, Quick);
        }

        private static IEnumerable<Beat> Mount(JObject body)
        {
            var horse = Livestock.FindHorse();
            return horse == null || horse.currentLocation != Game1.currentLocation ? null : ClickThenRun(body, Body(horse), true, Quick);
        }

        private static IEnumerable<Beat> ClickSelf(JObject body) => ClickThenRun(body, Body(P), true);

        private static IEnumerable<Beat> Television(JObject body)
        {
            var tv = Game1.currentLocation.furniture.OfType<TV>().FirstOrDefault();
            if (tv == null)
                return null;
            var box = tv.GetBoundingBox();
            return ClickThenRun(body, () => OnMap(new Vector2(box.Center.X, box.Center.Y)), true);
        }

        private static IEnumerable<Beat> FestivalClick(JObject body) => ClickThenRun(body, Tile(Util.Int(body, "x"), Util.Int(body, "y")), true);

        /// <summary>The pointer out over the water, the button pressed; the rod shows it held while it charges.</summary>
        private static IEnumerable<Beat> Cast(JObject body)
        {
            foreach (var b in Pick(Util.Int(body, "slot", -1)))
                yield return b;
            int dir = Util.Int(body, "dir", -1);
            var ahead = P.TilePoint;
            for (int i = 0; i < 3; i++)
                ahead = Util.Step(ahead, dir >= 0 ? dir : P.FacingDirection);
            yield return Beat.Glide(Tile(ahead.X, ahead.Y));
            Pointer.Press(false);
            Show.Result = Show.Run(body);
            yield return Beat.Wait(50);
        }

        /// <summary>Each machine in reach that has something to give or can take a load is clicked, the load picked
        /// first; the tending itself is then done in one go.</summary>
        private static IEnumerable<Beat> Tend(JObject body)
        {
            var loc = Game1.currentLocation;
            var feeds = body["feeds"] as JObject ?? new JObject();
            foreach (var v in Works.Around().ToList())
            {
                if (!loc.objects.TryGetValue(v, out var o) || !Works.Machine(o))
                    continue;
                bool ready = o.readyForHarvest.Value && o.heldObject.Value != null;
                int load = ready || o.heldObject.Value != null || o.MinutesUntilReady > 0 ? -1
                    : (feeds[o.Name] as JArray ?? new JArray()).Select(t => Works.SlotOf((string)t)).FirstOrDefault(s => s >= 0, -1);
                if (!ready && load < 0)
                    continue;
                foreach (var b in Pick(load))
                    yield return b;
                foreach (var b in Click(Tile((int)v.X, (int)v.Y), true, 220))
                    yield return b;
            }
            Show.Result = Show.Run(body);
        }

        private static IEnumerable<Beat> Till(JObject body)
        {
            foreach (var b in Pick(Util.Int(body, "slot", -1)))
                yield return b;
            yield return Beat.Glide(Tile(Util.Int(body, "x"), Util.Int(body, "y")));
            Pointer.Press(false);
            yield return Beat.Wait(180);
            Pointer.Release();
            Show.Result = Show.Run(body);
        }

        /// <summary>One thing after another set down, a click a tile.</summary>
        private static IEnumerable<Beat> SetDown(JObject body)
        {
            string id = Util.Str(body, "id");
            var tiles = (body["tiles"] as JArray ?? new JArray()).ToList();
            if (tiles.Count == 0 || Works.SlotOf(id) < 0)
                return null;
            return OneByOne(body, id, tiles);
        }

        private static IEnumerable<Beat> OneByOne(JObject body, string id, List<JToken> tiles)
        {
            int placed = 0;
            var refused = new JArray();
            JObject answer = null;
            for (int i = 0; i < tiles.Count; i++)
            {
                int slot = Works.SlotOf(id);
                if (slot < 0)
                    break;
                foreach (var b in Pick(slot))
                    yield return b;
                foreach (var b in Click(Tile((int)tiles[i][0], (int)tiles[i][1]), false, 200))
                    yield return b;
                answer = Show.Run(Part(body, ("tiles", new JArray { tiles[i].DeepClone() })));
                if (Refused(answer))
                    break;
                placed += Count(answer, "placed");
                foreach (var t in answer["refused"] as JArray ?? new JArray())
                    refused.Add(t.DeepClone());
                // (the action puts the hand away after each: taken up again while there are more to set)
                if (i + 1 < tiles.Count && P.Items[slot]?.QualifiedItemId == id)
                    Actions.Select(slot);
            }
            Show.Result = answer == null ? Show.Run(body)
                : Refused(answer) && placed == 0 ? answer
                : new JObject { ["status"] = "ok", ["placed"] = placed, ["refused"] = refused, ["left"] = P.Items.CountId(id) };
        }

        /// <summary>The empty troughs clicked with the hay, then filled.</summary>
        private static IEnumerable<Beat> Feed(JObject body)
        {
            if (!(Game1.currentLocation is AnimalHouse house))
                return null;
            int hay = P.Items.CountId("(O)178");
            int wanted = System.Math.Min(System.Math.Min(hay, house.animalsThatLiveHere.Count - house.numberOfObjectsWithName("Hay")), 10);
            var layer = house.Map.GetLayer("Back");
            var troughs = new List<Point>();
            for (int y = 0; y < layer.LayerHeight && troughs.Count < wanted; y++)
                for (int x = 0; x < layer.LayerWidth && troughs.Count < wanted; x++)
                    if (house.doesTileHaveProperty(x, y, "Trough", "Back") != null && !house.objects.ContainsKey(new Vector2(x, y)))
                        troughs.Add(new Point(x, y));
            return troughs.Count == 0 ? null : FillTroughs(body, troughs);
        }

        private static IEnumerable<Beat> FillTroughs(JObject body, List<Point> troughs)
        {
            foreach (var b in Pick(Works.SlotOf("(O)178")))
                yield return b;
            foreach (var t in troughs)
                foreach (var b in Click(Tile(t.X, t.Y), false, 200))
                    yield return b;
            Show.Result = Show.Run(body);
        }
    }
}

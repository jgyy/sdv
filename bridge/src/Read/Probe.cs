// GET /probe?location=&x=&y=: what stops a farmer standing on a tile. The bot's map is built tile by tile from the
// game's passability, objects and bushes; a walk can still jam on something it does not see (one step short of the
// island's south-east, fifty-five times). This asks the game itself: does a farmer's box on that tile collide, and
// with what there is to collide with on it.

using System.Linq;
using Microsoft.Xna.Framework;
using Newtonsoft.Json.Linq;
using StardewValley;
using xTile.Dimensions;

namespace SdvBotBridge
{
    internal static class Probe
    {
        public static JObject At(string name, string xs, string ys)
        {
            if (!StardewModdingAPI.Context.IsWorldReady)
                return Util.Error("no save is loaded");
            var loc = string.IsNullOrEmpty(name) ? Game1.currentLocation : Game1.getLocationFromName(name);
            if (loc == null)
                return Util.Error($"no location called {name}");
            if (!int.TryParse(xs, out int x) || !int.TryParse(ys, out int y))
                return Util.Error("x and y are wanted");
            var P = Game1.player;
            // (a farmer's feet on the tile, as the game boxes them)
            var box = new Microsoft.Xna.Framework.Rectangle(x * 64 + 8, y * 64 + 16, 48, 32);
            var tile = new Vector2(x, y);
            string Prop(string layer, string key) => loc.doesTileHaveProperty(x, y, key, layer);
            var o = new JObject
            {
                ["status"] = "ok",
                ["location"] = loc.NameOrUniqueName,
                ["colliding"] = loc.isCollidingPosition(box, Game1.viewport, true, 0, false, P),
                ["passable"] = loc.isTilePassable(new Location(x, y), Game1.viewport),
                ["on_map"] = loc.isTileOnMap(tile),
                ["back"] = loc.getTileIndexAt(x, y, "Back"),
                ["buildings"] = loc.getTileIndexAt(x, y, "Buildings"),
                ["front"] = loc.getTileIndexAt(x, y, "Front"),
                ["back_passable"] = Prop("Back", "Passable"),
                ["buildings_passable"] = Prop("Buildings", "Passable"),
                ["water"] = loc.isWaterTile(x, y),
                ["object"] = loc.objects.TryGetValue(tile, out var obj) ? obj.QualifiedItemId + " " + obj.Name : null,
                ["feature"] = loc.terrainFeatures.TryGetValue(tile, out var tf) ? tf.GetType().Name : null,
                ["large"] = new JArray(loc.largeTerrainFeatures.Where(f => f.getBoundingBox().Intersects(box)).Select(f => f.GetType().Name)),
                ["characters"] = new JArray(loc.characters.Where(c => c.GetBoundingBox().Intersects(box)).Select(c => c.Name)),
                ["furniture"] = new JArray(loc.furniture.Where(f => f.GetBoundingBox().Intersects(box)).Select(f => f.Name)),
                ["buildings_here"] = new JArray(loc.buildings.Where(b => b.intersects(box)).Select(b => b.buildingType.Value)),
            };
            return o;
        }
    }
}

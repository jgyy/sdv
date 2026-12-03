// The HUD's gold. The game's box and dial have eight places, so a purse of a hundred million or more rolls over in
// the box (the full sum is still there to spend). Here the box is drawn two places wider, out to the left, and its dial
// given ten places, so every digit of the purse shows, up to the most gold the game can hold (2,147,483,647: ten
// places). Leading zeros are not drawn, so a smaller purse reads as it always did, in a longer box.
//
// GET /sprite?x=&y=&w=&h= hands back a piece of the game's cursors sheet as a PNG (base64), to look at the box's art.

using System;
using System.IO;
using HarmonyLib;
using Microsoft.Xna.Framework;
using Microsoft.Xna.Framework.Graphics;
using Newtonsoft.Json.Linq;
using StardewValley;
using StardewValley.BellsAndWhistles;
using StardewValley.Menus;

namespace SdvBotBridge
{
    internal static class Hud
    {
        /// <summary>Places on the game's own dial, and on the HUD's here.</summary>
        private const int GameDigits = 8;
        private const int Digits = 10;
        /// <summary>How far apart the dial's places are drawn (pixels on screen, as the game draws them), and the same
        /// on the sprite sheet (drawn four times over).</summary>
        private const float Place = 24f;
        private const int SheetPlace = 6;
        /// <summary>The gold box on the cursors sheet: its whole, its left edge before the first place, and a place's
        /// width of its inner panel from the middle of the eight, repeated for the two new places.</summary>
        private static readonly Rectangle Box = new Rectangle(340, 472, 65, 17);
        private const int LeftEdge = 10;
        private static readonly Rectangle Slot = new Rectangle(340 + LeftEdge + 3 * SheetPlace, 472, SheetPlace, 17);

        private static System.Reflection.MethodInfo updatePosition;

        public static void Patch(Harmony harmony)
        {
            updatePosition = AccessTools.Method(typeof(DayTimeMoneyBox), "updatePosition");
            var box = AccessTools.Method(typeof(DayTimeMoneyBox), nameof(DayTimeMoneyBox.drawMoneyBox));
            if (box != null)
                harmony.Patch(box, prefix: new HarmonyMethod(typeof(Hud), nameof(DrawMoneyBox)));
        }

        /// <summary>The game's drawMoneyBox, two places wider: the box's left edge moved out by two places, two
        /// places of its panel laid in, then the rest of the box where it always was; the dial with ten places over it.</summary>
        private static bool DrawMoneyBox(DayTimeMoneyBox __instance, SpriteBatch b, int overrideX, int overrideY)
        {
            try
            {
                updatePosition?.Invoke(__instance, null);
                Vector2 origin = overrideY == -1 ? __instance.position : new Vector2(overrideX != -1 ? overrideX : __instance.position.X, overrideY - 172);
                bool shaking = __instance.moneyShakeTimer > 0;
                int dx = shaking ? Game1.random.Next(-3, 4) : 0;
                int dy = shaking ? Game1.random.Next(-3, 4) : 0;
                int extra = Digits - GameDigits;
                Vector2 at = origin + new Vector2(28 + dx, 172 + dy);
                Vector2 left = at - new Vector2(Place * extra, 0);
                b.Draw(Game1.mouseCursors, left, new Rectangle(Box.X, Box.Y, LeftEdge, Box.Height), Color.White, 0f, Vector2.Zero, 4f, SpriteEffects.None, 0.9f);
                for (int k = 0; k < extra; k++)
                    b.Draw(Game1.mouseCursors, left + new Vector2(LeftEdge * 4 + k * Place, 0), Slot, Color.White, 0f, Vector2.Zero, 4f, SpriteEffects.None, 0.9f);
                b.Draw(Game1.mouseCursors, at + new Vector2(LeftEdge * 4, 0), new Rectangle(Box.X + LeftEdge, Box.Y, Box.Width - LeftEdge, Box.Height), Color.White, 0f, Vector2.Zero, 4f, SpriteEffects.None, 0.9f);
                var dial = __instance.moneyDial;
                if (dial.numDigits < Digits)
                    dial.numDigits = Digits;
                dial.draw(b, origin + new Vector2(68 + dx - Place * (dial.numDigits - GameDigits), 196 + dy), Game1.player.Money);
                if (shaking)
                    __instance.moneyShakeTimer -= Game1.currentGameTime.ElapsedGameTime.Milliseconds;
                return false;
            }
            catch (Exception)
            {
                // (anything amiss: the game's own box, eight places)
                return true;
            }
        }

        /// <summary>A piece of the cursors sheet as a PNG, base64.</summary>
        public static JObject Sprite(string xs, string ys, string ws, string hs)
        {
            if (!int.TryParse(xs, out int x) || !int.TryParse(ys, out int y) || !int.TryParse(ws, out int w) || !int.TryParse(hs, out int h) || w <= 0 || h <= 0 || w > 512 || h > 512)
                return Util.Error("x, y, w and h, please (w and h up to 512)");
            var sheet = Game1.mouseCursors;
            if (sheet == null || x < 0 || y < 0 || x + w > sheet.Width || y + h > sheet.Height)
                return Util.Error("outside the sheet");
            var pixels = new Color[w * h];
            sheet.GetData(0, new Rectangle(x, y, w, h), pixels, 0, pixels.Length);
            using var piece = new Texture2D(Game1.graphics.GraphicsDevice, w, h);
            piece.SetData(pixels);
            using var png = new MemoryStream();
            piece.SaveAsPng(png, w, h);
            return new JObject { ["status"] = "ok", ["png"] = Convert.ToBase64String(png.ToArray()) };
        }
    }
}

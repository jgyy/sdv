// The mouse the player is seen to use. Nothing here clicks the game: it is a pointer that moves, shows which button is
// down and what is being dragged, while the actions themselves go through their usual code (see Show).
//
// The game is told the mouse is where the pointer is (one Harmony postfix on the input state's GetMouseState: the
// position only, never a button), so its own hover highlights, tooltips and cursor icons follow. A click of the
// player's real mouse takes over: it lands where that mouse is, and the pointer stands aside until the mouse has been
// still for a few seconds. (Moving it alone changes nothing: someone watching brushes past the window.) The pointer is
// only there while a bot is talking to the bridge, so a game played by hand afterwards is left alone.

using System;
using System.Collections.Generic;
using System.Diagnostics;
using HarmonyLib;
using Microsoft.Xna.Framework;
using Microsoft.Xna.Framework.Graphics;
using Microsoft.Xna.Framework.Input;
using StardewModdingAPI;
using StardewModdingAPI.Events;
using StardewValley;
using StardewValley.Mods;

namespace SdvBotBridge
{
    internal static class Pointer
    {
        /// <summary>The bot asked to be watched playing ("configure": {"human": true}).</summary>
        public static bool On;

        /// <summary>Where the pointer is, in the window's own pixels.</summary>
        private static Vector2 at;
        private static bool placed;
        private static bool leftDown, rightDown;
        /// <summary>The button of the last click, and when it was let go.</summary>
        private static bool lastRight;
        private static double clickedAt = -10000;
        private static readonly List<(Vector2 at, double since, bool right)> ripples = new List<(Vector2, double, bool)>();
        /// <summary>What is being dragged, and the slot (UI pixels) it was taken from.</summary>
        private static Item carried;
        private static Rectangle? takenFrom;
        private static readonly Stopwatch clock = Stopwatch.StartNew();
        /// <summary>The player's real mouse as last seen, and until when it has the say.</summary>
        private static Point real;
        private static double userUntil;
        /// <summary>The cursor icon the game chose for what is under the pointer (a hand, a speech bubble).</summary>
        private static int icon;

        private const double RippleMs = 280, GlyphMs = 260, UserMs = 3000;
        /// <summary>A bot not heard for this long has gone: the pointer goes with it.</summary>
        private const int BotGoneMs = 5000;

        private static double Now => clock.Elapsed.TotalMilliseconds;

        public static Vector2 At
        {
            get
            {
                if (!placed)
                {
                    var window = Game1.game1.Window.ClientBounds;
                    at = new Vector2(window.Width / 2f, window.Height / 2f);
                    placed = true;
                }
                return at;
            }
        }

        /// <summary>The pointer in the menus' coordinates.</summary>
        public static Point Ui => new Point((int)(At.X / Game1.options.uiScale), (int)(At.Y / Game1.options.uiScale));

        public static void Move(Vector2 to)
        {
            var window = Game1.game1.Window.ClientBounds;
            at = new Vector2(Math.Clamp(to.X, 4f, Math.Max(4f, window.Width - 24f)), Math.Clamp(to.Y, 4f, Math.Max(4f, window.Height - 24f)));
            placed = true;
        }

        public static void Press(bool right)
        {
            if (right)
                rightDown = true;
            else
                leftDown = true;
            lastRight = right;
            ripples.Add((At, Now, right));
        }

        public static void Release()
        {
            if (leftDown || rightDown)
                clickedAt = Now;
            leftDown = rightDown = false;
            carried = null;
            takenFrom = null;
        }

        /// <summary>A click with no time for a show: seen, never waited for.</summary>
        public static void Click(bool right)
        {
            Press(right);
            Release();
        }

        public static void Carry(Item item, Rectangle? from)
        {
            carried = item;
            takenFrom = from;
        }

        public static void Patch(Harmony harmony)
        {
            try
            {
                var input = Game1.input.GetType();
                var state = AccessTools.DeclaredMethod(input, "GetMouseState") ?? AccessTools.Method(input, "GetMouseState");
                harmony.Patch(state, postfix: new HarmonyMethod(typeof(Pointer), nameof(MouseStatePostfix)));
                var draw = AccessTools.Method(typeof(Game1), nameof(Game1.drawMouseCursor));
                harmony.Patch(draw, prefix: new HarmonyMethod(typeof(Pointer), nameof(CursorPrefix)));
            }
            catch (Exception ex)
            {
                ModEntry.Log.Log($"the game's own hover will not follow the pointer: {ex.Message}", LogLevel.Warn);
            }
        }

        /// <summary>Is the pointer the mouse right now?</summary>
        private static bool Driving => On && Context.IsWorldReady && Game1.currentMinigame == null && Now >= userUntil
            && (Show.Busy || ModEntry.Instance.Waiting || ModEntry.Instance.HeardWithin(BotGoneMs));

        private static void MouseStatePostfix(ref MouseState __result)
        {
            if (!On)
                return;
            var now = new Point(__result.X, __result.Y);
            bool pressed = __result.LeftButton == ButtonState.Pressed || __result.RightButton == ButtonState.Pressed;
            // (a click takes the mouse; while it has it, moving keeps it)
            if (pressed || (Now < userUntil && (Math.Abs(now.X - real.X) > 6 || Math.Abs(now.Y - real.Y) > 6)))
                userUntil = Now + UserMs;
            real = now;
            if (!Driving)
                return;
            var p = At;
            __result = new MouseState((int)p.X, (int)p.Y, __result.ScrollWheelValue, __result.LeftButton, __result.MiddleButton,
                __result.RightButton, __result.XButton1, __result.XButton2);
        }

        /// <summary>The game places its tooltips by where the mouse was at the last update, which it notes only while its
        /// window has the focus: noted here after each update (the position only, the buttons as they were).</summary>
        public static void Settle()
        {
            if (!Driving)
                return;
            var was = Game1.oldMouseState;
            var p = At;
            Game1.oldMouseState = new MouseState((int)p.X, (int)p.Y, was.ScrollWheelValue, was.LeftButton, was.MiddleButton, was.RightButton, was.XButton1, was.XButton2);
        }

        private static void CursorPrefix()
        {
            icon = Game1.mouseCursor;
        }

        /// <summary>The pointer, its clicks and what it drags, over everything else on screen: drawn right after the
        /// game's own cursor, in the menus' layer (what is drawn at the frame's end lies under that layer).</summary>
        public static void Draw(object sender, RenderedStepEventArgs e)
        {
            if (e.Step != RenderSteps.Overlays || !Driving)
                return;
            var b = e.SpriteBatch;
            // (the batch is in the world's zoom or the menus' scale: the pointer keeps one size on screen in either)
            float scale = Game1.uiMode ? Game1.options.uiScale : Game1.options.zoomLevel;
            float k = Game1.options.uiScale / scale;
            var p = At / scale;
            double now = Now;

            if (takenFrom is Rectangle slot)
            {
                float u = Game1.options.uiScale / scale;
                b.Draw(Game1.staminaRect, new Rectangle((int)(slot.X * u), (int)(slot.Y * u), (int)(slot.Width * u), (int)(slot.Height * u)), Color.Black * 0.35f);
            }

            ripples.RemoveAll(r => now - r.since > RippleMs);
            foreach (var (where, since, right) in ripples)
            {
                float age = (float)((now - since) / RippleMs);
                Ring(b, where / scale, (8f + 26f * age) * k, (right ? Color.DeepSkyBlue : Color.Gold) * (1f - age), 5f * k);
            }

            // the rod's cast and its minigame hold the button down: shown as held
            bool left = leftDown || Fishing.Hold;
            bool held = left || rightDown;

            carried?.drawInMenu(b, p + new Vector2(6f, 6f) * k, 0.75f * k);

            int sprite = Game1.activeClickableMenu == null ? Math.Max(0, icon) : 0;
            b.Draw(Game1.mouseCursors, p, Game1.getSourceRectForStandardTileSheet(Game1.mouseCursors, sprite, 16, 16), Color.White,
                0f, Vector2.Zero, (held ? 3.6f : 4f) * k, SpriteEffects.None, 1f);

            if (held || now - clickedAt < GlyphMs)
                Mouse(b, p + new Vector2(40f, 44f) * k, k, held ? left : !lastRight, held ? rightDown : lastRight);
        }

        private static void Ring(SpriteBatch b, Vector2 centre, float radius, Color colour, float dot)
        {
            const int Dots = 20;
            for (int i = 0; i < Dots; i++)
            {
                double a = i * Math.PI * 2 / Dots;
                var v = centre + new Vector2((float)Math.Cos(a), (float)Math.Sin(a)) * radius;
                b.Draw(Game1.staminaRect, new Rectangle((int)(v.X - dot / 2), (int)(v.Y - dot / 2), (int)dot, (int)dot), colour);
            }
        }

        /// <summary>A little mouse beside the pointer, the button in use lit.</summary>
        private static void Mouse(SpriteBatch b, Vector2 corner, float k, bool left, bool right)
        {
            Rectangle Part(float x, float y, float w, float h) => new Rectangle((int)(corner.X + x * k), (int)(corner.Y + y * k), (int)(w * k), (int)(h * k));
            b.Draw(Game1.staminaRect, Part(-2, -2, 28, 38), Color.Black * 0.8f);
            b.Draw(Game1.staminaRect, Part(0, 0, 24, 34), Color.White * 0.95f);
            b.Draw(Game1.staminaRect, Part(0, 0, 11, 15), left ? Color.Gold : Color.LightGray);
            b.Draw(Game1.staminaRect, Part(13, 0, 11, 15), right ? Color.DeepSkyBlue : Color.LightGray);
            b.Draw(Game1.staminaRect, Part(0, 15, 24, 2), Color.Black * 0.6f);
        }
    }
}

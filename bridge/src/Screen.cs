// The picture at the size of the window it is drawn in.
//
// A game set to "windowed borderless" is a full-screen window, and the game takes such a window to be as large as the
// screen: going full screen it notes the display's size as the size it prefers, and from then on lays out and draws
// its picture (the back buffer, every viewport, the menus' places) for that, whatever the window comes to be. On a
// MacBook with a camera notch the window comes to be shorter: macOS keeps a full-screen window below the notch (2056
// x 1290 on a screen of 2056 x 1329), and takes seconds to bring it there. So the picture was drawn for rows the
// window does not have and its top was cut off by the difference (the clock's upper edge gone), and the mouse was off
// by as much: the game's pointer was drawn above the real one.
//
// So the window itself is asked (SDL) after every frame's updates, and once it has kept a size for a moment, a
// full-screen picture preferred at another size is set to the window's, the game's own way: the size it prefers,
// then what it does when a window is resized. Left alone: a window with a frame (the game follows its size by
// itself) and a full screen of a chosen resolution ("Fullscreen", where the screen is switched to the picture's size).

using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using Microsoft.Xna.Framework;
using Newtonsoft.Json.Linq;
using StardewModdingAPI;
using StardewValley;

namespace SdvBotBridge
{
    internal static class Screen
    {
        [DllImport(Speed.Sdl, EntryPoint = "SDL_GetWindowSize")]
        private static extern void SdlSize(IntPtr window, out int w, out int h);

        [DllImport(Speed.Sdl, EntryPoint = "SDL_GetWindowFlags")]
        private static extern uint SdlFlags(IntPtr window);

        /// <summary>SDL's flags of a window that is not to be seen (hidden, minimized): its size says nothing.</summary>
        private const uint Unseen = 0x8 | 0x40;
        /// <summary>Milliseconds a window must have kept its size before the picture is set to it (on its way into the
        /// full screen it grows through others).</summary>
        private const int SettledMs = 250;
        /// <summary>Milliseconds the game is given to resize (it does at a moment of its own) before it is asked again.</summary>
        private const int AgainMs = 1000;
        /// <summary>Set again within this many milliseconds, something else is setting the preferred size back ...</summary>
        private const int SoonMs = 2000;
        /// <summary>... and after this many times in a row that fight is given up.</summary>
        private const int Fights = 5;

        /// <summary>The window's size as last asked, and since when it has been that.</summary>
        private static int seenW, seenH;
        private static readonly Stopwatch seen = new Stopwatch();
        /// <summary>Since the game was last asked to resize.</summary>
        private static readonly Stopwatch asked = new Stopwatch();
        /// <summary>Since the preferred size was last set, and how often in a row that was soon after the time before.</summary>
        private static readonly Stopwatch since = new Stopwatch();
        private static int soon;
        /// <summary>Times the preferred size was set to the window's.</summary>
        private static int fits;
        /// <summary>Given up: the picture is the game's business again.</summary>
        private static bool off;

        /// <summary>The picture's size: what is drawn, and where the mouse can be.</summary>
        public static Point Size
        {
            get
            {
                var device = Game1.graphics?.GraphicsDevice;
                if (device != null)
                    return new Point(device.PresentationParameters.BackBufferWidth, device.PresentationParameters.BackBufferHeight);
                var window = Game1.game1.Window.ClientBounds;
                return new Point(window.Width, window.Height);
            }
        }

        /// <summary>The size of the game's window, when it is a full-screen window that is to be seen (not one with a
        /// frame, nor a screen switched to the picture's resolution).</summary>
        private static bool FullScreenWindow(out int w, out int h)
        {
            w = h = 0;
            var graphics = Game1.graphics;
            if (graphics?.GraphicsDevice == null || !graphics.IsFullScreen || graphics.HardwareModeSwitch)
                return false;
            Speed.ResolveSdl();
            IntPtr window = Game1.game1.Window.Handle;
            if ((SdlFlags(window) & Unseen) != 0)
                return false;
            SdlSize(window, out w, out h);
            return w > 0 && h > 0;
        }

        /// <summary>After a frame's updates: a full-screen picture that is not its window's size is set to it.</summary>
        public static void Fit()
        {
            if (off)
                return;
            try
            {
                if (!FullScreenWindow(out int w, out int h))
                {
                    seen.Reset();
                    return;
                }
                if (!seen.IsRunning || w != seenW || h != seenH)
                {
                    seenW = w;
                    seenH = h;
                    seen.Restart();
                }
                if (seen.ElapsedMilliseconds < SettledMs)
                    return;
                var graphics = Game1.graphics;
                var picture = Size;
                if (graphics.PreferredBackBufferWidth == w && graphics.PreferredBackBufferHeight == h)
                {
                    // asked for and not done yet: the game resizes at a moment of its own, and may have missed one
                    if ((picture.X != w || picture.Y != h) && (!asked.IsRunning || asked.ElapsedMilliseconds >= AgainMs))
                    {
                        Game1.game1.refreshWindowSettings();
                        asked.Restart();
                    }
                    return;
                }
                soon = since.IsRunning && since.ElapsedMilliseconds < SoonMs ? soon + 1 : 0;
                since.Restart();
                if (soon >= Fights)
                {
                    off = true;
                    ModEntry.Log.Log($"the picture's size keeps being set back ({graphics.PreferredBackBufferWidth} x {graphics.PreferredBackBufferHeight}) from its window's ({w} x {h}): left as the game has it", LogLevel.Warn);
                    return;
                }
                // as the game does when it goes full screen, with the window's real size for the one it supposes
                var was = new Point(graphics.PreferredBackBufferWidth, graphics.PreferredBackBufferHeight);
                graphics.PreferredBackBufferWidth = w;
                graphics.PreferredBackBufferHeight = h;
                Game1.game1.refreshWindowSettings();
                asked.Restart();
                fits++;
                ModEntry.Log.Log($"the picture ({was.X} x {was.Y}) is set to its window's size ({w} x {h}): a full-screen window is not always as large as the screen (on a MacBook it ends below the notch)", fits == 1 ? LogLevel.Info : LogLevel.Trace);
            }
            catch (Exception ex)
            {
                off = true;
                ModEntry.Log.Log($"the picture is left at the game's own size: {ex.GetType().Name}: {ex.Message}", LogLevel.Warn);
            }
        }

        /// <summary>The window and the picture drawn in it, for whoever wonders why the two differ.</summary>
        public static JObject Report()
        {
            var picture = Size;
            bool full = FullScreenWindow(out int w, out int h);
            var graphics = Game1.graphics;
            return new JObject
            {
                ["ok"] = true,
                ["picture"] = new JArray(picture.X, picture.Y),
                ["preferred"] = graphics == null ? null : new JArray(graphics.PreferredBackBufferWidth, graphics.PreferredBackBufferHeight),
                ["window"] = full ? new JArray(w, h) : null,
                ["full_screen"] = graphics?.IsFullScreen ?? false,
                ["switched"] = graphics?.HardwareModeSwitch ?? false,
                ["fits"] = fits,
                ["fitting"] = !off,
            };
        }
    }
}

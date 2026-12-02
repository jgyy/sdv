// The Saloon's arcade machine, "Journey of the Prairie King", played by the bridge itself: a twin-stick shooter needs
// an answer every frame, so the choice is made here, inside the game's update, not by the bot over HTTP. The bot walks
// to the machine, starts the game and turns this on ("arcade" action), then waits for the machine to let go.
//
// How a frame is played: the game reads its keys in AbigailGame._UpdateInput; a postfix there replaces what the
// keyboard held with the autopilot's keys. The stick moves the cowboy where no monster or bullet can reach him soonest
// (each way and standing still are tried twenty frames ahead against monsters that run straight at him and bullets
// that fly straight on), with a pull toward the middle of the map, a dropped power-up or the shop's best buy when that
// is safe; the other stick fires at the monster that would reach him first, led by its speed. A held power-up is used
// when the danger is close. Between waves he walks down to the next map; at the shop he buys fire rate, then ammo,
// then the spread pistol, boots, lives. After a game over he retries.

using System;
using System.Collections.Generic;
using System.Linq;
using HarmonyLib;
using Microsoft.Xna.Framework;
using Newtonsoft.Json.Linq;
using StardewValley;
using StardewValley.Minigames;
using Keys = StardewValley.Minigames.AbigailGame.GameKeys;

namespace SdvBotBridge
{
    internal static partial class Arcade
    {
        /// <summary>The autopilot is playing; told to leave the machine, it presses Exit.</summary>
        public static bool On;
        public static bool Quitting;
        /// <summary>Lives lost since it was turned on, and the last few words on what it is doing (for the bot).</summary>
        public static int Deaths;
        private static string doing = "";
        /// <summary>What was nearest to the cowboy the frame before he fell, and the last such, for the log.</summary>
        private static string lastDanger = "";
        public static string LastDeath = "";
        private static bool wasDying;
        private static int frame;
        /// <summary>The frame a monster last went down: with none for a while, the cowboy goes after them.</summary>
        private static int lastKill;
        /// <summary>Frames without a kill before he hunts (at 60 a second).</summary>
        private const int Idle = 150;
        private static readonly Dictionary<AbigailGame.CowboyMonster, Vector2> lastSeen = new Dictionary<AbigailGame.CowboyMonster, Vector2>();
        private static readonly Dictionary<AbigailGame.CowboyMonster, Vector2> velocity = new Dictionary<AbigailGame.CowboyMonster, Vector2>();
        /// <summary>Where each enemy bullet was last frame (its true flight).</summary>
        private static readonly Dictionary<AbigailGame.CowboyBullet, Vector2> bulletSeen = new Dictionary<AbigailGame.CowboyBullet, Vector2>();
        /// <summary>Pixels kept round an enemy bullet beyond its own box, and frames bullets are looked ahead.</summary>
        private const float BulletMargin = 8f;
        private const int BulletHorizon = 40;

        /// <summary>Frames each monster has stood still: a curled spikey does not chase, whatever its speed says.</summary>
        private static readonly Dictionary<AbigailGame.CowboyMonster, int> still = new Dictionary<AbigailGame.CowboyMonster, int>();

        /// <summary>Frames looked ahead, and the separation (pixels between the cowboy's box and a threat) below which
        /// a way counts as dangerous.</summary>
        private const int Horizon = 24;
        private const float Safe = 26f;
        /// <summary>Pixels of gap a frame further ahead is allowed for a monster (far ahead there is time to turn).</summary>
        private const float TimeDiscount = 0.3f;
        private const float PlayerHalf = 12f;
        /// <summary>A gap this wide counts as all the safety there is; and what the way toward the goal is worth.</summary>
        private const float Comfort = 90f;
        private const float GoalBonus = 15f;

        private static readonly (int dx, int dy)[] Ways = { (0, 0), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1) };
        private static (int dx, int dy) lastWay = (0, 0);
        /// <summary>The frame the way in hand was taken, and the frames it is kept at least.</summary>
        private static int wayFrom;
        /// <summary>The last frames, for the account of a death: where the cowboy was, the way taken, the best gap, the
        /// nearest monster.</summary>
        private static readonly Queue<string> trace = new Queue<string>();
        /// <summary>The last frame's ways and their scores (separation - crowd - edge), for the account of a death.</summary>
        private static string lastScores = "";
        private const int Commit = 5;
        /// <summary>The look-ahead of Sim.cs decides the way outside boss fights (off: the older reckoning of gaps).</summary>
        private const bool UseSim = true;

        public static void Patch(Harmony harmony)
        {
            var input = AccessTools.Method(typeof(AbigailGame), "_UpdateInput");
            harmony.Patch(input, postfix: new HarmonyMethod(typeof(Arcade), nameof(InputPostfix)));
        }

        private static AbigailGame playing;

        private static void InputPostfix(AbigailGame __instance, HashSet<Keys> ____buttonHeldState)
        {
            if (!On)
                return;
            // (a new game at the cabinet: nothing carried over from the last, the "leave" order least of all)
            if (!ReferenceEquals(__instance, playing))
            {
                playing = __instance;
                Quitting = false;
                Deaths = 0;
                LastDeath = "";
                lastDanger = "";
                // (the game's state is static: a death timer left running by the last game is not a death in this one)
                wasDying = AbigailGame.deathTimer > 0;
                lastKill = frame;
                lastSeen.Clear();
                velocity.Clear();
                still.Clear();
                bulletSeen.Clear();
            }
            frame++;
            ____buttonHeldState.Clear();
            try
            {
                foreach (var k in Decide(__instance))
                    ____buttonHeldState.Add(k);
            }
            catch (Exception ex)
            {
                doing = "error: " + ex.Message;
            }
        }

        /// <summary>Turn the autopilot on or off, or have it leave the machine (POST /act arcade {on, quit}).</summary>
        public static JObject Set(bool on, bool quit = false)
        {
            Quitting = quit;
            if (on && !(Game1.currentMinigame is AbigailGame))
                return Util.Error("the Prairie King is not being played");
            if (on && !On)
            {
                Deaths = 0;
                lastSeen.Clear();
                velocity.Clear();
                still.Clear();
            }
            On = on;
            return Util.Ok(on ? "playing the Prairie King" : "hands off the arcade");
        }

        /// <summary>What the machine shows, for /state.</summary>
        /// <summary>The cabinet's question answered by doing what the game does for the answer, the box set aside:
        /// "Continue" builds a game (which loads the saved one), "NewGame" forgets the saved game first. (Answered by
        /// clicks, the box could stay half-open for good: the errand was dropped and the saved run lost.)</summary>
        public static JObject Start(bool resume)
        {
            if (!(Game1.activeClickableMenu is StardewValley.Menus.DialogueBox db) || db.responses == null || !db.responses.Any(r => r.responseKey == "NewGame"))
                return Util.Error("the cabinet's question is not on screen");
            if (resume && Game1.player.jotpkProgress.Value == null)
                return Util.Error("no saved game to go on with");
            db.exitThisMenuNoSound();
            Game1.activeClickableMenu = null;
            // (the box's own closing lets the dialogue go; set aside, the game still thought one was up after the
            // machine let go, and the farmer stood frozen at the cabinet)
            Game1.dialogueUp = false;
            if (!resume)
                Game1.player.jotpkProgress.Value = null;
            Game1.currentMinigame = new AbigailGame();
            return Util.Ok(resume ? "the saved game goes on" : "a new game");
        }

        /// <summary>The Prairie King's saved game (written as each wave begins and on a life lost; it keeps whether a
        /// life was ever lost), or null: a run without one, cut short, goes on from there with "Continue".</summary>
        public static JToken Saved()
        {
            var save = Game1.player?.jotpkProgress.Value;
            if (save == null)
                return JValue.CreateNull();
            return new JObject { ["died"] = save.died.Value, ["world"] = save.world.Value, ["wave"] = save.whichWave.Value, ["lives"] = save.lives.Value };
        }

        public static JToken Status()
        {
            if (!(Game1.currentMinigame is AbigailGame g))
                return JValue.CreateNull();
            return new JObject
            {
                ["game"] = "prairie_king",
                ["on"] = On,
                ["world"] = AbigailGame.world,
                ["wave"] = AbigailGame.whichWave,
                ["lives"] = g.lives,
                ["coins"] = g.coins,
                ["gear"] = Gear(g),
                ["sim"] = simWhy,
                // (the flags the game's between-wave countdown waits on: a wave that never came was one of these)
                ["phase"] = $"shop {(AbigailGame.shopping ? (AbigailGame.merchantArriving ? "arriving" : AbigailGame.merchantLeaving ? "leaving" : AbigailGame.merchantShopOpen ? "open" : "on") : "no")}, waiting-down {AbigailGame.waitingForPlayerToMoveDownAMap}, between {AbigailGame.betweenWaveTimer}, wave-timer {AbigailGame.waveTimer}, shootout {AbigailGame.shootoutLevel}, queue-empty {g.isSpawnQueueEmpty()}, scrolling {AbigailGame.scrollingMap}; drops " + string.Join(" ", AbigailGame.powerups.Select(p => $"{p.which}@{(p.position.X + 24) / 48f:0.0},{(p.position.Y + 24) / 48f:0.0}")) + $"; no-pickup {g.noPickUpBox.X},{g.noPickUpBox.Y}; me {(g.playerPosition.X + 24) / 48f:0.0},{(g.playerPosition.Y + 24) / 48f:0.0}; tile under prize {AbigailGame.map[8, 10]}",
                ["died"] = g.died,
                ["deaths"] = Deaths,
                ["last_death"] = LastDeath,
                ["frame"] = frame,
                ["monsters"] = AbigailGame.monsters.Count,
                ["game_over"] = AbigailGame.gameOver,
                ["the_end"] = AbigailGame.endCutscene,
                ["doing"] = doing + (string.IsNullOrEmpty(aimed) ? "" : "; " + aimed),
                ["x"] = (int)(g.playerPosition.X / AbigailGame.TileSize),
                ["y"] = (int)(g.playerPosition.Y / AbigailGame.TileSize),
                ["foes"] = new JArray(AbigailGame.monsters.Take(8).Select(m => $"{m.type}@{m.position.Center.X / AbigailGame.TileSize},{m.position.Center.Y / AbigailGame.TileSize} hp{m.health} sp{m.speed}{(m.flyer ? " flyer" : "")}{(m.invisible ? " invisible" : "")}{(m.uninterested ? " uninterested" : "")}")),
                // (the map, a row a string: the tile types, with P for the cowboy and M for monsters)
                ["map"] = new JArray(Enumerable.Range(0, 16).Select(y => new string(Enumerable.Range(0, 16).Select(x =>
                    (int)(g.playerPosition.X / AbigailGame.TileSize + 0.5f) == x && (int)(g.playerPosition.Y / AbigailGame.TileSize + 0.5f) == y ? 'P'
                    : AbigailGame.monsters.Any(m => m.position.Center.X / AbigailGame.TileSize == x && m.position.Center.Y / AbigailGame.TileSize == y) ? 'M'
                    : (char)('0' + Math.Clamp(AbigailGame.map[x, y], 0, 9))).ToArray()))),
            };
        }

        private static Vector2 Center(Rectangle r) => new Vector2(r.Center.X, r.Center.Y);

        /// <summary>The spot a monster heads for instead of the cowboy (the game's private `targetPosition`; zero when it
        /// is after him).</summary>
        private static readonly System.Reflection.FieldInfo TargetField = AccessTools.Field(typeof(AbigailGame.CowboyMonster), "targetPosition");

        private static Point TargetOf(AbigailGame.CowboyMonster m) => TargetField?.GetValue(m) is Point p ? p : Point.Zero;

        /// <summary>The cowboy's box with its middle here, against the map's walls (and its edges).</summary>
        private static bool Blocked(Vector2 at)
        {
            int t = AbigailGame.TileSize;
            var box = new Rectangle((int)(at.X - PlayerHalf), (int)(at.Y - PlayerHalf), (int)(PlayerHalf * 2), (int)(PlayerHalf * 2));
            if (box.Left < 0 || box.Top < 0 || box.Right > 16 * t || box.Bottom > 16 * t)
                return true;
            return AbigailGame.isCollidingWithMap(box);
        }

        private struct Threat
        {
            public Vector2 At;
            public Vector2 Motion;
            public float Speed;
            public float HalfW;
            public float HalfH;
            public bool Chases;
            public bool Bullet;
            /// <summary>Where a monster heads instead of at the cowboy (a spikey's roll, a monster gone off to a random
            /// spot), its middle; it stops there.</summary>
            public Vector2? Dest;

            /// <summary>Where it is after so many frames, the cowboy being at `me` then: a monster runs straight at
            /// him (the worst case), a bullet flies straight on.</summary>
            public Vector2 After(int frames, Vector2 me)
            {
                if (!Chases)
                    return At + Motion * frames;
                if (Dest is Vector2 dest)
                {
                    var way = dest - At;
                    float left = way.Length();
                    return left < 0.01f ? At : At + way / left * Math.Min(left, Speed * frames);
                }
                var to = me - At;
                float d = to.Length();
                if (d < 0.01f)
                    return At;
                return At + to / d * Math.Min(d, Speed * frames);
            }

            /// <summary>The gap between its box and the cowboy's (negative: touching). Boxes, not circles: met
            /// cornerwise they touch half again as far apart as their middles' distance says.</summary>
            public float Gap(Vector2 me, Vector2 at) => Math.Max(Math.Abs(me.X - at.X) - HalfW - PlayerHalf, Math.Abs(me.Y - at.Y) - HalfH - PlayerHalf);
        }

        private static List<Threat> Threats()
        {
            var list = new List<Threat>();
            var alive = new HashSet<AbigailGame.CowboyMonster>();
            foreach (var m in AbigailGame.monsters)
            {
                alive.Add(m);
                var c = Center(m.position);
                // (its speed as seen, smoothed over frames: a monster that stops or wanders is not charging, whatever
                // its nominal speed; one never seen moving yet is taken at that nominal speed)
                if (lastSeen.TryGetValue(m, out var before))
                    velocity[m] = velocity.TryGetValue(m, out var old) ? old * 0.7f + (c - before) * 0.3f : c - before;
                lastSeen[m] = c;
                bool moved = velocity.TryGetValue(m, out var v) && v.Length() > 0.1f;
                still[m] = moved ? 0 : (still.TryGetValue(m, out int n) ? n + 1 : 0);
                // (one that has stood forty frames is taken as all but rooted: it may start again, slowly)
                float seen = velocity.ContainsKey(m) ? v.Length() : m.speed;
                // (never past half again its own speed: a monster's box that jumped made a "speed" of tens of pixels a
                // frame, every way met it at once, and the cowboy stood in a corner taking that for the truth)
                float speed = still[m] > 40 ? 0.5f : Math.Min(Math.Max(seen * 1.15f, 0.5f), Math.Max(m.speed, 1f) * 1.5f);
                // (a boss, the outlaw or the last one, is given a wide berth: it shoots, and runs at the cowboy)
                float berth = m.type < 0 ? AbigailGame.TileSize * 1.5f : 0f;
                // (one bound for a spot of its own rolls there at its full speed, wherever the cowboy is: a spikey
                // taken as "stopped, a pixel a frame" rolled through him at three)
                Vector2? dest = null;
                var target = TargetOf(m);
                if (target != Point.Zero && m.type >= 0 && !m.flyer)
                {
                    dest = new Vector2(target.X + m.position.Width / 2f, target.Y + m.position.Height / 2f);
                    speed = Math.Max(m.speed, 1f);
                }
                // (a spikey curled up where it stopped does not move again: taken as charging at a pixel a frame, it
                // kept the cowboy two tiles off, out of every line to shoot it from, until the visit's time ran out)
                bool rooted = m.type == 6 && (m.special || m.invisible);
                list.Add(new Threat { At = c, Speed = rooted ? 0f : Math.Max(speed, 1f), HalfW = m.position.Width / 2f + berth, HalfH = m.position.Height / 2f + berth, Chases = true, Dest = dest });
            }
            foreach (var gone in lastSeen.Keys.Where(k => !alive.Contains(k)).ToList())
            {
                lastSeen.Remove(gone);
                velocity.Remove(gone);
                still.Remove(gone);
                lastKill = frame;
            }
            // (an enemy bullet is a 15-pixel square from its position; its flight as seen between two frames, the
            // motion it was given only until it has been seen twice; and a margin round it: the outlaw's bursts took
            // the cowboy every time at a gap of a few pixels)
            var flying = new HashSet<AbigailGame.CowboyBullet>();
            foreach (var b in AbigailGame.enemyBullets)
            {
                flying.Add(b);
                var at = new Vector2(b.position.X + 7.5f, b.position.Y + 7.5f);
                var motion = bulletSeen.TryGetValue(b, out var was) ? at - was : new Vector2(b.motion.X, b.motion.Y);
                bulletSeen[b] = at;
                list.Add(new Threat { At = at, Motion = motion, HalfW = 7.5f + BulletMargin, HalfH = 7.5f + BulletMargin, Chases = false, Bullet = true });
            }
            foreach (var gone in bulletSeen.Keys.Where(k => !flying.Contains(k)).ToList())
                bulletSeen.Remove(gone);
            return list;
        }

        /// <summary>The least gap over the frames ahead for a first way, taking the best of every second way after half
        /// the look-ahead: an escape that needs a turn counts as one.</summary>
        private static (float gap, int contact) Separation(Vector2 start, (int dx, int dy) way, float speed, List<Threat> threats)
        {
            (float gap, int contact) best = (float.MinValue, 0);
            foreach (var then in Ways)
            {
                var plan = Plan(start, way, then, speed, threats);
                if (plan.contact > best.contact || plan.contact == best.contact && plan.gap > best.gap)
                    best = plan;
            }
            return best;
        }

        /// <summary>A contact frame past every look-ahead: none foreseen.</summary>
        private const int NoContact = 1000;

        /// <summary>The least gap to every threat over the frames ahead: one way for the first half, another after
        /// (stopped by walls).</summary>
        private static (float gap, int contact) Plan(Vector2 start, (int dx, int dy) way, (int dx, int dy) then, float speed, List<Threat> threats)
        {
            int contact = NoContact;
            var dir = new Vector2(way.dx, way.dy);
            if (dir != Vector2.Zero)
                dir.Normalize();
            var dir2 = new Vector2(then.dx, then.dy);
            if (dir2 != Vector2.Zero)
                dir2.Normalize();
            float worst = float.MaxValue;
            var p = start;
            for (int t = 1; t <= BulletHorizon; t++)
            {
                var next = p + (t <= Horizon / 2 ? dir : dir2) * speed;
                if (!Blocked(next))
                    p = next;
                foreach (var th in threats)
                {
                    if (t > Horizon && !th.Bullet)
                        continue;
                    float d = th.Gap(p, th.After(t, p));
                    // (a near frame weighs more than a far one: far ahead there is time to turn. Not for bullets, which
                    // fly true: discounted, running ahead of the outlaw's stream looked better than stepping out of it)
                    // (a third of a pixel a frame: at eight-tenths the discount all but cancelled a slow monster's
                    // walk, and the cowboy stood and watched an ogre come the last tile to him)
                    float weighted = th.Bullet ? d : d + t * TimeDiscount;
                    if (weighted < worst)
                        worst = weighted;
                    if (d < 0 && t < contact)
                        contact = t;
                }
            }
            return (worst, contact);
        }

        private static IEnumerable<Keys> Move((int dx, int dy) way)
        {
            if (way.dx < 0)
                yield return Keys.MoveLeft;
            if (way.dx > 0)
                yield return Keys.MoveRight;
            if (way.dy < 0)
                yield return Keys.MoveUp;
            if (way.dy > 0)
                yield return Keys.MoveDown;
        }

        /// <summary>Tiles that count as walls for a while (the merchant's, while shopping).</summary>
        private static readonly HashSet<(int, int)> walls = new HashSet<(int, int)>();

        /// <summary>Is a map tile open to the cowboy (the game's own test: types 0, 1 and 5-9 are walls)?</summary>
        private static bool Open(int x, int y) => x >= 0 && y >= 0 && x < 16 && y < 16 && AbigailGame.isMapTilePassable(AbigailGame.map[x, y]) && !walls.Contains((x, y));

        /// <summary>Walk toward a spot: the first step of the shortest way over the map's open tiles (a diagonal only
        /// where both tiles beside it are open), then straight at it within its tile.</summary>
        private static (int dx, int dy) Toward(Vector2 me, Vector2 spot, float speed)
        {
            int t = AbigailGame.TileSize;
            int sx = Math.Clamp((int)(me.X / t), 0, 15), sy = Math.Clamp((int)(me.Y / t), 0, 15);
            int gx = Math.Clamp((int)(spot.X / t), 0, 15), gy = Math.Clamp((int)(spot.Y / t), 0, 15);
            Vector2 aim = spot;
            if (sx != gx || sy != gy)
            {
                // breadth first from the goal, so each tile knows its next step toward it
                var dist = new int[16, 16];
                for (int x = 0; x < 16; x++)
                    for (int y = 0; y < 16; y++)
                        dist[x, y] = int.MaxValue;
                var queue = new Queue<(int, int)>();
                dist[gx, gy] = 0;
                queue.Enqueue((gx, gy));
                while (queue.Count > 0)
                {
                    var (x, y) = queue.Dequeue();
                    foreach (var (dx, dy) in Ways)
                    {
                        if (dx == 0 && dy == 0)
                            continue;
                        int nx = x + dx, ny = y + dy;
                        if (!Open(nx, ny) || dist[nx, ny] != int.MaxValue)
                            continue;
                        if (dx != 0 && dy != 0 && (!Open(x + dx, y) || !Open(x, y + dy)))
                            continue;
                        dist[nx, ny] = dist[x, y] + 1;
                        queue.Enqueue((nx, ny));
                    }
                }
                // (the neighbour of the cowboy's tile nearest the goal by that measure)
                int best = dist[sx, sy];
                foreach (var (dx, dy) in Ways)
                {
                    int nx = sx + dx, ny = sy + dy;
                    if ((dx != 0 || dy != 0) && Open(nx, ny) && dist[nx, ny] < best && (dx == 0 || dy == 0 || Open(sx + dx, sy) && Open(sx, sy + dy)))
                    {
                        best = dist[nx, ny];
                        aim = new Vector2(nx * t + t / 2f, ny * t + t / 2f);
                    }
                }
            }
            var bestWay = (0, 0);
            float bestD = Vector2.Distance(me, aim);
            foreach (var way in Ways)
            {
                var dir = new Vector2(way.dx, way.dy);
                if (dir != Vector2.Zero)
                    dir.Normalize();
                var next = me + dir * Math.Max(speed, 2f) * 2;
                if (Blocked(next))
                    continue;
                float d = Vector2.Distance(next, aim);
                if (d < bestD - 0.5f)
                {
                    bestD = d;
                    bestWay = way;
                }
            }
            return bestWay;
        }

        private static List<Keys> Decide(AbigailGame g)
        {
            var keys = new List<Keys>();
            // (a key that acts on the frame it goes down is let up every other frame)
            bool pulse = frame % 2 == 0;
            if (Quitting)
            {
                doing = "leaving the machine";
                if (pulse)
                    keys.Add(Keys.Exit);
                return keys;
            }
            if (AbigailGame.onStartMenu)
            {
                doing = "starting";
                if (pulse)
                    keys.Add(Keys.SelectOption);
                return keys;
            }
            if (AbigailGame.gameOver)
            {
                doing = "game over: trying again";
                if (pulse)
                    keys.Add(g.gameOverOption != 0 ? Keys.MoveUp : Keys.SelectOption);
                return keys;
            }
            bool dying = AbigailGame.deathTimer > 0;
            if (dying && !wasDying)
            {
                Deaths++;
                LastDeath = $"wave {AbigailGame.whichWave}: {lastDanger}; had {Gear(g)} | ways: {lastScores} | last frames: {string.Join(" ", trace)}";
            }
            wasDying = dying;
            if (dying || AbigailGame.endCutscene)
            {
                doing = dying ? "struck down" : "the end";
                return keys;
            }
            int tile = AbigailGame.TileSize;
            var me = new Vector2(g.playerPosition.X + tile / 2f, g.playerPosition.Y + tile / 2f);
            float speed = Speed(g);
            var threats = Threats();
            if (threats.Count > 0)
            {
                var closest = threats.OrderBy(t => t.Gap(me, t.At)).First();
                lastDanger = $"{(closest.Chases ? "monster" : "bullet")} {closest.Gap(me, closest.At):0} px off at ({closest.At.X / tile:0.0},{closest.At.Y / tile:0.0}), me ({me.X / tile:0.0},{me.Y / tile:0.0}), {threats.Count(t => t.Chases)} monsters, {threats.Count(t => !t.Chases)} bullets, {doing}, {aimed}";
                var who = AbigailGame.monsters.OrderBy(m => Vector2.Distance(Center(m.position), closest.At)).FirstOrDefault();
                if (closest.Chases && who != null)
                    lastDanger += $" (type {who.type}, hp {who.health}, speed {who.speed}, taken as {closest.Speed:0.0})";
                // (against a boss: where it is and what it does, and every bullet's place and flight)
                var bossNow = AbigailGame.monsters.FirstOrDefault(m => m.type < 0);
                if (bossNow != null)
                {
                    string phase = bossNow is AbigailGame.Outlaw o ? $"outlaw phase {o.phase}" : bossNow is AbigailGame.Dracula d ? $"dracula phase {d.phase}" : "boss";
                    lastDanger += $"; {phase} at ({Center(bossNow.position).X / tile:0.0},{Center(bossNow.position).Y / tile:0.0}) hp {bossNow.health}; bullets " + string.Join(" ", threats.Where(t => t.Bullet).Select(t => $"({t.At.X / tile:0.0},{t.At.Y / tile:0.0})+({t.Motion.X:0.0},{t.Motion.Y:0.0})"));
                }
            }
            // the shop, between waves: the merchant walks in and lays out three things; one may be bought (he leaves
            // with it), and walking down to the next map before that sends him away. The best the coins buy, else on
            if (AbigailGame.shopping && !AbigailGame.merchantLeaving)
            {
                if (!AbigailGame.merchantShopOpen)
                {
                    doing = "waiting for the merchant";
                    return keys;
                }
                // (boots and badges only once the first ammo is had, or with its price left over: runs reached the
                // mummies' wave on boots and the first gun, never with the fifteen coins for double damage)
                int ammoPrice = g.ammoLevel < 3 ? g.getPriceForItem(AbigailGame.ITEM_AMMO1 + g.ammoLevel) : 0;
                bool spare(int item) => Want(item) <= 3 || g.ammoLevel >= 1 || g.coins - g.getPriceForItem(item) >= ammoPrice;
                var buy = g.storeItems == null ? default : g.storeItems.Where(kv => g.getPriceForItem(kv.Value) <= g.coins && Want(kv.Value) < 99 && spare(kv.Value)).OrderBy(kv => Want(kv.Value)).FirstOrDefault();
                if (buy.Key != Rectangle.Empty)
                {
                    // (standing on the merchant's carpet as his shop opened, nothing is sold until the cowboy has
                    // stepped off it once: the game's guard against buying by walking in)
                    var carpet = g.shoppingCarpetNoPickup;
                    if (carpet.X > -1000 && carpet.Intersects(g.playerBoundingBox))
                    {
                        doing = "stepping off the merchant's carpet";
                        keys.AddRange(Move(me.Y < carpet.Bottom + tile ? (0, 1) : (0, -1)));
                        return keys;
                    }
                    var item = Center(buy.Key);
                    var mb = g.merchantBox;
                    // (from below: the merchant stands above his wares. The path keeps off his tiles, then a step up
                    // into the thing buys it)
                    walls.Clear();
                    for (int x = mb.Left / tile; x <= (mb.Right - 1) / tile; x++)
                        for (int y = mb.Top / tile; y <= (mb.Bottom - 1) / tile; y++)
                            walls.Add((x, y));
                    var below = new Vector2(item.X, item.Y + tile);
                    doing = $"buying item {buy.Value} for {g.getPriceForItem(buy.Value)} of {g.coins} coins (item {buy.Key.X},{buy.Key.Y}; merchant {mb.X},{mb.Y} {mb.Width}x{mb.Height}; me {g.playerBoundingBox.X},{g.playerBoundingBox.Y})";
                    (int, int) way;
                    if (Math.Abs(me.X - item.X) < 6 && me.Y > item.Y && me.Y - item.Y < tile * 1.5f)
                        way = (0, -1);
                    else
                    {
                        way = Toward(me, below, speed);
                        if (way == (0, 0))
                            way = (Math.Abs(below.X - me.X) < 3 ? 0 : Math.Sign(below.X - me.X), Math.Abs(below.Y - me.Y) < 3 ? 0 : Math.Sign(below.Y - me.Y));
                    }
                    walls.Clear();
                    // (the path is planned by tiles; the cowboy's box may still overlap the merchant's column, and the
                    // game stops a step into him: above him by seven pixels, a walk down stood there for two minutes.
                    // So a step into the merchant becomes a step aside, away from his middle)
                    var pb = g.playerBoundingBox;
                    var stepped = new Rectangle(pb.X + way.Item1 * 4, pb.Y + way.Item2 * 4, pb.Width, pb.Height);
                    if (mb.Intersects(stepped) && !mb.Intersects(pb))
                        way = way.Item2 != 0 ? (me.X < mb.Center.X ? -1 : 1, 0) : (0, me.Y < mb.Center.Y ? -1 : 1);
                    keys.AddRange(Move(way));
                    return keys;
                }
            }
            // a wave won: down to the next map (by the gap at the bottom's middle)
            if (AbigailGame.waitingForPlayerToMoveDownAMap && threats.Count == 0)
            {
                doing = "down to the next map";
                // (by the open tile of the bottom row nearest the middle, round whatever stands in the way: straight
                // down from where the wave ended ran into a fence and stood there)
                int exitX = Enumerable.Range(0, 16).Where(x => Open(x, 15)).OrderBy(x => Math.Abs(x - 7.5)).DefaultIfEmpty(8).First();
                var exit = new Vector2(exitX * tile + tile / 2f, 15 * tile + tile / 2f);
                var way = me.Y >= 15 * tile && Math.Abs(me.X - exit.X) < tile / 2f ? (0, 1) : Toward(me, exit, speed);
                if (way == (0, 0))
                    way = (0, 1);
                keys.AddRange(Move(way));
                return keys;
            }
            // (against a boss the cowboy never stands still: aimed shots miss one who keeps going round the middle)
            bool boss = AbigailGame.monsters.Any(m => m.type < 0);
            // the fight, outside a boss's: the look-ahead decides (Sim.cs: the next frames played out, the gun firing)
            if (!boss && UseSim)
            {
                goalIsDrop = false;
                var simGoal = Goal(me, tile, speed);
                // (the goal's pull: a drop's strongest, a monster to hunt down after a long while with nothing shot next,
                // the middle's least: a stand-off with curled spikeys off every line held a visit at the middle)
                float pull = goalIsDrop ? 12f : Stall() > 0 ? 6f + 4f * Stall() : 4f;
                var way = SimChoose(g, me, speed, tile, simGoal, pull);
                lastScores = simWhy;
                bool doomedNow = !simWhy.Contains("lives");
                var nearest = AbigailGame.monsters.OrderBy(m => Vector2.Distance(Center(m.position), me)).FirstOrDefault();
                trace.Enqueue($"{me.X / tile:0.0},{me.Y / tile:0.0}>{way.dx},{way.dy}" + (doomedNow ? "!" : "") + (nearest == null ? "" : $"@{Center(nearest.position).X / tile:0.0},{Center(nearest.position).Y / tile:0.0}"));
                while (trace.Count > 24)
                    trace.Dequeue();
                doing = doomedNow ? "dodging (every way struck)" : way == (0, 0) ? "holding" : goalIsDrop ? "after a drop" : "moving";
                lastWay = way;
                keys.AddRange(Move(way));
                if (AbigailGame.monsters.Count > 0)
                {
                    int line = GameAim(g, me, tile, speed);
                    aimed = $"firing on line {line}";
                    keys.AddRange(Shoot(line));
                }
                int close = AbigailGame.monsters.Count(m => Vector2.Distance(Center(m.position), me) < 3 * tile);
                // (the life-savers, the nuke, zombie mode and the teleport, are kept for the moment every way is struck:
                // used at once on six monsters about, none was ever in hand when it was; the guns' power-ups go on a
                // crowd, where they kill most)
                int held = g.heldItem?.which ?? -99;
                bool saver = held == AbigailGame.POWERUP_NUKE || held == AbigailGame.POWERUP_ZOMBIE || held == AbigailGame.POWERUP_TELEPORT;
                if (g.heldItem != null && pulse && (saver ? doomedNow : doomedNow || close >= 3 || AbigailGame.monsters.Count >= 8))
                {
                    keys.Add(Keys.UsePowerup);
                    doing += ", power-up";
                }
                return keys;
            }
            // the fight: the safest way, and of the safe ways the one that lines a monster up with the gun (or picks up
            // a power-up lying about, or goes back to the middle)
            // (the four gates count as dangers standing still: monsters come in through them, and one coming in on the
            // cowboy kills him outright; and a crowd is kept off before it closes in)
            // (only what can come near within the look-ahead: forty-five monsters, each weighed for every way, slowed
            // the machine to a crawl in the late waves)
            float reach = speed * Horizon + 2.5f * tile;
            var dangers = threats.Where(t => t.Bullet || Vector2.Distance(t.At, me) - t.Speed * Horizon - t.HalfW < reach).Concat(Gates(tile)).ToList();
            // (the edge's cost is halved when every way is unsafe: at its full weight a step away from a monster toward
            // the wall scored worse than standing, and the cowboy stood until he was struck)
            var raw = Ways.Select(w =>
            {
                var (gap, contact) = Separation(me, w, speed, dangers);
                return (way: w, sep: gap, contact, crowd: CrowdWeight * Crowd(Ahead(me, w, speed * 12), tile), edge: EdgeWeight * Edge(Ahead(me, w, speed * 12), tile));
            }).ToList();
            // (and the crowd's, cut to a third: at full weight it turned the cowboy from the one way with the widest
            // gap, and a mummy two pixels nearer took him)
            bool cornered = raw.Max(r => r.sep - r.crowd) < Safe;
            var scores = raw.Select(r => (way: r.way, sep: r.sep - (cornered ? r.crowd / 3 + r.edge / 2 : r.crowd + r.edge))).ToList();
            lastScores = string.Join(" ", raw.Select(r => $"{r.way.dx},{r.way.dy}={r.sep:0}-{r.crowd:0}-{r.edge:0}" + (r.contact < NoContact ? $"@{r.contact}" : "")));
            // (every way foreseen to meet a monster: the one that meets it latest, the gun's time to kill it; by the
            // gap alone, a way that met one in three frames could outscore one that met another in twenty)
            int latest = raw.Max(r => r.contact);
            bool doomed = latest < NoContact;

            float stay = scores[0].sep;
            goalIsDrop = false;
            var goal = boss ? Orbit(me, tile) : Goal(me, tile, speed);
            var toward = Vector2.Distance(me, goal) < speed * 2 ? (0, 0) : Toward(me, goal, speed);
            // (each pixel of gap is a point, up to a comfortable distance; past it the way toward the goal wins, and the
            // more so the longer nothing has gone down; a way under the safe gap is not taken while another is safe)
            // (dodging, safety alone decides: a goal's pull grown large in a long boss fight walked the cowboy into the
            // outlaw's stream of bullets)
            float best = scores.Max(s => s.sep);
            bool dodging = best < Safe;
            float bonus = dodging ? 0f : goalIsDrop ? DropBonus : GoalBonus * (1 + 2 * Stall());
            bool anySafe = scores.Any(s => s.sep >= Safe);
            (int dx, int dy) chosen = doomed
                ? raw.Zip(scores, (r, s) => (r.way, r.contact, s.sep)).OrderByDescending(x => x.contact).ThenByDescending(x => x.sep).First().way
                : scores.Zip(raw, (s, r) => (s.way, s.sep, r.contact)).OrderByDescending(s => Math.Min(s.sep, Comfort) + (s.way == toward ? bonus : 0f) + (!dodging && s.way == lastWay ? 2f : 0f) + (dodging ? Inward(me, s.way, tile) : 0f) - (anySafe && s.sep < Safe ? 1000f : 0f) - (s.contact < NoContact ? 500f : 0f)).First().way;
            // (a way once taken is kept a few frames unless another is clearly safer: chosen afresh every frame, the
            // cowboy flickered between two ways and stood still in the crowd)
            if (frame - wayFrom < Commit && chosen != lastWay)
            {
                float keep = scores.First(x => x.way == lastWay).sep;
                float take = scores.First(x => x.way == chosen).sep;
                int keepContact = raw.First(x => x.way == lastWay).contact, takeContact = raw.First(x => x.way == chosen).contact;
                if (keepContact >= takeContact && (dodging ? take - keep < 10f : take - keep < 15f && keep >= Safe))
                    chosen = lastWay;
            }
            if (chosen != lastWay)
                wayFrom = frame;
            {
                var nearest = AbigailGame.monsters.OrderBy(m => Vector2.Distance(Center(m.position), me)).FirstOrDefault();
                trace.Enqueue($"{me.X / tile:0.0},{me.Y / tile:0.0}>{chosen.dx},{chosen.dy}:{best:0}" + (nearest == null ? "" : $"@{Center(nearest.position).X / tile:0.0},{Center(nearest.position).Y / tile:0.0}"));
                while (trace.Count > 24)
                    trace.Dequeue();
            }
            doing = best < Safe ? "dodging" : stay >= Comfort ? (chosen == (0, 0) ? "holding" : "lining up") : "keeping clear";
            lastWay = chosen;
            keys.AddRange(Move(chosen));
            keys.AddRange(Aim(me));
            // a held power-up, used when the danger is close or the field crowds
            int near = threats.Count(t => t.Chases && Vector2.Distance(t.At, me) < 3 * tile);
            if (g.heldItem != null && pulse && (best < Safe || near >= 3 || AbigailGame.monsters.Count >= 6))
            {
                keys.Add(Keys.UsePowerup);
                doing += ", power-up";
            }
            return keys;
        }

        /// <summary>Does a bullet get from here to there? (Only the map's tiles of type 7 stop one.)</summary>
        private static bool ClearShot(Vector2 from, Vector2 to)
        {
            var d = to - from;
            float len = d.Length();
            for (float t = 0; t < len; t += 12f)
            {
                var p = from + d / Math.Max(len, 0.01f) * t;
                int x = (int)(p.X / AbigailGame.TileSize), y = (int)(p.Y / AbigailGame.TileSize);
                if (x < 0 || y < 0 || x > 15 || y > 15 || AbigailGame.map[x, y] == 7)
                    return false;
            }
            return true;
        }

        /// <summary>What the gun was last aimed at, for the status line.</summary>
        private static string aimed = "";

        /// <summary>How far the cowboy moves in a frame, by the game's own reckoning: three pixels, a quarter more for each
        /// pair of boots bought, half again with the coffee power-up or in zombie mode. (`playerSpeed` is not it: the
        /// smaller figure had a step look free that the real one ran into a wall with.)</summary>
        private static float Speed(AbigailGame g)
        {
            float s = 3f;
            for (int i = 0; i < g.runSpeedLevel; i++)
                s *= 1.25f;
            if (g.activePowerups.ContainsKey(6))
                s *= 1.5f;
            if (AbigailGame.zombieModeTimer > 0)
                s *= 1.5f;
            return s;
        }

        /// <summary>The run's upgrades, for the account of a death: gun, boots and ammo levels, the spread pistol, coins.</summary>
        private static string Gear(AbigailGame g) => $"gun {g.fireSpeedLevel} boots {g.runSpeedLevel} ammo {g.ammoLevel}{(g.spreadPistol ? " spread" : "")}, {g.coins} coins, held {g.heldItem?.which.ToString() ?? "none"}";

        /// <summary>Where a bullet on line `k` flies from, against the cowboy's middle (`spawnBullets`: a 12-pixel square
        /// set off at the sprite's corner plus (24, 18), then up 22, right 16 and up 6, down 10, or left 16 and up 6).
        /// Across, the shot runs six pixels above the middle; up and down, six to the right of it. Taken as the middle,
        /// a monster a little below the cowboy's row was "in line" and shot at for a whole minute, never hit.</summary>
        private static Vector2 Muzzle(int k) => k % 4 == 0 ? new Vector2(0, -6) : k % 4 == 2 ? new Vector2(6, 0) : new Vector2(6, -6);

        /// <summary>How far off a line a monster's middle may be for a bullet on it to hit: half its box and half the
        /// bullet's square, less a margin; on a diagonal the boxes meet cornerwise, half as far again.</summary>
        private static float Reach(AbigailGame.CowboyMonster m, int k)
        {
            float half = Math.Max(m.position.Width, m.position.Height) / 2f + 6f;
            return k % 2 == 0 ? half - 2f : half * 1.41f - 3f;
        }

        /// <summary>Frames to arrival under which a monster is shot before anything else.</summary>
        private const float Imminent = 30f;

        /// <summary>The eight lines the gun fires along (right, then clockwise), as unit steps.</summary>
        private static readonly Vector2[] Lines = Enumerable.Range(0, 8).Select(k => new Vector2((float)Math.Cos(k * Math.PI / 4), (float)Math.Sin(k * Math.PI / 4))).ToArray();

        /// <summary>The monster that would reach the cowboy first (by distance over its speed).</summary>
        private static AbigailGame.CowboyMonster Nearest(Vector2 me) =>
            AbigailGame.monsters.OrderBy(m => Vector2.Distance(Center(m.position), me) / Math.Max(m.speed, 1f)).FirstOrDefault();

        /// <summary>What nearness to the map's edge costs (per tile inside two of it): pinned there, nothing can be
        /// dodged.</summary>
        private const float EdgeWeight = 14f;

        private static float Edge(Vector2 p, int tile)
        {
            float d = Math.Min(Math.Min(p.X, 16 * tile - p.X), Math.Min(p.Y, 16 * tile - p.Y)) / tile;
            return Math.Max(0f, 3.5f - d);
        }

        /// <summary>A point a little further round a wide circle about the boss (six tiles, kept inside the arena): its
        /// shots are aimed at where the cowboy is, and they miss one who keeps going round it, never toward it.</summary>
        private static Vector2 Orbit(Vector2 me, int tile)
        {
            var boss = AbigailGame.monsters.FirstOrDefault(m => m.type < 0);
            var mid = boss != null ? Center(boss.position) : new Vector2(8 * tile, 8 * tile);
            var off = me - mid;
            double angle = off.LengthSquared() < 1 ? 0 : Math.Atan2(off.Y, off.X);
            angle += 0.35;
            var p = mid + new Vector2((float)Math.Cos(angle), (float)Math.Sin(angle)) * 6 * tile;
            return new Vector2(Math.Clamp(p.X, 2.5f * tile, 13.5f * tile), Math.Clamp(p.Y, 2.5f * tile, 13.5f * tile));
        }

        /// <summary>What a crowd costs a way: a point per monster per tile squared of nearness, within five tiles.</summary>
        private const float CrowdWeight = 4f;

        private static IEnumerable<Threat> Gates(int tile)
        {
            foreach (var (x, y) in new[] { (8f, 0.5f), (8f, 15.5f), (0.5f, 8f), (15.5f, 8f) })
                yield return new Threat { At = new Vector2(x * tile, y * tile), HalfW = tile, HalfH = tile, Chases = false };
        }

        private static Vector2 Ahead(Vector2 me, (int dx, int dy) way, float step)
        {
            var dir = new Vector2(way.dx, way.dy);
            if (dir != Vector2.Zero)
                dir.Normalize();
            var p = me + dir * step;
            return Blocked(p) ? me : p;
        }

        private static float Crowd(Vector2 p, int tile)
        {
            float sum = 0;
            foreach (var m in AbigailGame.monsters)
            {
                float d = Vector2.Distance(Center(m.position), p) / tile;
                if (d < 5)
                    sum += 1f / Math.Max(d * d, 0.5f);
            }
            return sum;
        }

        /// <summary>Tiles a drop must lie from every monster to be gone for, and the pull of one (over a line-up's).</summary>
        private const float DropClear = 2f;
        private const float DropBonus = 30f;
        /// <summary>The goal chosen this frame is a drop.</summary>
        private static bool goalIsDrop;

        /// <summary>A dodge's lean toward the middle: three points for a way that brings the cowboy nearer it (ways near
        /// enough the same in safety go inward: the lives lost were nearly all by an edge or in a corner).</summary>
        private static float Inward(Vector2 me, (int dx, int dy) way, int tile)
        {
            if (way == (0, 0))
                return 0f;
            var mid = new Vector2(8 * tile, 8 * tile);
            var dir = new Vector2(way.dx, way.dy);
            dir.Normalize();
            float toward = Vector2.Dot(dir, mid - me);
            return Vector2.Distance(me, mid) < tile ? 0f : toward > 0 ? 3f : 0f;
        }

        /// <summary>Within two and a half tiles of a gate's middle (where monsters come in).</summary>
        private static bool NearGate(Vector2 p, int tile) =>
            new[] { (8f, 0.5f), (8f, 15.5f), (0.5f, 8f), (15.5f, 8f) }.Any(g => Vector2.Distance(p, new Vector2(g.Item1 * tile, g.Item2 * tile)) < 2.5f * tile);

        /// <summary>How long nothing has gone down: 0, 1 (a while: hunt), 2 (long: close in).</summary>
        private static int Stall() => frame - lastKill > Idle * 4 ? 2 : frame - lastKill > Idle ? 1 : 0;

        /// <summary>Where to stand when nothing is close: a power-up lying clear of monsters; else in line with the
        /// monster nearest (on its row, column or diagonal, whichever is the shortest walk), kept three tiles off, and
        /// closing in when nothing has gone down for a while; else the middle of the map.</summary>
        private static Vector2 Goal(Vector2 me, int tile, float speed)
        {
            // (coins buy the upgrades that win the later waves: every run had bought the first gun and the first boots
            // and never had the twenty coins the second gun costs. So every drop is gone for that can be reached
            // before it fades, clear of monsters and away from the gates, where monsters come in: one spawning on the
            // cowboy kills him outright)
            goalIsDrop = false;
            Vector2? drop = null;
            float nearest = float.MaxValue;
            foreach (var p in AbigailGame.powerups)
            {
                var at = new Vector2(p.position.X + tile / 2f, p.position.Y + tile / 2f);
                float d = Vector2.Distance(at, me);
                // (not passed over for lying on a wall's tile: it is picked up by touching its square from beside it,
                // and the outlaw's prize, which ends his level and lies at (8, 10), was never fetched: the level stood
                // empty until the visit ran out)
                if (d / Math.Max(speed, 1f) * 16.7f > p.duration - 300 || NearGate(at, tile))
                    continue;
                if (AbigailGame.monsters.Any(m => Vector2.Distance(Center(m.position), at) < DropClear * tile))
                    continue;
                if (d < nearest)
                {
                    nearest = d;
                    drop = at;
                }
            }
            if (drop != null)
            {
                goalIsDrop = true;
                return drop.Value;
            }
            var m = Nearest(me);
            // (the middle while monsters keep coming and going down: they come in by the gates in each side's middle
            // and run at the cowboy, along the gun's lines; chasing a line-up with each led him into the crowd)
            int stalled = Stall();
            if (m == null || stalled == 0)
                return new Vector2(8 * tile, 8 * tile - tile / 2f);
            var c = Center(m.position);
            // (the longer nothing goes down, the nearer the line is taken up: three tiles off, then one and a half. A
            // monster off every line was looked at from afar for whole sessions)
            bool hunting = stalled >= 2;
            float keep = hunting ? 1.5f * tile : 3 * tile;
            // the nearest point of each of its four lines (row, column, two diagonals)
            // (the cowboy's spot for each, allowing for where the bullets fly: six to the right of him up and down,
            // six above him across)
            var spots = new List<Vector2> { new Vector2(c.X - 6, me.Y), new Vector2(me.X, c.Y + 6) };
            float u = ((me.X - c.X) + (me.Y - c.Y)) / 2f;
            spots.Add(new Vector2(c.X + u, c.Y + u));
            float w = ((me.X - c.X) - (me.Y - c.Y)) / 2f;
            spots.Add(new Vector2(c.X + w, c.Y - w));
            // (never out to an edge or a corner: monsters come in from all four sides, and a corner was where a life
            // was lost, boxed in)
            Vector2 Inside(Vector2 p) => new Vector2(Math.Clamp(p.X, 3 * tile, 13 * tile), Math.Clamp(p.Y, 3 * tile, 13 * tile));
            var best = spots.Select(p =>
            {
                // (not nearer to it than `keep`, along the same line)
                var off = p - c;
                float d = off.Length();
                if (d < keep)
                    p = d < 0.01f ? c + new Vector2(0, keep) : c + off / d * keep;
                // (and when hunting, not farther than `keep` either)
                else if (hunting)
                    p = c + off / d * keep;
                return hunting ? p : Inside(p);
            }).Where(p => !Blocked(p) && ClearShot(p, c)).OrderBy(p => Vector2.Distance(p, me)).Cast<Vector2?>().FirstOrDefault();
            return best ?? new Vector2(8 * tile, 8 * tile);
        }

        /// <summary>The fire buttons: the line that hits the monster nearest to reaching the cowboy (a monster is hit
        /// when the line passes within its half-width plus a bullet's, at the spot it will be in when the bullet gets
        /// there); with none in any line, the line nearest the most pressing monster.</summary>
        private static IEnumerable<Keys> Aim(Vector2 me)
        {
            if (AbigailGame.monsters.Count == 0)
                yield break;
            float bullet = Math.Max(AbigailGame.bulletSpeed, 4f);
            int bestLine = -1;
            float bestWhen = float.MaxValue;
            var lineWorth = new float[8];
            int imminentLine = -1;
            int closeLine = 0;
            float closeMiss = float.MaxValue;
            var first = Nearest(me);
            foreach (var m in AbigailGame.monsters)
            {
                var c = Center(m.position);
                var v = velocity.TryGetValue(m, out var vv) ? vv : Vector2.Zero;
                // (frames until its box meets the cowboy's, not until the middles meet: a mummy touching him cornerwise
                // was still "47 frames off" by its middle, and the gun fired on another line)
                float gapNow = Math.Max(Math.Abs(c.X - me.X) - m.position.Width / 2f - PlayerHalf, Math.Abs(c.Y - me.Y) - m.position.Height / 2f - PlayerHalf);
                float when = Math.Max(gapNow, 0f) / Math.Max(m.speed, 1f);
                for (int k = 0; k < 8; k++)
                {
                    // (from where the game sets the bullet off: not the cowboy's middle)
                    var from = me + Muzzle(k);
                    var rel = c - from;
                    float along = Vector2.Dot(rel, Lines[k]);
                    if (along <= 0)
                        continue;
                    var at = c + v * (along / bullet) - from;
                    along = Vector2.Dot(at, Lines[k]);
                    if (along <= 0)
                        continue;
                    float perp = Math.Abs(at.X * Lines[k].Y - at.Y * Lines[k].X);
                    float reach = Reach(m, k);
                    if (perp <= reach && ClearShot(from, from + Lines[k] * along))
                    {
                        // (a line is worth the monsters on it, the soonest to arrive the most)
                        lineWorth[k] += 1f / (1f + when / 30f);
                        if (when < bestWhen)
                        {
                            bestWhen = when;
                            if (when < Imminent)
                                imminentLine = k;
                        }
                    }
                    if (m == first && perp - reach < closeMiss)
                    {
                        closeMiss = perp - reach;
                        closeLine = k;
                    }
                }
            }
            for (int k = 0; k < 8; k++)
                if (lineWorth[k] > 0 && (bestLine < 0 || lineWorth[k] > lineWorth[bestLine]))
                    bestLine = k;
            // (but a monster about to reach the cowboy is shot first, whatever crowds the other lines: one came down on
            // him in his own line while the gun fired at a group further off)
            if (imminentLine >= 0)
                bestLine = imminentLine;
            int line = bestLine >= 0 ? bestLine : closeLine;
            aimed = bestLine >= 0 ? $"firing on line {line}" : $"no clear line (nearest {closeLine})";
            // 0 right, 1 down-right, 2 down, 3 down-left, 4 left, 5 up-left, 6 up, 7 up-right
            if (line == 7 || line == 0 || line == 1)
                yield return Keys.ShootRight;
            if (line == 3 || line == 4 || line == 5)
                yield return Keys.ShootLeft;
            if (line == 1 || line == 2 || line == 3)
                yield return Keys.ShootDown;
            if (line == 5 || line == 6 || line == 7)
                yield return Keys.ShootUp;
        }

        /// <summary>The shop's order of buying (lower first; 99 = not wanted): ammo first (each level a point more of damage,
        /// double at the first: the late waves' mummies take six shots), then fire rate, the spread pistol, boots and
        /// the badge. Never a life: a run without one lost is the only run that counts.</summary>
        private static int Want(int item)
        {
            if (item == AbigailGame.ITEM_AMMO1 || item == AbigailGame.ITEM_AMMO2 || item == AbigailGame.ITEM_AMMO3)
                return 1;
            if (item == AbigailGame.ITEM_FIRESPEED1 || item == AbigailGame.ITEM_FIRESPEED2 || item == AbigailGame.ITEM_FIRESPEED3)
                return 2;
            if (item == AbigailGame.ITEM_SPREADPISTOL)
                return 3;
            if (item == AbigailGame.ITEM_RUNSPEED1 || item == AbigailGame.ITEM_RUNSPEED2)
                return 4;
            if (item == AbigailGame.ITEM_STAR)
                return 5;
            return 99;
        }
    }
}

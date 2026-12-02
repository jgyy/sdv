// The Prairie King's look-ahead: the next frames played out in a copy of the arena, for every way the stick can go
// now and every way after a turn, with the gun firing as the autopilot fires it. Its monsters move as the game moves
// them (a ground monster steps along the longer of its two distances to the cowboy, at its own speed; a flyer comes
// straight on; a spikey rolls to its own spot and a curled one stays put), its bullets fly and hit as the game's do
// (a 12-pixel square from the muzzle, into the monster's box; only tiles of type 7 stop them), and a monster shot
// down is gone. So a way is not only judged by the room it leaves: standing in line with what comes, the gun clears
// it, and a way that dodges into the open where nothing can be shot is seen for what it is.
//
// The way chosen is the one that lives longest; among those that live through the look-ahead, the one that kills
// most, keeps the widest gap and ends nearest the goal (a dropped coin or power-up, else the middle).

using System;
using System.Linq;
using Microsoft.Xna.Framework;
using StardewValley.Minigames;

namespace SdvBotBridge
{
    internal static partial class Arcade
    {
        /// <summary>Frames the look-ahead runs, and the frame its second way begins.</summary>
        private const int SimHorizon = 60;
        private const int SimSplit = 20;
        /// <summary>The look-ahead is run every third frame; the way it chose is held in between.</summary>
        private const int SimEvery = 3;
        /// <summary>Monsters it moves: the nearest (the rest cannot reach the cowboy within it).</summary>
        private const int SimFoes = 18;
        private const float FrameMs = 1000f / 60f;
        /// <summary>What a monster shot down is worth to a way, and what a pixel of gap is (up to a tile).</summary>
        private const float KillWorth = 15f;
        private const float GapWorth = 0.5f;
        /// <summary>What the edge's band costs a way's end (a point a tile in) and what the crowd about it costs (a
        /// point per monster per tile squared of nearness, within five tiles).</summary>
        private const float SimEdge = 10f;
        private const float SimCrowd = 6f;

        private struct SimFoe
        {
            public float X, Y, HalfW, HalfH, Speed, DestX, DestY;
            public int Hp;
            /// <summary>0 steps along the longer distance (ground), 1 straight on (flyer, boss), 2 to its own spot,
            /// 3 stays put.</summary>
            public byte Kind;
        }

        private struct SimShot
        {
            public float X, Y, Vx, Vy;
            public int Damage;
        }

        private struct SimHazard
        {
            public float X, Y, Vx, Vy;
        }

        private static readonly SimFoe[] baseFoes = new SimFoe[SimFoes];
        private static readonly SimFoe[] runFoes = new SimFoe[SimFoes];
        private static readonly SimShot[] baseShots = new SimShot[64];
        private static readonly SimShot[] runShots = new SimShot[192];
        private static readonly SimHazard[] baseHazards = new SimHazard[64];
        private static readonly SimHazard[] runHazards = new SimHazard[64];
        private static int nFoes, nShots, nHazards;
        private static readonly bool[,] passable = new bool[16, 16];
        /// <summary>Steps from each tile to the goal's, round the walls (a goal behind a fence pulled the cowboy
        /// straight at the fence, and he stood against it for three minutes).</summary>
        private static readonly int[,] goalSteps = new int[16, 16];
        private static readonly bool[,] stopsShots = new bool[16, 16];
        private static float simSpeed, simDelay, simShotTimer;
        private static int simDamage;
        private static (int dx, int dy) simWay = (0, 0);
        private static int simFrame = -100;
        private static string simWhy = "";
        private static Vector2 simGoal;

        /// <summary>The frame's state into the look-ahead's buffers.</summary>
        private static void SimLoad(AbigailGame g, Vector2 me, int tile, float speed)
        {
            for (int x = 0; x < 16; x++)
                for (int y = 0; y < 16; y++)
                {
                    passable[x, y] = AbigailGame.isMapTilePassable(AbigailGame.map[x, y]);
                    stopsShots[x, y] = AbigailGame.map[x, y] == 7;
                }
            nFoes = 0;
            foreach (var m in AbigailGame.monsters.OrderBy(m => Math.Max(Math.Abs(Center(m.position).X - me.X) - m.position.Width / 2f, Math.Abs(Center(m.position).Y - me.Y) - m.position.Height / 2f)).Take(SimFoes))
            {
                var c = Center(m.position);
                var f = new SimFoe { X = c.X, Y = c.Y, HalfW = m.position.Width / 2f, HalfH = m.position.Height / 2f, Hp = Math.Max(m.health, 1), Speed = Math.Max(m.speed, 1) };
                var target = TargetOf(m);
                if (m.type == 6 && (m.special || m.invisible))
                    f.Kind = 3;
                else if (m.type < 0 || m.flyer)
                {
                    // (a flyer's push toward the cowboy is held to its speed on each axis: cornerwise, half as fast again)
                    f.Kind = 1;
                    f.Speed = Math.Max(m.speed, 1) * (m.flyer ? 1.4f : 1f);
                }
                else if (target != Point.Zero)
                {
                    f.Kind = 2;
                    f.DestX = target.X + f.HalfW;
                    f.DestY = target.Y + f.HalfH;
                }
                baseFoes[nFoes++] = f;
            }
            nShots = 0;
            foreach (var b in g.bullets)
            {
                if (nShots >= baseShots.Length)
                    break;
                baseShots[nShots++] = new SimShot { X = b.position.X + 6, Y = b.position.Y + 6, Vx = b.motion.X, Vy = b.motion.Y, Damage = b.damage };
            }
            nHazards = 0;
            foreach (var b in AbigailGame.enemyBullets)
            {
                if (nHazards >= baseHazards.Length)
                    break;
                baseHazards[nHazards++] = new SimHazard { X = b.position.X + 7.5f, Y = b.position.Y + 7.5f, Vx = b.motion.X, Vy = b.motion.Y };
            }
            simSpeed = speed;
            // (the game's own reckoning of the time between shots: three quarters for each gun bought, a quarter with
            // the machine gun, half again with the shotgun's spread)
            float delay = g.shootingDelay;
            for (int i = 0; i < g.fireSpeedLevel; i++)
                delay = delay * 3 / 4;
            if (g.activePowerups.ContainsKey(3))
                delay /= 4;
            if (g.activePowerups.ContainsKey(7))
                delay = delay * 3 / 2;
            simDelay = Math.Max(delay, FrameMs);
            simShotTimer = g.shotTimer;
            simDamage = Math.Max(g.bulletDamage, 1);
        }

        /// <summary>The cowboy's box (24 pixels, about his middle) clear of the map's walls and edges.</summary>
        private static bool SimFree(float x, float y)
        {
            float l = x - PlayerHalf, r = x + PlayerHalf - 1, t = y - PlayerHalf, b = y + PlayerHalf - 1;
            if (l < 0 || t < 0 || r >= 16 * 48 || b >= 16 * 48)
                return false;

            return passable[(int)l / 48, (int)t / 48] && passable[(int)r / 48, (int)t / 48] && passable[(int)l / 48, (int)b / 48] && passable[(int)r / 48, (int)b / 48];
        }

        /// <summary>Where a bullet on line `k` begins, its middle against the cowboy's (`spawnBullets`: right 22 out and
        /// 6 up, left 10 out and 6 up, up 22 out and 6 right, down 10 out and 6 right; cornerwise taken from the muzzle
        /// line). Begun at his middle, a shot came frames late in a close race, and the race was lost.</summary>
        private static Vector2 SpawnAt(int k) => k switch
        {
            0 => new Vector2(22, -6),
            4 => new Vector2(-10, -6),
            6 => new Vector2(6, -22),
            2 => new Vector2(6, 10),
            _ => Muzzle(k),
        };

        /// <summary>A ground monster's step toward (tx, ty): along the longer distance, else the other way when a wall
        /// is in the way, else none. (Walked through walls, an orc behind a fence "came into the line of fire" in every
        /// look-ahead, and the cowboy stood waiting for the kill until the visit ran out.)</summary>
        private static void FoeStep(ref SimFoe f, float tx, float ty)
        {
            float dx = tx - f.X, dy = ty - f.Y;
            float sx = Math.Sign(dx) * Math.Min(f.Speed, Math.Abs(dx)), sy = Math.Sign(dy) * Math.Min(f.Speed, Math.Abs(dy));
            bool across = Math.Abs(dx) > Math.Abs(dy);
            if (across ? sx != 0 && FoeFree(f.X + sx, f.Y, f) : sy != 0 && FoeFree(f.X, f.Y + sy, f))
            {
                if (across)
                    f.X += sx;
                else
                    f.Y += sy;
            }
            else if (across ? sy != 0 && FoeFree(f.X, f.Y + sy, f) : sx != 0 && FoeFree(f.X + sx, f.Y, f))
            {
                if (across)
                    f.Y += sy;
                else
                    f.X += sx;
            }
        }

        /// <summary>A monster's box (a little inside its edges) clear of the walls.</summary>
        private static bool FoeFree(float x, float y, in SimFoe f)
        {
            float l = x - f.HalfW + 3, r = x + f.HalfW - 4, t = y - f.HalfH + 3, b = y + f.HalfH - 4;
            if (l < 0 || t < 0 || r >= 768 || b >= 768)
                return true;
            return passable[(int)l / 48, (int)t / 48] && passable[(int)r / 48, (int)t / 48] && passable[(int)l / 48, (int)b / 48] && passable[(int)r / 48, (int)b / 48];
        }

        /// <summary>In the mouth of a gate, where monsters come in (one came in on the cowboy standing beside the left
        /// gate, the nearest monster on the field three tiles off).</summary>
        private static bool InGate(float x, float y)
        {
            float tx = x / 48f, ty = y / 48f;
            bool across = ty > 6.6f && ty < 10.4f, along = tx > 6.6f && tx < 10.4f;
            return across && (tx < 2.2f || tx > 13.8f) || along && (ty < 2.2f || ty > 13.8f);
        }

        /// <summary>The line the gun fires on from (px, py): the one with the monster soonest to arrive on it (the
        /// nearest one's nearest line when none is on any).</summary>
        private static int SimAim(float px, float py) => AimOn(runFoes, nFoes, px, py);

        /// <summary>The gun's line in the game itself, by the very rule the look-ahead fires by (the monsters as they are
        /// this frame): the look-ahead's kills are its own aim's, and with the older aim's line in the game the kill it
        /// had counted on never came, and a mushroom walked into the cowboy.</summary>
        private static int GameAim(AbigailGame g, Vector2 me, int tile, float speed)
        {
            if (simFrame != frame)
                SimLoad(g, me, tile, speed);
            return AimOn(baseFoes, nFoes, me.X, me.Y);
        }

        /// <summary>The fire buttons for a line (0 right, then clockwise).</summary>
        private static System.Collections.Generic.IEnumerable<StardewValley.Minigames.AbigailGame.GameKeys> Shoot(int line)
        {
            if (line == 7 || line == 0 || line == 1)
                yield return StardewValley.Minigames.AbigailGame.GameKeys.ShootRight;
            if (line == 3 || line == 4 || line == 5)
                yield return StardewValley.Minigames.AbigailGame.GameKeys.ShootLeft;
            if (line == 1 || line == 2 || line == 3)
                yield return StardewValley.Minigames.AbigailGame.GameKeys.ShootDown;
            if (line == 5 || line == 6 || line == 7)
                yield return StardewValley.Minigames.AbigailGame.GameKeys.ShootUp;
        }

        private static int AimOn(SimFoe[] foes, int n, float px, float py)
        {
            int best = -1, fallback = 0;
            float bestWhen = float.MaxValue, nearest = float.MaxValue;
            for (int i = 0; i < n; i++)
            {
                ref var f = ref foes[i];
                if (f.Hp <= 0)
                    continue;
                float gap = Math.Max(Math.Abs(f.X - px) - f.HalfW - PlayerHalf, Math.Abs(f.Y - py) - f.HalfH - PlayerHalf);
                float when = Math.Max(gap, 0f) / Math.Max(f.Speed, 1f);
                float missBest = float.MaxValue;
                int missLine = 0;
                for (int k = 0; k < 8; k++)
                {
                    var mz = Muzzle(k);
                    float rx = f.X - (px + mz.X), ry = f.Y - (py + mz.Y);
                    float along = rx * Lines[k].X + ry * Lines[k].Y;
                    if (along <= 0)
                        continue;
                    float perp = Math.Abs(rx * Lines[k].Y - ry * Lines[k].X);
                    float half = Math.Max(f.HalfW, f.HalfH) + 6f;
                    float reach = k % 2 == 0 ? half - 2f : half * 1.41f - 3f;
                    if (perp <= reach && when < bestWhen)
                    {
                        bestWhen = when;
                        best = k;
                    }
                    if (perp - reach < missBest)
                    {
                        missBest = perp - reach;
                        missLine = k;
                    }
                }
                if (gap < nearest)
                {
                    nearest = gap;
                    fallback = missLine;
                }
            }
            return best >= 0 ? best : fallback;
        }

        /// <summary>One way for the first frames and another after, played out: (frames lived, past the look-ahead
        /// when never struck; monsters shot down; the least gap kept; where the cowboy ends).</summary>
        private static (int alive, int kills, float gap, Vector2 end, float near) SimRun(Vector2 me, (int dx, int dy) first, (int dx, int dy) then)
        {
            // (how near the goal the way comes, and how soon: judged by where it ends, a way that waited and then went
            // ended nearer a prize than one that went at once and walked past it, and the cowboy waited for ever)
            float near = GoalDistance(me, simGoal, 48);
            Array.Copy(baseFoes, runFoes, nFoes);
            Array.Copy(baseShots, runShots, nShots);
            Array.Copy(baseHazards, runHazards, nHazards);
            int shots = nShots;
            float px = me.X, py = me.Y, timer = simShotTimer, minGap = 48f;
            int kills = 0;
            for (int t = 1; t <= SimHorizon; t++)
            {
                var way = t <= SimSplit ? first : then;
                // the cowboy: a step on each axis, each stopped by the walls by itself (the game slides him along them)
                float step = way.dx != 0 && way.dy != 0 ? simSpeed * 2f / 3f : simSpeed;
                // (a gate's mouth is not walked into; from inside one any way is open)
                bool inGate = InGate(px, py);
                if (way.dx != 0 && SimFree(px + way.dx * step, py) && (inGate || !InGate(px + way.dx * step, py)))
                    px += way.dx * step;
                if (way.dy != 0 && SimFree(px, py + way.dy * step) && (inGate || !InGate(px, py + way.dy * step)))
                    py += way.dy * step;
                if ((t & 3) == 0 || t == SimHorizon)
                    near = Math.Min(near, GoalDistance(new Vector2(px, py), simGoal, 48) + t * 0.01f);
                // the gun
                timer -= FrameMs;
                if (timer <= 0 && shots < runShots.Length)
                {
                    int k = SimAim(px, py);
                    var mz = SpawnAt(k);
                    // (eight pixels a frame straight, five on each axis cornerwise: `spawnBullets`)
                    float v = k % 2 == 0 ? 8f : 5f;
                    float vx = Math.Abs(Lines[k].X) > 0.1f ? Math.Sign(Lines[k].X) * v : 0f, vy = Math.Abs(Lines[k].Y) > 0.1f ? Math.Sign(Lines[k].Y) * v : 0f;
                    runShots[shots++] = new SimShot { X = px + mz.X, Y = py + mz.Y, Vx = vx, Vy = vy, Damage = simDamage };
                    timer += simDelay;
                }
                // the bullets, into the monsters
                for (int s = 0; s < shots; s++)
                {
                    ref var b = ref runShots[s];
                    if (b.Damage <= 0)
                        continue;
                    b.X += b.Vx;
                    b.Y += b.Vy;
                    if (b.X < 0 || b.Y < 0 || b.X >= 768 || b.Y >= 768 || stopsShots[(int)b.X / 48, (int)b.Y / 48])
                    {
                        b.Damage = 0;
                        continue;
                    }
                    for (int i = 0; i < nFoes; i++)
                    {
                        ref var f = ref runFoes[i];
                        if (f.Hp <= 0 || Math.Abs(b.X - f.X) >= 6 + f.HalfW || Math.Abs(b.Y - f.Y) >= 6 + f.HalfH)
                            continue;
                        int dealt = Math.Min(b.Damage, f.Hp);
                        f.Hp -= dealt;
                        b.Damage -= dealt;
                        if (f.Hp <= 0)
                            kills++;
                        break;
                    }
                }
                // the monsters
                for (int i = 0; i < nFoes; i++)
                {
                    ref var f = ref runFoes[i];
                    if (f.Hp <= 0)
                        continue;
                    switch (f.Kind)
                    {
                        case 0:
                            FoeStep(ref f, px, py);
                            break;
                        case 1:
                            {
                                float dx = px - f.X, dy = py - f.Y, d = (float)Math.Sqrt(dx * dx + dy * dy);
                                if (d > 0.01f)
                                {
                                    f.X += dx / d * Math.Min(f.Speed, d);
                                    f.Y += dy / d * Math.Min(f.Speed, d);
                                }
                                break;
                            }
                        case 2:
                            FoeStep(ref f, f.DestX, f.DestY);
                            break;
                    }
                    float gap = Math.Max(Math.Abs(f.X - px) - f.HalfW - PlayerHalf, Math.Abs(f.Y - py) - f.HalfH - PlayerHalf);
                    // (a margin for what the copy does not get exactly, more for the fast: a mushroom "shot as it stepped
                    // into the line" reached the cowboy in the same frame)
                    if (gap < 2f + f.Speed)
                        return (t, kills, gap, new Vector2(px, py), near);
                    if (gap < minGap)
                        minGap = gap;
                }
                // the outlaw's bullets
                for (int h = 0; h < nHazards; h++)
                {
                    ref var b = ref runHazards[h];
                    b.X += b.Vx;
                    b.Y += b.Vy;
                    if (Math.Abs(b.X - px) < 7.5f + PlayerHalf && Math.Abs(b.Y - py) < 7.5f + PlayerHalf)
                        return (t, kills, -1f, new Vector2(px, py), near);
                }
            }
            return (SimHorizon + 1, kills, minGap, new Vector2(px, py), near);
        }

        /// <summary>Steps from every tile to the goal's (breadth first over the open tiles, corners not cut).</summary>
        private static void GoalSteps(Vector2 goal, int tile)
        {
            for (int x = 0; x < 16; x++)
                for (int y = 0; y < 16; y++)
                    goalSteps[x, y] = int.MaxValue;
            int gx = Math.Clamp((int)(goal.X / tile), 0, 15), gy = Math.Clamp((int)(goal.Y / tile), 0, 15);
            var queue = new System.Collections.Generic.Queue<(int, int)>();
            goalSteps[gx, gy] = 0;
            queue.Enqueue((gx, gy));
            while (queue.Count > 0)
            {
                var (x, y) = queue.Dequeue();
                foreach (var (dx, dy) in Ways)
                {
                    int nx = x + dx, ny = y + dy;
                    if ((dx == 0 && dy == 0) || nx < 0 || ny < 0 || nx > 15 || ny > 15 || !passable[nx, ny] || goalSteps[nx, ny] != int.MaxValue)
                        continue;
                    if (dx != 0 && dy != 0 && (!passable[x + dx, y] || !passable[x, y + dy]))
                        continue;
                    goalSteps[nx, ny] = goalSteps[x, y] + 1;
                    queue.Enqueue((nx, ny));
                }
            }
        }

        /// <summary>How far a spot is from the goal in tiles, round the walls: the steps from its tile, plus the way
        /// across the tile (the straight distance when the goal's tile is its own or cannot be reached).</summary>
        private static float GoalDistance(Vector2 at, Vector2 goal, int tile)
        {
            int x = Math.Clamp((int)(at.X / tile), 0, 15), y = Math.Clamp((int)(at.Y / tile), 0, 15);
            int steps = goalSteps[x, y];
            if (steps == 0 || steps == int.MaxValue)
                return Vector2.Distance(at, goal) / tile;
            // (across this tile, toward the neighbour a step nearer: a pull toward the tile's own middle would hold the
            // cowboy there)
            float best = float.MaxValue;
            foreach (var (dx, dy) in Ways)
            {
                int nx = x + dx, ny = y + dy;
                if ((dx == 0 && dy == 0) || nx < 0 || ny < 0 || nx > 15 || ny > 15 || goalSteps[nx, ny] != steps - 1)
                    continue;
                var next = steps - 1 == 0 ? goal : new Vector2(nx * tile + tile / 2f, ny * tile + tile / 2f);
                best = Math.Min(best, Vector2.Distance(at, next) / tile);
            }
            return best == float.MaxValue ? steps : steps - 1 + best;
        }

        /// <summary>The way to take now, by the look-ahead (run every few frames, held between); `why` says how it
        /// judged the way taken.</summary>
        private static (int dx, int dy) SimChoose(AbigailGame g, Vector2 me, float speed, int tile, Vector2 goal, float pull)
        {
            if (frame - simFrame < SimEvery)
                return simWay;
            simFrame = frame;
            SimLoad(g, me, tile, speed);
            GoalSteps(goal, tile);
            simGoal = goal;
            float bestScore = float.MinValue;
            (int dx, int dy) bestWay = (0, 0);
            var lines = new System.Text.StringBuilder();
            foreach (var first in Ways)
            {
                float wayScore = float.MinValue;
                (int alive, int kills, float gap) wayBest = (0, 0, 0f);
                bool moves = first == (0, 0);
                foreach (var then in Ways)
                {
                    var (alive, kills, gap, end, near) = SimRun(me, first, then);
                    if (Vector2.Distance(end, me) > 2f)
                        moves = true;
                    float score;
                    if (alive <= SimHorizon)
                        score = alive * 100f;
                    else
                    {
                        // (living through it: kills, room, and the goal: a drop, a spot in line with a monster nothing has
                        // shot for a while, or the middle)
                        // (and the crowd: in the mummies' wave the slow crowd three tiles off was nothing within the
                        // look-ahead, until it had closed in on every side; nine lives in twelve went so)
                        score = (SimHorizon + 1) * 100f + kills * KillWorth + Math.Min(gap, 48f) * GapWorth - near * pull - SimEdge * Edge(end, tile) - SimCrowd * Crowd(end, tile) - (InGate(end.X, end.Y) ? 100f : 0f);
                    }
                    if (score > wayScore)
                    {
                        wayScore = score;
                        wayBest = (alive, kills, gap);
                    }
                }
                // (the way in hand keeps a point: two near-equal ways chosen afresh each time made the cowboy flicker.
                // Not a way that goes nowhere: kept for that point, a step into a fence was taken for eight minutes)
                if (first == simWay && moves)
                    wayScore += 1f;
                if (!moves)
                    wayScore -= 50f;
                lines.Append($"{first.dx},{first.dy}={(wayBest.alive > SimHorizon ? "lives" : "dies@" + wayBest.alive)}/k{wayBest.kills}/g{wayBest.gap:0} ");
                if (wayScore > bestScore)
                {
                    bestScore = wayScore;
                    bestWay = first;
                }
            }
            simWay = bestWay;
            simWhy = lines.ToString() + $"| me {me.X / tile:0.00},{me.Y / tile:0.00} goal {goal.X / tile:0.00},{goal.Y / tile:0.00} pull {pull:0}";
            return bestWay;
        }
    }
}

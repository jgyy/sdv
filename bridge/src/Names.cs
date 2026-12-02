// Names for whatever the farm brings into the world: animals bought or born, the pet, the horse, the children.
// Real first names (about 3,100 common US given names, Social Security baby-name records 1940-2008; villagers' names
// left out), picked at random, never one already in use by an animal, a child, a pet, a horse or a villager.

using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
using StardewValley;
using StardewValley.Characters;
using StardewValley.Events;

namespace SdvBotBridge
{
    internal static class Names
    {
        private static readonly Random Dice = new Random();
        private static string[] boys;
        private static string[] girls;

        private static string[] Load(string which)
        {
            var asm = Assembly.GetExecutingAssembly();
            using var stream = asm.GetManifestResourceStream($"names.{which}.txt");
            if (stream == null)
                return new[] { "Rowan", "Ellis", "Morgan", "Avery", "Quinn", "Parker", "Reese", "Jordan" };
            using var reader = new StreamReader(stream);
            return reader.ReadToEnd().Split('\n').Select(s => s.Trim()).Where(s => s.Length > 0).ToArray();
        }

        private static string[] Boys => boys ??= Load("boys");
        private static string[] Girls => girls ??= Load("girls");

        /// <summary>Every name in use: the farm's animals, the farmer's children, pets and horses, the villagers.</summary>
        public static HashSet<string> Taken()
        {
            var taken = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            try
            {
                foreach (var a in Game1.getFarm()?.getAllFarmAnimals() ?? Enumerable.Empty<FarmAnimal>())
                    taken.Add(a.Name);
                Utility.ForEachCharacter(c =>
                {
                    taken.Add(c.Name);
                    return true;
                });
                foreach (var f in Game1.getAllFarmers())
                    taken.Add(f.Name);
            }
            catch (Exception)
            {
                // a half-loaded world: the names known so far will do
            }
            return taken;
        }

        /// <summary>A random free name: a boy's or a girl's when the sex is known, else either.</summary>
        public static string Pick(bool? male = null)
        {
            var taken = Taken();
            string[] pool = male == true ? Boys : male == false ? Girls : Dice.Next(2) == 0 ? Boys : Girls;
            for (int i = 0; i < 200; i++)
            {
                string name = pool[Dice.Next(pool.Length)];
                if (!taken.Contains(name))
                    return name;
            }
            var free = pool.Where(n => !taken.Contains(n)).ToList();
            return free.Count > 0 ? free[Dice.Next(free.Count)] : pool[Dice.Next(pool.Length)] + " " + pool[Dice.Next(pool.Length)][0];
        }

        /// <summary>What a naming menu on screen is for: a baby (with its sex), an animal, the pet or the horse.</summary>
        public static (string what, bool? male) Naming()
        {
            if (Game1.farmEvent is BirthingEvent birth)
            {
                bool male = ModEntry.Instance.Helper.Reflection.GetField<bool>(birth, "isMale").GetValue();
                return ("baby", male);
            }
            if (Game1.farmEvent != null)
                return ("animal", null);
            if (Game1.CurrentEvent != null)
                return ("pet", null);
            return ("horse", null);
        }
    }
}

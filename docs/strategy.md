# Strategy notes

How the bot plays, and what to work on next. The bot's own numbers (in the code's comments, and in `days.jsonl` and
`seasons.jsonl` once it has played) win where these notes disagree.

## A day

1. **Morning** (`plan::morning`): read the mail, watch the Queen of Sauce on Sundays and Wednesdays, the farm chores
   (harvest, water, clear dead crops, clear/till/plant the plot) until noon, the machines, then buy seeds for the empty
   plot tiles and plant them, then the errands (story steps, donations, purchases, each recipe once, the chest,
   furnace and scarecrow).
2. **Blocks** (`plan::next_block`): the best activity an hour of play can buy now, valued in Perfection points per hour
   (gold counted at the `gold_worth` knob, 20,000g a point by default). A second block of the same activity is worth
   0.6 of the first. A block that finds nothing to do is not tried again that day. Errands that wait for a shop to open
   cut the block short.
3. **Evening**: ship everything not kept, store what crowds the backpack, bed by about midnight.

## What is kept

`plan::keep`: tools, seeds, fertilizer, bait and tackle, crafting materials (wood, stone, ores, bars, coal, clay, sap,
hardwood, fiber, the obelisks' and the stardrop's ingredients), what an incomplete bundle or the museum wants,
ingredients of recipes known but not yet made, three of each gift a villager not yet at their maximum loves, and ten
pieces of food once the Mines are open. Everything else that sells is shipped; partly kept stacks are split.

## The fishing minigame

`tasks::fishing_bar`: a model-predictive controller over the game's exact bar physics, with the fish's path predicted
from its speed and target. Its tests replay the game's `BobberBar.update`: easy fish 100%, Catfish ~96%, Pufferfish
~93%, Octopus ~85%, legendary difficulty ~90%, with up to two frames of delay.

## Open work, roughly in order of Perfection points per effort

1. **A first live session.** Everything above is tested against a fake game; the first runs against the real one will
   find mismatches (map characters, door positions, menus the bot has not met).
2. **Animals**: a coop and a barn (Robin's building menu, through a `build` action in the bridge), animals from Marnie,
   daily care. Needed for the shipping collection, the Animal bundle and many recipes.
3. **Sprinklers and machines**: place quality and iridium sprinklers in the plot (then the hand-watering cap goes),
   kegs and preserves jars in rows near the chest (money for the clock and obelisks).
4. **Fetching ingredients on purpose** for recipes not yet cooked or crafted, instead of only using what happens to be
   carried.
5. **Marriage** (the bouquet at 8 hearts, the Mermaid's Pendant at 10, a house upgrade): the spouse's stardrop and
   the dateable villagers' last hearts.
6. **The Wizard's buildings**: the Magic Ink quest (the Dark Talisman from the sewers' bug lair), then the four
   obelisks and the Golden Clock.
7. **The desert and Skull Cavern** (the bus, the Skull Key at floor 120): monster goals, desert fish and forage, the
   Desert obelisk's ingredients.
8. **Ginger Island** (the boat: 200 hardwood, 5 iridium bars, 5 battery packs): the 130 golden walnuts, the Island
   obelisk, island fish and crops.
9. **Crab pots, legendary fish, the Night Market submarine, the Fair's star tokens, the Old Master Cannoli.**

## Settings the learner tunes

`learn::CHOICES`: `gold_worth`, `fish_bias`, `mine_bias`, `social_bias`, `plot_growth`, `seed_budget`,
`hand_water_cap`. Each season plays one value of each, drawn by Thompson sampling from what the seasons that played it
gained (Perfection points plus gold at 1,000,000g a point).

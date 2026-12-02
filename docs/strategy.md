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
ingredients of recipes known but not yet made, three of each gift a villager not yet at their maximum loves, a few
cheap things many villagers like (to give), and ten pieces of food once the Mines are open. Everything else that sells
is shipped, with one of each kept material for the shipping collection; partly kept stacks are split.

## The fishing minigame

`tasks::fishing_bar`: a model-predictive controller over the game's exact bar physics, with the fish's path predicted
from its speed and target. Its tests replay the game's `BobberBar.update`: easy fish 100%, Catfish ~96%, Pufferfish
~93%, Octopus ~85%, legendary difficulty ~90%, with up to two frames of delay.

## Learned from the first live sessions (2026-11-29)

The fake game missed these; each is fixed, and worth remembering when adding anything:

* The fishing minigame (`BobberBar`) is a menu: anything that closes unknown menus must leave it alone. Casting needs
  the power set when the cast starts, and putting a catch away needs the tool button held, not clicked.
* Shore edges are walls on the map: a fishing spot is judged by where the bobber lands, not by the next tile.
* Shop counters are exact action strings (`Buy General`, `Buy Fish`); a substring also matches signposts.
* Turning (`face`) or eating mid-animation leaves the farmer frozen; both wait for the animation.
* Twelve backpack slots are mostly tools: hoard nothing until the pack or the chest has room, and never let a full pack
  end a day's work.
* A restart replays the day from the last save: what was placed that day is gone again.
* A pond's open water lies behind its edge tiles: the watering can is filled at any tile the game says refills it
  (`/map`'s `refill`). Until then the can ran dry on day 2 and only rain watered anything, silently.
* The profession choice at levels 5 and 10 is read from the mouse, not from a click: the bridge applies it itself.
* A weapon swings when the tool button is let go (`BeginUsingTool` then `EndUsingTool`); begun and not ended it never
  finishes, and `pressUseToolButton` or `leftClick` from a mod do nothing at all: check that monsters lose health. A
  swing a monster cuts into can hang too (seen about three times a floor): the bridge ends it after 45 updates.
* A Rock Crab in its shell takes no sword damage: after a few blows the pickaxe breaks the shell; whatever never
  loses health, or never comes closer, is left alone (the farmer would otherwise stand there until passing out).
* The game may wake the farmer in the bed, whose tiles are furniture to the map: walking steps out first (otherwise
  the whole day is lost to "stuck"). The night's screens can come up after the new date shows: the day is planned a
  couple of looks later.
* Ore is "kept", and machine inputs skipped kept items: the furnace stood empty. It takes ore directly now, and the
  machines are tended morning and evening.
* Debris (a green rain sprouts lots) must not make exits look unreachable: routes count it as crossable, and the
  walker clears it on the way.
* What the chest holds must be read afresh before each task: with a dawn-time view, something fetched for an errand
  that then failed counted as still stored, and the tidying shipped it (a museum artifact went that way).
* Collections are of objects: compare qualified ids, or a Charcoal Kiln `(BC)114` stands for artifact 114.
* Some things have no category to say they are for use (crab pots, geodes): keep them by id, or the shipping takes
  them.
* A talk aimed at a villager in a bedroom doorway pokes the door: its notice survives clicks and only closing it
  works. Any choice-less notice that stays up is closed after a few seconds, and an errand that keeps bringing the
  same one back is dropped.
* A meal never ends while the game runs at normal speed, and did whenever a monster was near: the speed-up stays on
  while eating.
* A meal takes a few seconds, can stall with a slime on top of the farmer, and one worthless bite heals nothing: hit
  first, then eat the most healing cheap food.
* Doors stay shut on closing days and for strangers: one that will not open is skipped until tomorrow.
* The elevator remembers every fifth floor only: short, late mining visits never get deeper (hence the long morning
  dives while the Mines are above floor 40).

## Open work, roughly in order of Perfection points per effort

1. **Animals**: a coop and a barn (Robin's building menu, through a `build` action in the bridge), animals from Marnie,
   daily care. Needed for the shipping collection, the Animal bundle and many recipes.
2. **Sprinklers and machines**: place quality and iridium sprinklers in the plot (then the hand-watering cap goes),
   kegs and preserves jars in rows near the chest (money for the clock and obelisks).
3. **Fetching ingredients on purpose** for recipes not yet cooked or crafted, instead of only using what happens to be
   carried or stored.
4. **Marriage** (the bouquet at 8 hearts, the Mermaid's Pendant at 10, a house upgrade): the spouse's stardrop and
   the dateable villagers' last hearts. The spouse is always of the farmer's other sex (`romance::may_marry`).
5. **The Wizard's buildings**: the Magic Ink quest (the Dark Talisman from the sewers' bug lair), then the four
   obelisks and the Golden Clock.
6. **The desert and Skull Cavern** (the bus, the Skull Key at floor 120): monster goals, desert fish and forage, the
   Desert obelisk's ingredients.
7. **Ginger Island** (the boat: 200 hardwood, 5 iridium bars, 5 battery packs): the 130 golden walnuts, the Island
   obelisk, island fish and crops.
8. **Legendary fish, the Night Market submarine, the Fair's star tokens, the Old Master Cannoli**.

## Settings the learner tunes

`learn::CHOICES`: `gold_worth`, `fish_bias`, `mine_bias`, `social_bias`, `plot_growth`, `seed_budget`,
`hand_water_cap`. Each season plays one value of each, drawn by Thompson sampling from what the seasons that played it
gained (Perfection points plus gold at 1,000,000g a point).

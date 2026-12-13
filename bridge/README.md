# SdvBot Bridge

A SMAPI mod that lets the Rust bot (`../src`) see and play Stardew Valley. It makes no decisions: it reports what the
player can see and carries out one simple action at a time through the game's own code paths. Stardew Valley only
loads .NET mods, so this part is C#; everything that decides what to do is in Rust.

Built and installed by `scripts/install_mod.sh` (into `Mods/SdvBotBridge`), which also disables mods that would fight
it (other auto-players, old copies of the bridge). It listens on `127.0.0.1:15540` (`config.json`: `Host`, `Port`,
`KeepRunningUnfocused`, `MuteWhenUnfocused`, `Speed`).

## Timing

Requests wait in a queue for the next frame. Actions are applied at the start of the frame (`UpdateTicking`), and
every answer is written after the frame has updated (`UpdateTicked`). So an action's answer already shows its effect,
and an answer the bot replies to at once reaches the very next frame, which the fishing minigame needs. Nothing is
answered off the game thread: a hung game answers nothing, and the bot's supervisor restarts it.

## Speed

`configure {"speed": N}` makes the game run N ordinary updates for every frame it draws (`src/Play/Speed.cs`): the
clock, walking, tool swings and NPCs all go N times faster, in step. The extra updates are a copy of `Game1.Update`
(a Harmony reverse patch) run inside it, beneath SMAPI's per-frame work, so requests, SMAPI's events and drawing still
happen once a frame. The game runs at normal speed with no world loaded, with a menu open, overnight, while a cast
charges or a bite waits to be hooked, and with a monster within 6 tiles (never while eating: a meal does not end at normal speed); extra updates stop for the frame after 13 ms, and turn
themselves off after repeated errors. `config.json`'s `Speed` (default 1) applies until the bot says otherwise.

## Being watched

`configure {"human": true}` (the bot's default; `--no-human` leaves it off) has actions acted out before they are done
(`src/Play/Mouse/`):

- **The pointer** (`Pointer`) glides along a slightly curved way, and shows each click as a ring with a little mouse
  beside it (left or right button), and what is being dragged under it. The game is told the mouse is there (the
  position only, never a button), so its own highlights and tooltips follow. A click of your real mouse takes over; the
  pointer is back once it has been still for three seconds.
- **Menus** are the game's own, opened for what is done with items: the backpack (equip, trash, bait, a thing picked
  from below the toolbar), the crafting or cooking page, a chest, the shipping bin, the elevator, the journal, the Help
  Wanted board. On menus already up (dialogue, shops, the geode anvil ...) the pointer goes to the button and clicks.
- **The action itself** is unchanged: it runs through the same code, with the same checks and answer, plus `shown_ms`.
  The request is answered when the show is over (eight seconds at most; past that the rest is done at once).
- **No show** where the bot reacts to the frame (hooking and the fishing minigame, swings with a monster within 5
  tiles), where the farmer cannot move, and for walking.

## The screen

"Windowed borderless" is a full-screen window, which the game takes to be as large as the screen: it draws for the
display's size. On a MacBook with a camera notch the window is shorter than that (macOS keeps it below the notch),
so the top of the picture was cut off and the mouse was off by the same rows. `src/Screen.cs` asks the window itself
(SDL) after every frame, and once it has kept its size for a quarter of a second sets the size the game prefers to
it and has the game resize, its own way. A window with a frame and "Fullscreen" at a chosen resolution are left to
the game. `GET /screen` shows both sizes.

## Sources

`src/ModEntry.cs` (the entry point, the request queue), `src/Server.cs` (HTTP), `src/Util.cs`, `src/Screen.cs` (the
picture kept at its window's size); `src/Read/` what the bot sees (`Snapshot`, `Maps`, `Progress`, `DataExport`);
`src/Play/` what it does (`Actions`, `Menus`, `Fishing`, `Speed`); `src/Play/Mouse/` how it is acted out (`Pointer`,
`Show`, `Scenes`).

## Endpoints

| Request | Answer |
|---|---|
| `GET /` | `{ok, bridge, version, build, game, tick, ready, speed, speed_now, human, mods}`: `build` is a hash of the DLL this bridge was loaded from, `mods` the ids of every mod SMAPI loaded, `speed_now` the updates run last frame |
| `GET /state` | `tick`, `ready`, `title`, `saves`, `time`, `player`, `inventory`, `menu`, `event`, `fishing`, `here` |
| `GET /map?location=Name` | `tiles` (one character a tile, see `src/world/map.rs`), `dig`, `refill` (tiles the watering can fills at), `warps`, `doors`, `actions`, `spots` |
| `GET /graph` | every location's exits (warps and doors), for routing |
| `GET /npcs` | every villager: location, tile, talked/gifted today, gifts this week, points, birthday |
| `GET /progress` | Perfection's inputs counted the game's way: shipped, fish, cooking, crafting, friends, stardrops, walnuts, obelisks, clock, monster goals, bundles, museum |
| `GET /chests` | every chest on the farm, in its buildings and in the farmhouse, with what it holds |
| `GET /screen` | `picture` (the size drawn), `preferred` (the size the game lays out for), `window` (its real size when it is a full-screen window, else null), `fits` (how often the picture was set to the window's size) |
| `GET /events?location=` | a location's cutscenes not yet seen, the events seen and the mail received (to see what triggers what) |
| `GET /data?name=` | `objects`, `crops`, `fish`, `cooking`, `crafting`, `bundles`, `villagers`, `tastes`, `monsters`, `museum` |
| `POST /act {"action": ...}` | `{"status": "ok", ...}` or `{"status": "error", "error": ...}` (HTTP 409) |

## Actions

| Action | Parameters | Done through |
|---|---|---|
| `walk` | `path: [[x, y], ...]` | the game's `PathFindController` with the bot's path |
| `walk_to` | `x, y` | the game's own pathfinding (the bot's fallback) |
| `step`, `warp`, `face` | `dir` / - / `dir` or `x, y` | |
| `use_tool` | `slot, x, y` | facing the tile, `Farmer.BeginUsingTool` (weapons also `EndUsingTool`: the button let go; a swing still going after 45 updates is ended) |
| `interact` | `x, y, slot?` | `Game1.tryToCheckAt` (holding the slot's item: gifts, machine inputs) |
| `place` | `slot, x, y` | `Utility.tryToPlaceItem` |
| `ship` | `items: [[slot, count]]` | the shipping bin's own click (`ShippingBin.leftClicked`) |
| `store` | `x, y, slots` | the chest's `addItem` |
| `eat` | `slot` | `Farmer.eatHeldObject`; a food not yet in hand is only held, and eaten when asked again |
| `withdraw` | `x, y, items: [[id, count]]` | taking from a chest in reach |
| `trash` | `slots` | the inventory's trash can (never tools) |
| `attach` | `rod, slot` | bait or tackle onto a rod (`Tool.attach`) |
| `tv` | - | the farmhouse television, from within three tiles |
| `craft` | `name, cooking, count` | `CraftingRecipe` (cooking: the farmhouse kitchen and its fridge) |
| `cast`, `hook`, `fish_hold`, `fish_ok`, `fish_stop` | `slot, dir, power` / - / `hold` / - / - | the use-tool button, held through one Harmony postfix on `Game1.isOneOfTheseKeysDown` |
| `answer`, `menu_click`, `menu_close`, `menu_ok`, `level_up`, `grab_all` | `key` / - / - / - / `profession` / - | the menus' own clicks (`menu_ok` on a naming menu types a random real first name: `src/Names.cs`, `names/*.txt`) |
| `buy` | `id` or `name`, `count` | `ShopMenu.tryToPurchaseItem` |
| `skip_event` | | `Event.skipEvent` (skippable cutscenes only), once: a cutscene already ending (state `event.ending`) is left to fade out, since skipping again starts the fade over |
| `unstick` | | a player frozen with no menu, cutscene, fade or fishing to explain it: `Farmer.completelyStopAnimatingOrDoingAction`, `forceCanMove` |
| `sleep` | | into bed (`FarmHouse.GetPlayerBedSpot`, as each morning), then the bed's "Sleep_Yes" answer: `Game1.NewDay` ends the day only for a player in bed; ignored once the night has begun |
| `elevator`, `leave_mine` | `level` / - | `Game1.enterMine` (floors the elevator has reached; floor 1 from the entrance is its ladder), "ExitMine_Leave" |
| `museum_donate`, `museum_rewards` | | the museum's donation spots, its reward chest |
| `crack_geode` | `slot` | Clint's geode screen: the geode onto the anvil, by the screen's own clicks |
| `bundle_deposit` | | an open bundle note: `Bundle.tryToDepositThisItem`, the Vault's purchase button |
| `load_save`, `new_game`, `configure` | `name` / `name, farm, favorite, farm_type, male` (male unless `male` is false) / `pause_when_unfocused, volume, speed, human` | `SaveGame.Load`, `TitleMenu.createdNewCharacter` |

Every action checks what a player could do at that moment (in reach, not busy, a shop open) and refuses otherwise.

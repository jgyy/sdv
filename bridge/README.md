# SdvBot Bridge

A SMAPI mod that lets the Rust bot (`../src`) see and play Stardew Valley. It makes no decisions: it reports what the
player can see and carries out one simple action at a time through the game's own code paths. Stardew Valley only
loads .NET mods, so this part is C#; everything that decides what to do is in Rust.

Built and installed by `scripts/install_mod.sh` (into `Mods/SdvBotBridge`). It listens on `127.0.0.1:15540`
(`config.json`: `Host`, `Port`, `KeepRunningUnfocused`).

## Timing

Requests wait in a queue for the next frame. Actions are applied at the start of the frame (`UpdateTicking`), and
every answer is written after the frame has updated (`UpdateTicked`). So an action's answer already shows its effect,
and an answer the bot replies to at once reaches the very next frame, which the fishing minigame needs. Nothing is
answered off the game thread: a hung game answers nothing, and the bot's supervisor restarts it.

## Endpoints

| Request | Answer |
|---|---|
| `GET /` | `{ok, bridge, version, game, tick, ready}` |
| `GET /state` | `tick`, `ready`, `title`, `saves`, `time`, `player`, `inventory`, `menu`, `event`, `fishing`, `here` |
| `GET /map?location=Name` | `tiles` (one character a tile, see `src/world/map.rs`), `dig`, `warps`, `doors`, `actions`, `spots` |
| `GET /graph` | every location's exits (warps and doors), for routing |
| `GET /npcs` | every villager: location, tile, talked/gifted today, gifts this week, points, birthday |
| `GET /progress` | Perfection's inputs counted the game's way: shipped, fish, cooking, crafting, friends, stardrops, walnuts, obelisks, clock, monster goals, bundles, museum |
| `GET /data?name=` | `objects`, `crops`, `fish`, `cooking`, `crafting`, `bundles`, `villagers`, `tastes`, `monsters`, `museum` |
| `POST /act {"action": ...}` | `{"status": "ok", ...}` or `{"status": "error", "error": ...}` (HTTP 409) |

## Actions

| Action | Parameters | Done through |
|---|---|---|
| `walk` | `path: [[x, y], ...]` | the game's `PathFindController` with the bot's path |
| `walk_to` | `x, y` | the game's own pathfinding (the bot's fallback) |
| `step`, `warp`, `face` | `dir` / - / `dir` or `x, y` | |
| `use_tool` | `slot, x, y` | facing the tile, `Farmer.BeginUsingTool` |
| `interact` | `x, y, slot?` | `Game1.tryToCheckAt` (holding the slot's item: gifts, machine inputs) |
| `place` | `slot, x, y` | `Utility.tryToPlaceItem` |
| `ship` | `items: [[slot, count]]` | the shipping bin's own click (`ShippingBin.leftClicked`) |
| `store` | `x, y, slots` | the chest's `addItem` |
| `eat` | `slot` | `Farmer.eatHeldObject` |
| `craft` | `name, cooking, count` | `CraftingRecipe` (cooking: the farmhouse kitchen and its fridge) |
| `cast`, `hook`, `fish_hold`, `fish_ok`, `fish_stop` | `slot, dir, power` / - / `hold` / - / - | the use-tool button, held through one Harmony postfix on `Game1.isOneOfTheseKeysDown` |
| `answer`, `menu_click`, `menu_close`, `menu_ok`, `level_up`, `grab_all` | `key` / - / - / - / `profession` / - | the menus' own clicks |
| `buy` | `id` or `name`, `count` | `ShopMenu.tryToPurchaseItem` |
| `skip_event` | | `Event.skipEvent` (skippable cutscenes only) |
| `sleep` | | the bed's "Sleep_Yes" answer |
| `elevator`, `leave_mine` | `level` / - | `Game1.enterMine` (floors the elevator has reached; floor 1 from the entrance is its ladder), "ExitMine_Leave" |
| `museum_donate`, `museum_rewards` | | the museum's donation spots, its reward chest |
| `bundle_deposit` | | an open bundle note: `Bundle.tryToDepositThisItem`, the Vault's purchase button |
| `load_save`, `new_game`, `configure` | `name` / `name, farm, favorite, farm_type` / `pause_when_unfocused, mute` | `SaveGame.Load`, `TitleMenu.createdNewCharacter` |

Every action checks what a player could do at that moment (in reach, not busy, a shop open) and refuses otherwise.

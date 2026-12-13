# sdvbot

A bot that plays **Stardew Valley** around the clock and works towards **100% Perfection**: it loads the farm (or
starts one), plans every in-game day from what Perfection still needs, plays it, goes to bed, and starts the next one.
It restarts the game when it crashes or freezes, and rebuilds its mod after a game update.

It is written in Rust and heuristic, not an LLM, so it costs nothing to run nonstop. The game runs a small SMAPI mod
(`bridge/`) that only reports what the player can see and carries out simple actions; every decision is made in Rust.

**Status (2026-11-30): playing, with much still to do.** It plays the real game (Stardew Valley 1.6.15, SMAPI 4):
it farms, fishes, mines and fights, forages, shops, ships, cooks, crafts, keeps chickens and cows, runs processing
machines, donates, gives gifts and goes to bed. By its fifth in-game year it had passed 30% Perfection. Most faults
found in live play were silent (a full chest, grass on the plot, an upgraded watering can that never let go), so check
the game's own state, not only the log. **It cannot yet reach 100% Perfection:** several parts are not automated at
all. See [what it does today](#the-road-to-perfection).

## Quick start

Run everything from this folder.

| I want to... | Type this |
|---|---|
| **build the bot** (once, and after any code change) | `cargo build --release` |
| **install the bridge mod** into the game (once, and after game updates; the bot also does it by itself) | `scripts/install_mod.sh` |
| **play** (launches the game through SMAPI) | `target/release/sdvbot -v` |
| play a few in-game days, then stop | `target/release/sdvbot --days 3 -v` |
| stop the bot | `Ctrl+C` in its terminal |
| see Perfection, part by part, from the running game | `target/release/sdvbot status` |
| run it in the background, 24/7 | `target/release/sdvbot service install` then `target/release/sdvbot service enable` |
| stop the background bot | `target/release/sdvbot service stop` (until next login) or `... service disable` |
| watch the background bot | `journalctl --user -u sdvbot -f` (Linux), `tail -f ~/.local/state/sdvbot/bot.log` (macOS) |
| run the tests | `cargo test --release` |

Things that trip people up:

- **Another auto-play mod fights the bot** (an older `Mods/StardewBot` is one): both move the player, and the farmer
  ends up frozen mid-swing. The bot and the installer disable such mods, and old copies of the bridge in other
  folders, before every launch by renaming the folder to `.NAME.disabled` (SMAPI skips folders starting with a dot;
  rename it back to undo). A game found running with one is restarted without it. A player that still ends up frozen
  is freed after 10 seconds (the bridge's `unstick`).
- **The bot plays to be watched** unless told otherwise: the game runs at its own speed, a mouse pointer glides,
  clicks and drags to what the farmer is doing, and the game's menus open for it (the backpack, a chest, the shipping
  bin, the crafting page, the elevator ...). `--no-human` shows none of that and runs as fast as the machine can (60
  times); `--speed N` sets the speed either way. See [being watched](bridge/README.md#being-watched).
- **The machine stays awake** while the bot runs, however it was started (Linux: `systemd-inhibit`, and on KDE also
  `kde-inhibit` so the screen stays on: on Wayland, a game on a dark screen stops drawing and freezes; macOS:
  `caffeinate`, the screen stays on too). Closing a laptop's lid still suspends it.
- **No save yet?** The bot starts a new farm (a male farmer with a random man's name, farm "Ferris"; `--farmer`, `--farm`, `--female` to change; a woman gets a random woman's name). With
  saves, it loads the most recently played one (`--save FOLDER` for another).
- **Do not start it twice.** If the service is running, do not also start it in a terminal.
- **`-v`** logs every action to `bot.log`; leave it on while the bot is new.
- Logs: `~/.local/state/sdvbot/bot.log`; the game's output: `game.log` beside it; SMAPI's own log:
  `~/.config/StardewValley/ErrorLogs/SMAPI-latest.txt` (the same places on Linux and macOS).

## How it works

```
Stardew Valley + SMAPI
  └─ bridge/ (SdvBotBridge mod)   <-- HTTP, 127.0.0.1:15540 -->   sdvbot (Rust)
       reports state, does actions                                 plans, decides, learns
```

| Part | What it does |
|---|---|
| `bridge/` (C#, SMAPI) | `/state`, `/map`, `/graph`, `/npcs`, `/progress`, `/data` and `/act`. Actions go through the game's own code: the tool button, the action button, the shop's purchase, the bundle note's deposit, the bed's "sleep" answer. Requests are applied at the start of a frame and answered after it, so the fishing minigame gets an answer every frame. See [bridge/README.md](bridge/README.md). |
| `src/world/` | `/state` and `/map` read into types: clock, player, inventory, the location's crops, objects, monsters, and the tile grid. |
| `src/data/` | the game's own data (crops, fish, recipes, bundles, gift tastes, villagers, monster goals) exported by the bridge, plus what is not in data files (festivals, shop hours), and the Perfection tracker with the game's own weights. |
| `src/plan/` | the day planner: a fixed morning (mail, the Queen of Sauce, farm chores, machines, seeds, errands), then one activity block at a time (fishing, mining, villagers, foraging, clearing the farm) valued in Perfection points per hour, then shipping and bed. `keep.rs` decides what to keep (bundles, museum, recipes, gifts) and what to sell. |
| `src/tasks/` | one task at a time: walking (routes across locations, doors, warps), farm chores, fishing (a model-predictive controller for the minigame), mining, gifts, shops, crafting and cooking, donations, sleeping, menus. |
| `src/nav/` | A* paths inside a location, routes between locations. |
| `src/learn.rs` | tunes the planner's judgement calls (how much gold is worth, how keen to fish, mine or socialise, how fast to grow the plot) by Thompson sampling, judged by the Perfection points and gold each season gained (`seasons.jsonl`; `--no-tuning` turns it off). |
| `src/host/` | `supervisor.rs` launches the game through SMAPI (or Steam), waits for the bridge, restarts the game when it crashes, freezes or the bot is stuck, rebuilds the bridge after a game update, a change to its code or a failed load. `mods.rs` keeps the Mods folder clean (no other auto-player, no old bridge copies). `steam.rs` starts Steam before a Steam copy of the game. `awake.rs` keeps the machine awake. `service.rs` is the background service (a systemd unit on Linux, a launchd agent on macOS). `os.rs` holds what differs between Linux and macOS: where Steam and the game are, how Steam is started, how running programs are listed. |

## The road to Perfection

Perfection (`Utility.percentGameComplete`) is eleven parts. What the bot does for each today:

| Part (weight) | Automated now | Not yet |
|---|---|---|
| Produce & forage shipped (15) | crops from Pierre's chosen by profit with a bonus for crops the collection or a bundle needs (a few of each unshipped crop are bought even when the plot is full, and the plot widened for them), forage rounds (berry bushes too), fish and mining finds; everything not needed elsewhere is shipped, and one of each kept material (wood, coal, ore ...) once; mayonnaise machine, preserves jars, kegs, bee house, cheese press and tappers (oak, maple, pine) as materials allow; a coop and a barn, enlarged as money allows, with chickens, ducks, rabbits, cows, goats, sheep and pigs; with money to spare, Pierre's six fruit trees | void and dinosaur eggs, desert and island items |
| Fish (10) | fishing blocks where today's missing fish bite; the minigame controller catches about 90% of legendary-difficulty fish in its tests; the pools on Mines floors 20, 60 and 100 (by elevator); rods bought and upgraded; bait on the rods that take it; crab pots made or bought, set, baited and emptied daily | legendary fish spots, the Night Market submarine, desert and island fish, tackle |
| Cooking (10) | Queen of Sauce on Sundays and Wednesdays, recipes bought at the Saloon, each known recipe cooked once when the ingredients are at hand (after the kitchen upgrade, which it buys), buying flour, sugar, oil, vinegar and rice at Pierre's for it | fetching other missing ingredients on purpose |
| Crafting (10) | each known recipe crafted once when the materials are at hand; chest, furnace (smelting twice a day, quartz too) and scarecrow placed; ore bought from Clint for a copper axe (whose stumps give hardwood) and, with money to spare, to keep a few bars in stock; with a steel axe the Secret Woods are opened and their stumps cut daily; weeds are cut for fiber when recipes wait on it; Robin's recipes bought once there is money | fetching materials on purpose, placing sprinklers and most machines |
| Great friends (11) | daily visits: a talk and the best loved or liked gift carried or stored, birthdays first, two gifts a week; a few cheap, widely liked things are kept by for this | dating and marriage, villagers that need a key or a quest first |
| Farmer level (5) | comes from all of the above | |
| Stardrops (10) | Mines floor 100 (mining), Krobus's (bought once the Rusty Key is found), the museum's (everything donatable is donated, geodes broken at Clint's) | the Fair's star tokens, the spouse's, the Old Master Cannoli's, Master Angler's |
| Monster Slayer Hero (10) | monsters fought while mining (long morning dives while the Mines are shallow) | Skull Cavern, the Volcano, hunting for one goal |
| Golden Walnuts (5) | | Ginger Island |
| Obelisks (4), Golden Clock (10) | gold is earned and kept | the Wizard's building menu (and the Magic Ink quest before it) |

A crowded chest is cleared of things the bot never uses, and its surplus is shipped.

The Community Center is filled from what is carried or stored (and the Vault's gold); its door and the Wizard's lesson
in Junimo are visited when their letters arrive. Day-to-day plumbing (tools upgraded at Clint's, backpacks, the house
upgrade, mail, level-up professions, end-of-day screens, cutscenes) is handled. A storage chest is built early: junk is
thrown away, spare materials go into the chest and come back out when a recipe, a bundle, a gift or the furnace needs
them. The farmer eats when exhausted or hurt, and clears a way through weeds, stones and twigs that block the only
path. A door that will not open (a shop's closing day, a locked house) is left alone until the next day, and a menu that
outlasts everything done about it is closed after 45 seconds.

## Setup

Needs Linux or macOS, Rust (cargo 1.80+), the .NET SDK (6+), Stardew Valley 1.6 and [SMAPI](https://smapi.io) 4.

```sh
cargo build --release          # target/release/sdvbot
scripts/install_mod.sh         # builds bridge/ and installs it as Mods/SdvBotBridge (SDV_GAME_DIR if the game is elsewhere)
target/release/sdvbot -v       # launches the game and plays
curl -s http://127.0.0.1:15540/   # while the game runs: the bridge answers
```

For a Steam copy of the game the bot first starts Steam (`steam -silent`; on macOS `open -a Steam`) if it is not running, and waits up to two
minutes for it to log in; let Steam remember your password. It starts SMAPI directly from the game folder when it finds it (`StardewModdingAPI`), else
`steam -applaunch 413150` (on macOS `open steam://rungameid/413150`; `--launch-cmd` for anything else). It sets the game to keep running in the background, with
every volume slider at full and no sound while another window has the focus (`MuteWhenUnfocused` in the mod's
`config.json`). The game only saves when the player sleeps, so a crash or a stop loses at most the current in-game day.

**macOS.** The game is an application bundle: its files (and SMAPI, and `Mods`) are in
`~/Library/Application Support/Steam/steamapps/common/Stardew Valley/Contents/MacOS`, which is where the bot looks;
`--game-dir` and `SDV_GAME_DIR` take that folder or the bundle itself. The game is an Intel program and runs under
Rosetta on Apple silicon. SMAPI's installer can be run without its questions:
`internal/macOS/SMAPI.Installer --install --game-path "<that folder>" --no-prompt` (from the unpacked installer). The
bot starts SMAPI's own program there, not the game's launcher (which opens a Terminal window for SMAPI's console).
On a MacBook with a camera notch the game's full screen ("windowed borderless") ends below the notch, and the game
drew for the whole screen all the same, so the top of its picture was cut off; the bridge keeps the picture at the
window's real size (`bridge/src/Screen.cs`).

**Game updates.** When the game's files change, the bridge is rebuilt before the next launch; when SMAPI reports it
failed to load, it is rebuilt and retried with growing pauses (5 minutes, up to hourly). The bridge is also rebuilt
when its own code (`bridge/`) changes, and a game still running an older build of it is restarted once with the new
one (the bridge's ping reports a hash of the DLL it was loaded from).

## Running 24/7

```sh
target/release/sdvbot service install    # Linux: ~/.config/systemd/user/sdvbot.service; macOS: ~/Library/LaunchAgents/jgyy.sdvbot.plist
target/release/sdvbot service enable     # now and at every login
target/release/sdvbot service status|start|stop|disable
```

The service holds this folder's path: run `service install` again after moving or renaming the folder (otherwise the
service fails; systemd says `status=200/CHDIR`). It restarts the bot if it exits. Killing the bot's process is not
enough to stop it: the service restarts it. Restarting the bot's service leaves the game running.

On Linux it is a systemd user unit: it keeps the machine from idling to sleep (`systemd-inhibit`; the bot also holds
its own locks, so a run from a terminal keeps it awake too), and the game is started in a scope of its own.

On macOS it is a launchd agent (`launchd/jgyy.sdvbot.plist`), loaded in the logged-in desktop session. `stop` unloads
it until the next login. It runs with the `PATH` `service install` was run with (plus Homebrew's and dotnet's usual
places), since launchd's own has neither and the bot builds the bridge by itself. What the bot would print goes to
`bot.log` only; `service.log` beside it holds what launchd itself captured (a crash's last words). A checkout under
`~/Documents`, `~/Desktop` or `~/Downloads` is guarded by macOS: the first run asks to allow `sdvbot` into that
folder (or grant it under System Settings > Privacy & Security > Files and Folders).

## Options

| Option | Default | Meaning |
|---|---|---|
| `--days N` | forever | stop after N more in-game days |
| `--save FOLDER` | the most recently played | which save to load |
| `--farmer NAME`, `--farm NAME` | a random name of the farmer's sex, `Ferris` | names for a new farm |
| `--no-launch` | off | never start or stop the game (start it yourself through SMAPI) |
| `--no-heal` | off | never rebuild the bridge by itself |
| `--launch-cmd CMD` | SMAPI, else Steam | how to start the game |
| `--game-dir DIR` | `$SDV_GAME_DIR`, else Steam's folder | where the game is (on macOS: the bundle, or `Contents/MacOS` inside it) |
| `--no-tuning` | off | always play the planner's default settings |
| `--stuck-timeout S` | `240` | seconds without any change before the bot counts as stuck (it drops the task, then goes to bed, then restarts the game) |
| `--no-human` | off | no mouse pointer and no menus opened for show: the old way, for speed |
| `--speed N` | `1`, or `60` with `--no-human` | how many times faster than normal the game runs (1 to 100); what is acted out on screen is always at 1 |
| `--host`, `--port` | `127.0.0.1`, `15540` | where the bridge listens (also set in the mod's `config.json`) |
| `--log-dir DIR` | `~/.local/state/sdvbot` | logs and what is learned |
| `-v` | off | log every action |

## Logs and learning

In the log directory: `bot.log` (rotated at 20 MB), `game.log` (the game's output), `days.jsonl` (one line per day:
date, money, Perfection, what was done, the settings), `seasons.jsonl` (each season's settings and what it gained),
`memory.json` (the farm plot and where the chest and machines are), `season.json` (the season under way and its
settings), `data/` (the game data last read from the bridge).

## Development

```sh
cargo test --release           # unit tests beside the code, and tests/all: the bot loop against a fake game, the
                               # supervisor against a fake machine, the size caps
DAYS=3 cargo test --release --test all debug_trace -- --ignored --nocapture   # a traced run against the fake game
(cd bridge && dotnet build -c Release "-p:GamePath=$HOME/.local/share/Steam/steamapps/common/Stardew Valley")
# on macOS: "-p:GamePath=$HOME/Library/Application Support/Steam/steamapps/common/Stardew Valley/Contents/MacOS"
```

`tests/all/test_size.rs` keeps source files at 1,000 lines or fewer and directories at 10 files or fewer.
Notes on the plan and its open questions: [docs/strategy.md](docs/strategy.md).

## Uninstall

```sh
target/release/sdvbot service disable    # if it was enabled
scripts/install_mod.sh --remove
```

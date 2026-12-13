#!/usr/bin/env bash
# Builds the SdvBot bridge (bridge/, a SMAPI mod) and installs it into the game's Mods folder.
# The Rust bot talks to the game through this mod.
#
#   scripts/install_mod.sh             # build + install, and disable mods that would fight it
#   scripts/install_mod.sh --remove    # uninstall
#
# Mods that would fight the bridge are always disabled (renamed to .NAME.disabled, which SMAPI skips; rename back to
# undo): other mods that play the game by themselves, and old copies of the bridge in other folders. The bot does
# the same before every launch (src/host/mods.rs keeps the same list).
#
# Needs: the .NET SDK (6 or newer), Stardew Valley 1.6 with SMAPI 4 installed. Linux or macOS (and the bash macOS
# ships, 3.2: no ${var,,} here).
# SDV_GAME_DIR overrides where the game is.
set -euo pipefail

REPO="$(cd "$(dirname "$0")/.." && pwd)"
# Where Steam installs the game (on macOS it is an application bundle, and its files are inside it).
case "$(uname -s)" in
    Darwin) STEAM_GAME="$HOME/Library/Application Support/Steam/steamapps/common/Stardew Valley/Contents/MacOS" ;;
    *) STEAM_GAME="$HOME/.local/share/Steam/steamapps/common/Stardew Valley" ;;
esac
GAME_DIR="${SDV_GAME_DIR:-$STEAM_GAME}"
# (the bundle named instead of the folder inside it)
if [[ ! -e "$GAME_DIR/Stardew Valley.dll" && -e "$GAME_DIR/Contents/MacOS/Stardew Valley.dll" ]]; then
    GAME_DIR="$GAME_DIR/Contents/MacOS"
fi
MODS_DIR="$GAME_DIR/Mods"
TARGET="$MODS_DIR/SdvBotBridge"
OUT="$REPO/.build/bridge"
BRIDGE_ID="jgyy.SdvBotBridge"
# Other mods that play the game by themselves, by SMAPI id: two players at once fight over every move.
CONFLICT_IDS=(jgyy.StardewBot)
# ... and by folder name, for a copy whose manifest has no readable id.
CONFLICT_DIRS=(StardewBot)

if [[ ! -e "$GAME_DIR/Stardew Valley.dll" ]]; then
    echo "Stardew Valley not found at: $GAME_DIR" >&2
    echo "Set SDV_GAME_DIR to the game's install folder and retry." >&2
    exit 1
fi
if [[ ! -e "$GAME_DIR/StardewModdingAPI.dll" ]]; then
    echo "SMAPI is not installed in $GAME_DIR (https://smapi.io)." >&2
    exit 1
fi

case "${1:-}" in
    "" | --disable-conflicts) ;; # (conflicts are always disabled now; the old flag is still accepted)
    --remove) ;;
    *)
        echo "usage: $0 [--remove]" >&2
        exit 2
        ;;
esac

if [[ "${1:-}" == "--remove" ]]; then
    rm -rf "$TARGET"
    echo "Removed the SdvBot bridge from $MODS_DIR"
    exit 0
fi

# dotnet, also where a service's short PATH does not reach (Homebrew, Microsoft's installer, dotnet-install.sh).
DOTNET="$(command -v dotnet || true)"
if [[ -z "$DOTNET" ]]; then
    for candidate in /opt/homebrew/bin/dotnet /usr/local/bin/dotnet /usr/local/share/dotnet/dotnet /usr/share/dotnet/dotnet "$HOME/.dotnet/dotnet"; do
        if [[ -x "$candidate" ]]; then
            DOTNET="$candidate"
            break
        fi
    done
fi
if [[ -z "$DOTNET" ]]; then
    echo "The .NET SDK (dotnet) was not found: install it (https://dotnet.microsoft.com/download) and retry." >&2
    exit 1
fi

"$DOTNET" build "$REPO/bridge/SdvBotBridge.csproj" -c Release -o "$OUT" "-p:GamePath=$GAME_DIR" --nologo -v quiet

mkdir -p "$TARGET"
cp "$OUT/SdvBotBridge.dll" "$TARGET/"
cp "$REPO/bridge/manifest.json" "$TARGET/"

# SMAPI listens for console commands on a thread of its own. Started by the bot there is no terminal (stdin is
# /dev/null), every read comes back empty at once, and that thread spins a whole core for as long as the game runs
# (seen: 96% of one, two fifths of it in the kernel). SMAPI's own switch for it, in its user settings, which outlive
# its updates. The bot uses none of the console's commands.
SMAPI_USER="$GAME_DIR/smapi-internal/config.user.json"
if command -v python3 >/dev/null 2>&1; then
    python3 - "$SMAPI_USER" <<'PY' || true
import json, os, sys
path = sys.argv[1]
try:
    settings = json.load(open(path)) if os.path.exists(path) else {}
except Exception:
    sys.exit(0)  # (hand-edited, with comments: left alone)
if settings.get("ListenForConsoleInput") is not False:
    settings["ListenForConsoleInput"] = False
    with open(path, "w") as out:
        json.dump(settings, out, indent=2)
        out.write("\n")
    print("SMAPI's console input is switched off (without a terminal it spins a core)")
PY
fi

# A text in lower case.
lower() {
    printf '%s' "$1" | tr '[:upper:]' '[:lower:]'
}

# A manifest's UniqueID (SMAPI allows comments in manifests, so no strict JSON parser).
unique_id() {
    grep -oiE '"UniqueID"[[:space:]]*:[[:space:]]*"[^"]*"' "$1" | head -n1 | sed -E 's/.*:[[:space:]]*"([^"]*)"/\1/'
}

# Rename a mod folder so SMAPI skips it: .NAME.disabled (.NAME.disabled.2, ... when taken).
disable() {
    local dir="$1" why="$2" parent name target n=2
    parent="$(dirname "$dir")"
    name="$(basename "$dir")"
    target="$parent/.$name.disabled"
    while [[ -e "$target" ]]; do
        target="$parent/.$name.disabled.$n"
        n=$((n + 1))
    done
    if mv "$dir" "$target"; then
        echo "Disabled ${dir#"$MODS_DIR"/} ($why): renamed to $target"
    else
        echo "WARNING: could not disable $dir ($why); remove it by hand" >&2
    fi
}

# Every enabled mod folder (SMAPI's way: a folder with a manifest is a mod; dot-folders are skipped).
while IFS= read -r -d '' manifest; do
    dir="$(dirname "$manifest")"
    [[ -d "$dir" ]] || continue # inside a folder disabled a moment ago
    [[ "$dir" == "$TARGET" ]] && continue
    case "${dir#"$MODS_DIR"/}" in .* | */.*) continue ;; esac
    # a folder inside another mod is not a mod of its own to SMAPI
    up="$(dirname "$dir")"
    nested=0
    while [[ "$up" == "$MODS_DIR"/* ]]; do
        if [[ -f "$up/manifest.json" ]]; then
            nested=1
            break
        fi
        up="$(dirname "$up")"
    done
    ((nested)) && continue
    id="$(unique_id "$manifest")"
    name="$(basename "$dir")"
    lower_id="$(lower "$id")"
    if [[ "$lower_id" == "$(lower "$BRIDGE_ID")" ]]; then
        disable "$dir" "an old copy of the bridge"
        continue
    fi
    for c in "${CONFLICT_IDS[@]}"; do
        if [[ "$lower_id" == "$(lower "$c")" ]]; then
            disable "$dir" "it plays the game by itself and fights the bot"
            continue 2
        fi
    done
    if [[ -z "$id" ]]; then
        for c in "${CONFLICT_DIRS[@]}"; do
            if [[ "$(lower "$name")" == "$(lower "$c")" ]]; then
                disable "$dir" "it plays the game by itself and fights the bot"
                continue 2
            fi
        done
    fi
done < <(find "$MODS_DIR" -mindepth 2 -maxdepth 5 -name manifest.json -print0)

cat <<EOF

Installed the SdvBot bridge into: $TARGET
Start the game through SMAPI, then check it answers:  curl -s http://127.0.0.1:15540/
EOF

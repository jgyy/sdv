#!/usr/bin/env bash
# Builds the SdvBot bridge (bridge/, a SMAPI mod) and installs it into the game's Mods folder.
# The Rust bot talks to the game through this mod.
#
#   scripts/install_mod.sh                       # build + install
#   scripts/install_mod.sh --disable-conflicts   # ... and disable other auto-play mods (renamed, not deleted)
#   scripts/install_mod.sh --remove              # uninstall
#
# Needs: the .NET SDK (6 or newer), Stardew Valley 1.6 with SMAPI 4 installed.
# SDV_GAME_DIR overrides where the game is.
set -euo pipefail

REPO="$(cd "$(dirname "$0")/.." && pwd)"
GAME_DIR="${SDV_GAME_DIR:-$HOME/.local/share/Steam/steamapps/common/Stardew Valley}"
MODS_DIR="$GAME_DIR/Mods"
TARGET="$MODS_DIR/SdvBotBridge"
OUT="$REPO/.build/bridge"
# Other mods that play the game by themselves: two players at once fight over every move.
CONFLICTS=(StardewBot)

if [[ ! -e "$GAME_DIR/Stardew Valley.dll" ]]; then
    echo "Stardew Valley not found at: $GAME_DIR" >&2
    echo "Set SDV_GAME_DIR to the game's install folder and retry." >&2
    exit 1
fi
if [[ ! -e "$GAME_DIR/StardewModdingAPI.dll" ]]; then
    echo "SMAPI is not installed in $GAME_DIR (https://smapi.io)." >&2
    exit 1
fi

if [[ "${1:-}" == "--remove" ]]; then
    rm -rf "$TARGET"
    echo "Removed the SdvBot bridge from $MODS_DIR"
    exit 0
fi

dotnet build "$REPO/bridge/SdvBotBridge.csproj" -c Release -o "$OUT" "-p:GamePath=$GAME_DIR" --nologo -v quiet

mkdir -p "$TARGET"
cp "$OUT/SdvBotBridge.dll" "$TARGET/"
cp "$REPO/bridge/manifest.json" "$TARGET/"

for name in "${CONFLICTS[@]}"; do
    dir="$MODS_DIR/$name"
    [[ -d "$dir" ]] || continue
    if [[ "${1:-}" == "--disable-conflicts" ]]; then
        # SMAPI skips folders whose name starts with a dot; renaming it back turns it on again
        mv "$dir" "$MODS_DIR/.$name.disabled"
        echo "Disabled $name (renamed to $MODS_DIR/.$name.disabled)"
    else
        echo "WARNING: $dir is another mod that plays the game by itself; it will fight the bot." >&2
        echo "         Disable it with: scripts/install_mod.sh --disable-conflicts" >&2
    fi
done

cat <<EOF

Installed the SdvBot bridge into: $TARGET
Start the game through SMAPI, then check it answers:  curl -s http://127.0.0.1:15540/
EOF

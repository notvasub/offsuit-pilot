#!/bin/sh
# Installs Offsuit Pilot on a Mac, then starts its setup.
#   curl -fsSL https://raw.githubusercontent.com/notvasub/offsuit-pilot/main/install.sh | sh
# It puts one program in ~/.local/bin. Everything else goes into ~/.offsuit-pilot.
set -eu

say() { printf '\033[1m%s\033[0m\n' "$1"; }
stop() { printf '\033[31m%s\033[0m\n' "$1" >&2; exit 1; }

[ "$(uname -s)" = "Darwin" ] || stop "Offsuit Pilot has only been tested on a Mac. See CONTRIBUTING.md to build it elsewhere."

RELEASE="${OFFSUIT_PILOT_RELEASE:-https://github.com/notvasub/offsuit-pilot/releases/latest/download}"
BIN="$HOME/.local/bin"
case "$(uname -m)" in
  arm64) FILE=offsuit-pilot-macos-arm64.tar.gz ;;
  *) FILE=offsuit-pilot-macos-x64.tar.gz ;;
esac

NEW="$(mktemp -d)"
trap 'rm -rf "$NEW"' EXIT
say "Downloading Offsuit Pilot"
curl -fL --progress-bar --retry 3 -o "$NEW/$FILE" "$RELEASE/$FILE"
curl -fsSL --retry 3 -o "$NEW/$FILE.sha256" "$RELEASE/$FILE.sha256"
(cd "$NEW" && shasum -a 256 -c "$FILE.sha256" >/dev/null) || stop "The download is damaged. Run this again."
tar -xzf "$NEW/$FILE" -C "$NEW"

mkdir -p "$BIN"
cp "$NEW/offsuit-pilot/offsuit-pilot" "$BIN/offsuit-pilot.new"
"$BIN/offsuit-pilot.new" --version >/dev/null || {
  rm -f "$BIN/offsuit-pilot.new"
  stop "The program does not start on this Mac. Please open an issue."
}
# Version 0.1 was a Python program, which uv kept a link to in the same place.
if [ -L "$BIN/offsuit-pilot" ] && command -v uv >/dev/null 2>&1; then uv tool uninstall offsuit-pilot >/dev/null 2>&1 || true; fi
mv -f "$BIN/offsuit-pilot.new" "$BIN/offsuit-pilot" # in one step, so there is always a program that works
PROGRAM="$BIN/offsuit-pilot"

case ":$PATH:" in
  *":$BIN:"*) say "Installed. Start it with: offsuit-pilot" ;;
  *) say "Installed. Start it with: $PROGRAM"
     echo "To use the short name, add this line to ~/.zshrc and open a new window:"
     echo '  export PATH="$HOME/.local/bin:$PATH"' ;;
esac
[ "${OFFSUIT_PILOT_NO_SETUP:-}" ] && exit 0
# When this script comes through a pipe, the questions have to be asked on the terminal itself.
if (: </dev/tty) 2>/dev/null; then "$PROGRAM" setup </dev/tty; else say "Now run: $PROGRAM setup"; fi

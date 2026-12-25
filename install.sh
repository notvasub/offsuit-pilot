#!/bin/sh
# Installs Offsuit Pilot on a Mac, then starts its setup.
#   curl -fsSL https://raw.githubusercontent.com/notvasub/offsuit-pilot/main/install.sh | sh
# It installs uv (a Python package manager) if you do not have it, and nothing else outside ~/.offsuit-pilot.
set -eu

say() { printf '\033[1m%s\033[0m\n' "$1"; }
stop() { printf '\033[31m%s\033[0m\n' "$1" >&2; exit 1; }

[ "$(uname -s)" = "Darwin" ] || stop "Offsuit Pilot has only been tested on a Mac. See the README for other systems."
xcode-select -p >/dev/null 2>&1 || {
  xcode-select --install >/dev/null 2>&1 || true
  stop "Apple's command line tools are needed. Install them in the window that opened, then run this again."
}

PATH="$HOME/.local/bin:$PATH"
if ! command -v uv >/dev/null 2>&1; then
  say "Installing uv"
  curl -LsSf https://astral.sh/uv/install.sh | sh
fi

say "Installing Offsuit Pilot"
uv tool install --force --python 3.13 "${OFFSUIT_PILOT_SOURCE:-git+https://github.com/notvasub/offsuit-pilot}"
PROGRAM="$(uv tool dir --bin)/offsuit-pilot"

say "Installed. If your Terminal does not know offsuit-pilot, open a new window, or use: $PROGRAM"
[ "${OFFSUIT_PILOT_NO_SETUP:-}" ] && exit 0
# When this script comes through a pipe, the questions have to be asked on the terminal itself.
if [ -r /dev/tty ] && [ -w /dev/tty ]; then "$PROGRAM" setup </dev/tty; else say "Now run: $PROGRAM setup"; fi

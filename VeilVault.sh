#!/bin/sh
# VeilVault launcher for Linux and macOS.
#
#   ./VeilVault.sh              start VeilVault
#   ./VeilVault.sh --rebuild    force a fresh build from code/, then start
#   ./VeilVault.sh --selftest report.txt    run the built-in self-test (no window)
#
# The program is compiled from the source in code/ the first time (and again
# whenever the source changes); the result is kept in bin/<system>-<cpu>/.
# Building needs the Rust toolchain: https://rustup.rs

set -u

# --- where am I (follow symlinks to this script) -----------------------------
SELF=$0
while [ -h "$SELF" ]; do
    DIR=$(cd "$(dirname "$SELF")" && pwd -P)
    SELF=$(readlink "$SELF")
    case $SELF in /*) ;; *) SELF=$DIR/$SELF ;; esac
done
ROOT=$(cd "$(dirname "$SELF")" && pwd -P)
CODE=$ROOT/code

# --- which system ------------------------------------------------------------
case $(uname -s) in
    Linux)  OS=linux ;;
    Darwin) OS=macos ;;
    *) echo "VeilVault.sh supports Linux and macOS. On Windows run VeilVault.exe." >&2; exit 1 ;;
esac
case $(uname -m) in
    x86_64|amd64)  ARCH=x86_64 ;;
    arm64|aarch64) ARCH=aarch64 ;;
    *) ARCH=$(uname -m) ;;
esac
BIN=$ROOT/bin/$OS-$ARCH/veilvault

# --- show an error where the user can see it (terminal or, failing that, a dialog)
fail() {
    printf 'VeilVault: %s\n' "$1" >&2
    if [ ! -t 2 ]; then
        if [ "$OS" = macos ]; then
            osascript -e "display alert \"VeilVault\" message \"$(printf '%s' "$1" | tr '"\n' "' ")\" as critical" >/dev/null 2>&1
        elif command -v zenity >/dev/null 2>&1; then
            zenity --error --title=VeilVault --no-markup --text="$1" >/dev/null 2>&1
        elif command -v kdialog >/dev/null 2>&1; then
            kdialog --error "$1" --title VeilVault >/dev/null 2>&1
        fi
    fi
    exit 1
}

# --- options of the launcher itself ------------------------------------------
REBUILD=0
if [ "${1:-}" = "--rebuild" ]; then
    REBUILD=1
    shift
fi

# rustup installs cargo here; a launcher started from a file manager may not have it on PATH
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"

# --- build when needed ---------------------------------------------------------
need_build=0
if [ ! -x "$BIN" ] || [ "$REBUILD" = 1 ]; then
    need_build=1
elif command -v cargo >/dev/null 2>&1 && \
     [ -n "$(find "$CODE" -path "$CODE/target" -prune -o -type f -newer "$BIN" -print 2>/dev/null | head -n 1)" ]; then
    need_build=1   # the source is newer than the program
fi

if [ "$need_build" = 1 ]; then
    if ! command -v cargo >/dev/null 2>&1; then
        if [ "$OS" = macos ]; then
            HELP="Install Rust from https://rustup.rs (and the Xcode command line tools: xcode-select --install), then start VeilVault again."
        else
            HELP="Install Rust from https://rustup.rs (and a C compiler, e.g. the build-essential package), then start VeilVault again."
        fi
        fail "The program has not been built on this computer yet, and the Rust toolchain was not found. $HELP"
    fi
    echo "VeilVault: building from source (this can take a few minutes)..." >&2
    # cd first: cargo reads code/.cargo/config.toml from the current directory
    ( cd "$CODE" && CARGO_TARGET_DIR="$CODE/target/$OS-$ARCH" cargo build --release ) \
        || fail "The build failed. See the messages above (run ./VeilVault.sh from a terminal)."
    mkdir -p "$ROOT/bin/$OS-$ARCH" || fail "Cannot create $ROOT/bin/$OS-$ARCH"
    cp "$CODE/target/$OS-$ARCH/release/veilvault" "$BIN.new" && mv -f "$BIN.new" "$BIN" \
        || fail "Cannot write $BIN"
fi

exec "$BIN" "$@"

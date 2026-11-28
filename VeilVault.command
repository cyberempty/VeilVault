#!/bin/sh
# macOS launcher: double-click this file in Finder.
# (First time: right-click > Open, because the file comes from the internet.)
cd "$(dirname "$0")" || exit 1
exec sh ./VeilVault.sh "$@"

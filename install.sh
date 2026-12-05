#!/bin/sh
# Builds the native host, puts it in ~/.local/share/opendeck-link and registers it with Firefox.
set -e
cd "$(dirname "$0")"
cargo build --release --manifest-path host/Cargo.toml
DEST="${XDG_DATA_HOME:-$HOME/.local/share}/opendeck-link"
mkdir -p "$DEST"
# Replace by rename so a running copy is not overwritten in place.
cp host/target/release/opendeck-link-host "$DEST/.host.new"
mv "$DEST/.host.new" "$DEST/opendeck-link-host"
"$DEST/opendeck-link-host" install
echo "Now load the extension in Firefox (see README.md)."

#!/usr/bin/env bash
set -euo pipefail

# Build ONLY standalone Rust metadata scraper plugins (does NOT rebuild shelfrs).
# Installs atomically so the running server picks up updates on the very next search.

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MANIFEST="$ROOT/Cargo.toml"
OUT_DIR="$ROOT/target/release"

cargo build --offline --release --manifest-path "$MANIFEST" -p shelf-meta-plugins

install_bin() {
  local bin_name="$1"
  local plugin_id="$2"
  local src="$OUT_DIR/$bin_name"
  local dst="$ROOT/metadata_plugins/$plugin_id/plugin"
  cp "$src" "$dst.tmp"
  chmod +x "$dst.tmp"
  mv -f "$dst.tmp" "$dst"
  echo "Installed $dst"
}

install_bin shelf-plugin-amazon amazon
install_bin shelf-plugin-scholar scholar

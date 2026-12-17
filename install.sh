#!/usr/bin/env bash
# Build DocsStringsWrite and install the binary plus the OpenCode MCP
# registration. No Node.js required.
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
OPENCODE_CONFIG="${OPENCODE_CONFIG_DIR:-$HOME/.config/opencode}"
STATE_HOME="${DOCSSTRINGSWRITE_HOME:-$HOME/.docsstringswrite}"
CARGO_FLAGS=(--release --manifest-path "$REPO/Cargo.toml")
if [ "${DOCSSTRINGSWRITE_ONLINE:-0}" != "1" ]; then
  CARGO_FLAGS+=(--offline)
fi

export PATH="$HOME/.cargo/bin:$PATH"

echo "[1/4] Building docsstringswrite (release)..."
cargo build "${CARGO_FLAGS[@]}"

echo "[2/4] Installing binary atomically to $OPENCODE_CONFIG/bin"
mkdir -p "$OPENCODE_CONFIG/bin"
install -m 755 "$REPO/target/release/docsstringswrite" "$OPENCODE_CONFIG/bin/docsstringswrite.new"
mv -f "$OPENCODE_CONFIG/bin/docsstringswrite.new" "$OPENCODE_CONFIG/bin/docsstringswrite"

echo "[3/4] Installing command symlink on PATH (if writable)"
if [ -d /usr/local/bin ] && [ -w /usr/local/bin ]; then
  ln -sf "$OPENCODE_CONFIG/bin/docsstringswrite" /usr/local/bin/docsstringswrite
else
  echo "note: /usr/local/bin not writable; binary is at $OPENCODE_CONFIG/bin/docsstringswrite"
fi

echo "[4/4] Registering DocsStringsWrite MCP server in $OPENCODE_CONFIG/opencode.json (Rust, keeps a .bak backup)"
"$OPENCODE_CONFIG/bin/docsstringswrite" register-mcp --config-dir "$OPENCODE_CONFIG"

echo "Done. Try: docsstringswrite check src/  or  docsstringswrite write src/lib.rs"

#!/usr/bin/env bash
# Smoke tests for DocsStringsWrite using a temporary Rust file.
set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${DOCSSTRINGSWRITE_BIN:-$REPO/target/release/docsstringswrite}"
[ -x "$BIN" ] || { echo "binary not built: $BIN" >&2; exit 1; }
command -v rustc >/dev/null || { echo "rustc is required for smoke tests" >&2; exit 1; }
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
export DOCSSTRINGSWRITE_HOME="$TMP/home"

fail() { echo "FAIL: $*" >&2; exit 1; }

cat > "$TMP/lib.rs" <<'RS'
use std::collections::HashMap;

#[derive(Debug)]
pub struct Config {
    pub name: String,
    pub retries: u32,
}

pub enum Level {
    Info,
    Error(String),
    Detail { code: i32, message: String },
}

/// Already documented.
pub fn documented(a: u32) -> u32 { a }

fn helper(map: HashMap<String, u32>, limit: usize) -> Result<u32, String> {
    let _ = (map, limit);
    Ok(1)
}

pub unsafe extern "C" fn raw_write(ptr: *const u8, len: usize) {
    let _ = (ptr, len);
}

pub trait Cache {
    fn get(&self, key: &str) -> Option<String>;
    fn put(&mut self, key: &str, value: String);
}

pub union Packet {
    raw: u32,
    bytes: [u8; 4],
}
RS

# 1. Check lists undocumented items, skips documented ones.
"$BIN" check "$TMP/lib.rs" --json > "$TMP/check.json"
grep -q '"missing": 6' "$TMP/check.json" || fail "check count wrong: $(head -3 "$TMP/check.json")"
grep -q '"name": "helper"' "$TMP/check.json" || fail "helper missing from check"
grep -q '"name": "documented"' "$TMP/check.json" && fail "documented item listed" || true

# 2. Show previews the right sections per kind.
"$BIN" show "$TMP/lib.rs" --item helper > "$TMP/show-fn.txt"
grep -q "# Arguments" "$TMP/show-fn.txt" || fail "fn Arguments missing"
grep -q "# Returns" "$TMP/show-fn.txt" || fail "fn Returns missing"
grep -q "# Errors" "$TMP/show-fn.txt" || fail "fn Errors missing (Result return)"
grep -q "\`map\` (\`HashMap<String, u32>\`)" "$TMP/show-fn.txt" || fail "param rendering wrong"
"$BIN" show "$TMP/lib.rs" --item Config > "$TMP/show-struct.txt"
grep -q "# Fields" "$TMP/show-struct.txt" || fail "struct Fields missing"
grep -q "\`retries\` (\`u32\`)" "$TMP/show-struct.txt" || fail "field rendering wrong"
"$BIN" show "$TMP/lib.rs" --item Level > "$TMP/show-enum.txt"
grep -q "# Variants" "$TMP/show-enum.txt" || fail "enum Variants missing"
grep -q "\`Detail\` - TODO: describe this variant." "$TMP/show-enum.txt" || fail "struct variant missing"
grep -q "\`code\` (\`i32\`)" "$TMP/show-enum.txt" || fail "variant field missing"

# 3. Safety section for unsafe/extern.
"$BIN" show "$TMP/lib.rs" --item raw_write > "$TMP/show-unsafe.txt"
grep -q "# Safety" "$TMP/show-unsafe.txt" || fail "unsafe Safety section missing"
grep -q '```no_run' "$TMP/show-unsafe.txt" || fail "unsafe example tag missing"
"$BIN" show "$TMP/lib.rs" --item helper > "$TMP/show-no-safety.txt"
grep -q "# Safety" "$TMP/show-no-safety.txt" && fail "safety on safe fn" || true

# 3b. Trait and union generation.
"$BIN" show "$TMP/lib.rs" --item Cache > "$TMP/show-trait.txt"
grep -q "TODO: Describe this trait." "$TMP/show-trait.txt" || fail "trait description missing"
grep -q "# Required methods" "$TMP/show-trait.txt" || fail "trait methods missing"
grep -q 'fn get(&self, key: &str) -> Option<String>;' "$TMP/show-trait.txt" || fail "trait method signature missing"
grep -q "impl Cache for ImplType" "$TMP/show-trait.txt" || fail "trait impl example missing"
"$BIN" show "$TMP/lib.rs" --item Packet > "$TMP/show-union.txt"
grep -q "TODO: Describe this union." "$TMP/show-union.txt" || fail "union description missing"
grep -q "# Fields" "$TMP/show-union.txt" || fail "union Fields missing"
grep -q "# Safety" "$TMP/show-union.txt" || fail "union mandatory Safety missing"
grep -q "Reading any field of a union" "$TMP/show-union.txt" || fail "union UB warning missing"
grep -q '```no_run' "$TMP/show-union.txt" || fail "union example tag missing"

# 4. Config: include_examples=false removes Examples.
"$BIN" config set include_examples false >/dev/null
"$BIN" show "$TMP/lib.rs" --item helper > "$TMP/show-noex.txt"
grep -q "# Examples" "$TMP/show-noex.txt" && fail "Examples still present after config" || true
"$BIN" config set include_examples true >/dev/null

# 5. Write inserts valid Rust (rustc compiles) and check drops to 0.
"$BIN" write "$TMP/lib.rs"
rustc --edition 2021 --crate-type lib --emit=metadata -o /dev/null "$TMP/lib.rs" >/dev/null 2>&1 \
  || fail "written file does not compile"
"$BIN" check "$TMP/lib.rs" --json | grep -q '"missing": 0' || fail "check not zero after write"
# Idempotent: a second write is a no-op with a clear message, not an error.
"$BIN" write "$TMP/lib.rs" 2>&1 | grep -q "nothing to document" || fail "second write should report nothing to document"

# 6. Single-item write via --item.
cat > "$TMP/single.rs" <<'RS'
pub fn solo(x: i32) -> i32 { x }
RS
"$BIN" write "$TMP/single.rs" --item solo
"$BIN" check "$TMP/single.rs" --json | grep -q '"missing": 0' || fail "single write failed"
grep -q "# Arguments" "$TMP/single.rs" || fail "single write content missing"

# 7. MCP protocol: initialize, tools/list, check, preview generate, apply.
python3 - "$BIN" "$TMP" <<'PY'
import json, os, subprocess, sys
binary, work = sys.argv[1], sys.argv[2]
msgs = [
    {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}},
    {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
    {"jsonrpc": "2.0", "id": 3, "method": "tools/call",
     "params": {"name": "docsstringswrite_check", "arguments": {"path": "lib.rs"}}},
    {"jsonrpc": "2.0", "id": 4, "method": "tools/call",
     "params": {"name": "docsstringswrite_generate",
                "arguments": {"file": "lib.rs", "item": "h"}}},
    {"jsonrpc": "2.0", "id": 5, "method": "tools/call",
     "params": {"name": "docsstringswrite_generate",
                "arguments": {"file": "lib.rs", "apply": True}}},
]
env = dict(os.environ, DOCSSTRINGSWRITE_HOME=work + "/home2")
open(work + "/lib.rs", "w").write(
    "use std::collections::HashMap;\n\npub struct S { pub a: u8 }\n\n"
    "fn h(m: HashMap<String, u8>) -> Result<(), String> { Ok(()) }\n"
)
proc = subprocess.run([binary, "mcp"], input="\n".join(json.dumps(m) for m in msgs),
                      capture_output=True, text=True, cwd=work, env=env)
assert proc.returncode == 0, proc.stderr
by_id = {}
for line in proc.stdout.splitlines():
    if not line.strip():
        continue
    msg = json.loads(line)
    if msg.get("id") is not None:
        by_id[msg["id"]] = msg
assert by_id[1]["result"]["serverInfo"]["name"] == "docsstringswrite", by_id[1]
tools = [t["name"] for t in by_id[2]["result"]["tools"]]
assert "docsstringswrite_generate" in tools and "docsstringswrite_check" in tools, tools
check = json.loads(by_id[3]["result"]["content"][0]["text"])
assert check["missing"] == 2, check
preview = by_id[4]["result"]["content"][0]["text"]
assert "# Arguments" in preview, preview[:200]
assert "# Errors" in preview, preview
apply_res = json.loads(by_id[5]["result"]["content"][0]["text"])
assert apply_res["applied"] == 2, apply_res
assert apply_res["file"].endswith("lib.rs"), apply_res
content = open(work + "/lib.rs").read()
assert "# Fields" in content and "# Errors" in content, content
print("mcp protocol ok")
PY

# 8. Fail-open: malformed MCP input.
printf '%s\n' 'not json' | "$BIN" mcp | grep -q '"code":-32700' || fail "parse error handling missing"

# 9. Doctor and ASCII output sanity.
"$BIN" doctor --json > "$TMP/doctor.json"
grep -q '"state_writable": true' "$TMP/doctor.json" || fail "doctor failed"
if LC_ALL=C grep -nP '[^\x00-\x7F]' "$TMP/check.json" "$TMP/doctor.json"; then
  fail "non-ASCII CLI output"
fi

# 10. AST-accuracy fixture: where clauses, nested generics, restricted
#     visibility, tuple structs, type aliases, impl blocks, hidden/test items.
cat > "$TMP/complex.rs" <<'RS'
use std::error::Error;

#[doc(hidden)]
pub fn hidden_fn() {}

#[cfg(test)]
mod tests {
    fn test_only_helper() {}
}

pub struct Wrapper(String);

pub type CacheMap = std::collections::HashMap<String, u32>;

impl Wrapper {
    fn private_helper(&self) -> usize { self.0.len() }
    pub fn public_get(&self) -> &str { &self.0 }
}

impl Clone for Wrapper {
    fn clone(&self) -> Self { Wrapper(self.0.clone()) }
}

pub fn combine<'a, T>(
    left: &'a [T],
    fallback: &dyn Fn() -> T,
) -> Result<Vec<(String, Option<u64>)>, Box<dyn Error + Send + Sync + 'a>>
where
    T: Clone + Send,
{
    let _ = (left, fallback);
    Ok(Vec::new())
}
RS
"$BIN" check "$TMP/complex.rs" --json > "$TMP/complex-check.json"
python3 - "$TMP/complex-check.json" <<'PYCHECK'
import json, sys
data = json.load(open(sys.argv[1]))
names = sorted(item["name"] for item in data["items"])
assert "hidden_fn" not in names, names
assert "test_only_helper" not in names, names
assert "private_helper" in names, names
assert "public_get" in names and "clone" in names, names
assert "combine" in names and "Wrapper" in names and "CacheMap" in names, names
PYCHECK
# --strict exits 1 while items are undocumented; 0 after write.
"$BIN" check "$TMP/complex.rs" --strict >/dev/null 2>&1 && fail "strict should exit 1" || true
cp "$TMP/complex.rs" "$TMP/pristine.rs"
"$BIN" write "$TMP/complex.rs" >/dev/null
# Generated docs contain TODO: placeholders, so strict keeps failing until
# they are filled in by hand.
"$BIN" check "$TMP/complex.rs" --strict >/dev/null 2>&1 && fail "strict should flag TODO placeholders after write" || true
rustc --edition 2021 --crate-type lib --emit=metadata -o /dev/null "$TMP/complex.rs" >/dev/null 2>&1 \
  || fail "complex written file does not compile"

# 11. write --dry-run and --diff leave the file untouched.
cp "$TMP/pristine.rs" "$TMP/dry.rs"
"$BIN" write "$TMP/dry.rs" --dry-run > "$TMP/dry.txt"
grep -q "dry run" "$TMP/dry.txt" || fail "dry-run marker missing"
grep -q "# Arguments" "$TMP/dry.txt" || fail "dry-run preview missing blocks"
if grep -q "TODO: Describe" "$TMP/dry.rs"; then fail "dry-run wrote to the file"; fi
"$BIN" write "$TMP/dry.rs" --diff > "$TMP/diff.txt"
grep -q '^+ ///' "$TMP/diff.txt" || fail "diff missing + doc lines"
if grep -q "TODO: Describe" "$TMP/dry.rs"; then fail "diff wrote to the file"; fi
"$BIN" write "$TMP/dry.rs" >/dev/null
grep -q "TODO: Describe" "$TMP/dry.rs" || fail "plain write did not apply"

# 12. Placeholder-aware strict: a filled summary removes the TODO flag.
cat > "$TMP/filled.rs" <<'RS'
/// Combines two numbers by adding them.
pub fn add(a: u32, b: u32) -> u32 { a + b }
RS
"$BIN" check "$TMP/filled.rs" --json | grep -q '"placeholders": 0' || fail "filled docs flagged as placeholders"
"$BIN" check "$TMP/filled.rs" --strict >/dev/null 2>&1 || fail "strict should pass with fully filled docs"
cat > "$TMP/draft.rs" <<'RS'
/// TODO: Describe the function.
///
/// # Arguments
///
/// - `a` (`u32`) - TODO: describe this parameter.
pub fn draft(a: u32) -> u32 { a }
RS
"$BIN" check "$TMP/draft.rs" --json | grep -q '"placeholders": 1' || fail "placeholder docs not detected"
"$BIN" check "$TMP/draft.rs" --strict >/dev/null 2>&1 && fail "strict should flag placeholders" || true

# 13. rustdoc cleanliness: generated docs must not add rustdoc warnings.
mkdir -p "$TMP/doccrate/src"
cat > "$TMP/doccrate/Cargo.toml" <<'TOML'
[package]
name = "doccheck"
version = "0.1.0"
edition = "2021"
TOML
cp "$TMP/complex.rs" "$TMP/doccrate/src/lib.rs"
cp "$TMP/draft.rs" "$TMP/doccrate/src/draft.rs"
echo "mod draft;" >> "$TMP/doccrate/src/lib.rs"
export PATH="$HOME/.cargo/bin:$PATH"
DOCOUT=$(cd "$TMP/doccrate" && cargo doc --no-deps --offline 2>&1) || fail "cargo doc failed: $DOCOUT"
if echo "$DOCOUT" | grep -qi "warning"; then fail "rustdoc warnings: $DOCOUT"; fi

echo "smoke tests passed"


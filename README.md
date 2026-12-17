# DocsStringsWrite

Generates structured Rust doc comments (`///`) for functions, structs,
enums, traits, unions and type aliases - from a real `syn` AST, not regex
guessing. CLI and MCP server for OpenCode.

An independent Rust reimplementation of the idea in
[chrisdbeard/rustdocstring](https://github.com/chrisdbeard/rustdocstring)
(MIT; see `NOTICE`), built terminal-first instead of as a VSCode extension.
No source code from that repository is copied.

## What it generates

- **Functions** - `# Arguments` (name + type per parameter), `# Returns`,
  `# Errors` when the return type is a `Result`, `# Safety` for `unsafe` /
  `extern` functions, `# Examples` with a `no_run` tag for unsafe functions.
- **Structs** - `# Fields` for named-field structs. Tuple structs get no
  field section (they have no named fields).
- **Enums** - `# Variants` for unit, tuple and struct variants, with field
  details for struct variants.
- **Traits** - `# Required methods` with each method signature and an
  `impl Trait for Type` placeholder example.
- **Unions** - `# Fields` plus a mandatory `# Safety` section (reading any
  field is `unsafe`, `Copy`/`ManuallyDrop` rules) and a `no_run` example.
- **Type aliases** - summary plus the aliased type.

Parsing is AST-based (`syn`), so multi-line signatures, `where` clauses,
nested generics (`Result<Vec<(String, Option<u64>)>, Box<dyn Error + Send +
Sync>>`), `impl Trait` arguments, `async fn` and `pub(crate)` / `pub(in ...)`
visibility are handled exactly. A line-based fallback parser covers files
that fail AST parsing.

Items marked `#[doc(hidden)]` and `#[cfg(test)]` items/modules are skipped.
Methods inside `impl` blocks are included: trait-impl methods count as public
API, inherent private methods do not.

## Placeholder quality

Every generated draft sentence starts with `TODO:`. `check` reports both
missing doc blocks and documented items that still contain `TODO:`
placeholders; `check --strict` exits 1 for either, which makes it CI-friendly.

## Configuration

`~/.docsstringswrite/config.json` (or `DOCSSTRINGSWRITE_HOME`):

| Key | Default | Meaning |
|---|---|---|
| `include_examples` | `true` | Generate `# Examples` sections. |
| `examples_only_public_or_extern` | `false` | Only `pub` and `extern` items get examples (restricted visibility does not count). |
| `include_safety_details` | `false` | Extra detail lines in `# Safety`. |

Environment overrides: `DOCSSTRINGSWRITE_INCLUDE_EXAMPLES`,
`DOCSSTRINGSWRITE_EXAMPLES_ONLY_PUBLIC`,
`DOCSSTRINGSWRITE_INCLUDE_SAFETY_DETAILS`, `DOCSSTRINGSWRITE_HOME`.

## Install

```bash
cd /root/docsstringswrite
./install.sh
```

Requires only Rust (`cargo`); no Node.js. Installs the binary atomically to
`~/.config/opencode/bin/docsstringswrite`, symlinks
`/usr/local/bin/docsstringswrite`, and registers the MCP server in
`~/.config/opencode/opencode.json` via the Rust `register-mcp` subcommand
(existing entries are preserved and `opencode.json.bak` is written first).

## CLI

```bash
docsstringswrite show src/lib.rs [--item helper]   # preview doc blocks
docsstringswrite write src/lib.rs [--item helper]  # insert into the file
docsstringswrite write src/lib.rs --dry-run        # preview, no write
docsstringswrite write src/lib.rs --diff           # + diff preview, no write
docsstringswrite check src/ [--json] [--strict]    # missing docs / TODO placeholders
docsstringswrite config set include_examples false
docsstringswrite doctor [--json]
docsstringswrite mcp                              # MCP stdio server
```

`write` inserts the block above the item's attributes, preserves
indentation, and uses temp-file + atomic rename. Already-documented items
are never touched; a write with nothing left to document prints
"nothing to document" and exits 0. `check --strict` exits 1 when any item is
missing docs or any doc block still contains `TODO:` placeholders.

## OpenCode integration

After installation and a restart, the agent can call:

- `docsstringswrite_generate` - preview by default; `apply: true` writes and
  returns `{applied, skipped_already_documented, file}`.
- `docsstringswrite_check` - read-only audit.
- `docsstringswrite_config_show` - current configuration.

Relative paths resolve against the workspace. Malformed JSON gets a standard
JSON-RPC parse error (`-32700`) and unknown tools/methods get JSON-RPC error
responses; the server never crashes on bad input.

## Development

```bash
cargo test --offline
cargo build --release --offline
./tests/smoke.sh
```

Unit tests pin AST accuracy: multi-line and `where` signatures, nested
generics, restricted visibility, impl-block and trait-impl methods, tuple
structs, type aliases, `#[doc(hidden)]` / `#[cfg(test)]` skipping, insertion
points above attributes and the `examples_only_public_or_extern` rule.

`tests/smoke.sh` compiles the written files with `rustc`, runs `cargo doc
--no-deps` on a temporary crate to prove the generated docs are
rustdoc-clean, exercises `--dry-run` / `--diff`, verifies `--strict` exit
codes and checks the MCP protocol including malformed input.

## License

MIT. See `LICENSE` and `NOTICE`.

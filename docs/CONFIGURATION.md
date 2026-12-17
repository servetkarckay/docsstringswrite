# Configuration

Configuration files (4):

- `.gitignore`
- `Cargo.lock`
- `Cargo.toml`
- `src/config.rs`

Environment variable names (values are never read):

| Name | Detail |
|---|---|
| `CARGO_PKG_VERSION` | used in `src/mcp.rs` |
| `DOCSSTRINGSWRITE_EXAMPLES_ONLY_PUBLIC` | used in `src/config.rs` |
| `DOCSSTRINGSWRITE_HOME` | used in `src/util.rs` |
| `DOCSSTRINGSWRITE_INCLUDE_EXAMPLES` | used in `src/config.rs` |
| `DOCSSTRINGSWRITE_INCLUDE_SAFETY_DETAILS` | used in `src/config.rs` |
| `HOME` | used in `src/util.rs` |
| `OPENCODE_CONFIG_DIR` | used in `src/main.rs` |

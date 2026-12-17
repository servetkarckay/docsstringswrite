# Changelog

All notable changes to this project are documented here.

## 0.2.0

### Added

- Real AST parsing via `syn` with a line-based fallback parser.
- Type aliases, tuple structs, impl-block methods (trait-impl methods count
  as public API) and `#[doc(hidden)]` / `#[cfg(test)]` skipping.
- `check --strict` flags TODO placeholders in addition to missing docs.
- `write --dry-run` and `write --diff`.
- `register-mcp` subcommand; `install.sh` no longer needs Node.js.
- Structured MCP `apply` summary (`applied`, `skipped_already_documented`,
  `file`) and robust JSON-RPC error handling.
- Expanded `doctor`: binary executability, registered MCP command, state
  permissions.
- Unit tests for AST accuracy and rustdoc-cleanliness verification in
  `tests/smoke.sh`.

## 0.1.0

- Initial release: doc generation for functions, structs, enums, traits and
  unions; `show`, `write`, `check`, `config`, `doctor` and the MCP server.

# Architecture

## Architecture summary

- Modules: 7 across 1 language group(s)
- Layer `src`: 7 module(s) [Rust]
- Import edges: external=12, local=15, std=14, unresolved=1
- HTTP routes: 0 (0 verified, 0 inferred)
- Layers are derived from directory structure and imports; nothing is assumed that the code does not show.

> Status: `inferred` (medium) - id `architecture-summary`
> Sources: `src/config.rs`, `src/docgen.rs`, `src/inserter.rs`, `src/main.rs`, `src/mcp.rs`, `src/parse.rs`, `src/util.rs`

```mermaid
flowchart LR
  src["src (7 files)"]
  tests["tests (1 files)"]
```

# Contributing

Thanks for improving DocsStringsWrite.

## Proposing changes

- Open an issue before larger work.
- Keep one concern per pull request.
- Generated docs must stay rustdoc-clean: run the smoke test before sending.

## Development setup

```bash
cargo build --release --offline
cargo test --offline
./tests/smoke.sh
```

## Coding style

- Idiomatic Rust, no new dependencies without a stated reason.
- Parser changes need a test with a snippet that would break without the
  guard (multi-line signature, nested generics, restricted visibility, ...).
- Generated placeholders always start with `TODO:` so `check --strict` can
  detect unfilled drafts.

## Commit conventions

Short imperative subject, then a body explaining why:

```text
parse: skip #[cfg(test)] modules

Test-only helpers are not public API and pollute the docs.
```

## Pull requests

- Describe the motivation and the behavior change.
- Paste `cargo test` and `./tests/smoke.sh` output.

## Issues

Use the issue templates for bug reports and feature requests.

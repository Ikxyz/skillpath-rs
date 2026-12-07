# skillpath

Learning-path service for the Proxify "Go beyond your stack" challenge.

**Stack: Rust** (axum, askama, htmx, SQLite, Claude API).

Status: work in progress. The domain core (skill graph, profile, gap analysis, learning path, replanning, pace) is in place with tests; the web UI, storage and agent features are being built on top.

## Run locally

Needs a Rust toolchain (stable, 1.88 or newer): https://rustup.rs

```bash
cargo run
```

Then open http://127.0.0.1:3000. Set `SKILLPATH_ADDR` to listen elsewhere.

## Check

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Layout

- `src/domain/`: pure types and logic, no I/O.
- `src/web/`: axum handlers; `templates/`: askama pages.
- `skills.json`: the skill graph from the starter kit.
- `.worklog/README.md`: decision log.
- `CHALLENGE.md`: the challenge brief from the starter kit.

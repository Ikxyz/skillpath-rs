# skillpath

Learning-path service for the Proxify "Go beyond your stack" challenge.

**Stack: Rust** (axum, askama, htmx, SQLite, Claude API).

Status: work in progress. Working now, with no LLM needed: skill profile, goal, gap analysis (add, remove, new skills), learning path, progress with time tracking and pace, replanning with a visible diff. The Claude-backed agent features are next; each one replaces a deterministic fallback that already runs.

## Run locally

Needs a Rust toolchain (stable, 1.88 or newer): https://rustup.rs

```bash
cargo run
```

Then open http://127.0.0.1:3000.

| Variable | Default | Purpose |
|---|---|---|
| `SKILLPATH_ADDR` | `127.0.0.1:3000` | listen address |
| `SKILLPATH_DB` | `sqlite://skillpath.db` | SQLite database, created on first run |

JSON API: `GET /api/skills`, `GET /api/users`, `GET /api/users/{id}`.

## Check

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Layout

- `src/domain/`: pure types and logic, no I/O.
- `src/agent/`: goal mapping and step content, fallback versions first.
- `src/store.rs`: SQLite via sqlx; `migrations/`: schema.
- `src/web/`: axum handlers; `templates/`: askama pages.
- `skills.json`: the skill graph from the starter kit.
- `.worklog/README.md`: decision log.
- `CHALLENGE.md`: the challenge brief from the starter kit.

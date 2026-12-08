# skillpath

Learning-path service for the Proxify "Go beyond your stack" challenge.

**Stack: Rust** (axum, askama, SQLite, Claude API).

## What it does

One page per user:

1. **Skill profile**: skills with level and months of experience, and a goal (role, project or new stack).
2. **Gap analysis**: the skills missing for the goal, taken from the skill graph. Add, remove or create skills.
3. **Learning path**: ordered steps (a parent skill before its children) with activities and time estimates.
4. **Progress check**: start a timer or log minutes, see pace and projected time left, finish a step and get the next one. Change the goal, profile or gap and the path is rebuilt: finished steps and logged time stay, and the page shows what was added, removed or retargeted.
5. **Agent features** (Claude):
   - maps a free-text goal to skills in the graph and proposes ones the graph lacks;
   - rewrites the next four open steps for what you already know (click again for the next four);
   - asks three questions before a step is marked done and grades the answers;
   - explains a path change in plain words.

Every agent feature has a deterministic fallback, and each result is tagged with who produced it. With no API key, a timeout, an API error or an unusable reply, the fallback answers and the page says why. The header has a **Simulate LLM outage** switch to see this without unplugging anything.

## Interface

Server-rendered pages with a small inline script, no client framework and no third-party requests (fonts are served by the app). The dashboard shows one section at a time under four summary tiles that act as tabs; without the script all sections are shown. Colour has a fixed meaning: blue is what you have, orange is missing or next, green is done, amber is a fallback. Light theme by default, with a dark-mode switch that is remembered. State changes animate: page-to-page view transitions where the browser supports them, a scripted glide where it does not, and a progress bar that moves from its previous value. Motion is off under `prefers-reduced-motion`.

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
| `ANTHROPIC_API_KEY` | unset | enables Claude; read from the environment only, never stored |
| `SKILLPATH_LLM_MODEL` | `claude-opus-5-5` | model id |
| `SKILLPATH_LLM_TIMEOUT_SECS` | `45` | per-request timeout |
| `ANTHROPIC_BASE_URL` | `https://api.anthropic.com` | API base URL |

JSON API: `GET /api/skills`, `GET /api/users`, `GET /api/users/{id}`.

## Check

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Layout

- `src/domain/`: pure types and logic, no I/O.
- `src/agent/`: the four agent features, each with its fallback.
- `src/llm/`: `LlmClient` trait, Claude client over HTTP, scripted fake for tests.
- `src/store.rs`: SQLite via sqlx; `migrations/`: schema.
- `src/web/`: axum handlers; `templates/`: askama pages.
- `assets/fonts/`: DM Sans and Space Grotesk (SIL Open Font License), embedded in the binary.
- `skills.json`: the skill graph from the starter kit.
- `.worklog/README.md`: decision log.
- `CHALLENGE.md`: the challenge brief from the starter kit.

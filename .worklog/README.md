# Work log

Record the decisions that shaped your solution, and why you made them. Pick real choices you had to weigh, not every small step. Judges and reviewers read this alongside your code, demo and agent files.

Keep it short: a few lines per field is enough. Don't put your name or other personal details in this file.

## Linking decisions to your git history

Every decision must be traceable in your commits. Follow these three rules:

1. **Give each decision an ID**: `D1`, `D2`, `D3`, and so on, in the order you make them.
2. **Log it when you make it.** Add the entry to this file in the same commit as the first code that carries the decision out, or in an earlier commit. Don't write the log at the end.
3. **Tag every commit that carries the decision out** with a trailer on the last line of the commit message:

   ```
   Add retry wrapper for outbound HTTP calls

   Decision: D4
   ```

   A commit that carries out more than one decision gets one trailer line per decision.

Don't squash, rebase or force-push your history, because that removes the link between this log and your code.

Check your links before you submit:

```
git log --grep="Decision: D4" --oneline
git log --oneline -- .worklog/README.md
```

The first command should list the commits for that decision. The second should show this file growing over the five days, not appearing in one commit at the end.

## About your build

| | |
|---|---|
| Stack you built in | Rust |
| Interface (API, CLI, UI, other) | Web UI (server-rendered) with a JSON API alongside |
| Coding agent(s) and model(s) | Claude Code (Claude Fable 5.2) |
| LLM used in the agent feature | Claude (Anthropic Messages API) |
| Extensions built, if any | Time tracker with pace projection (planned) |

## Decisions

### D1. Build in Rust

- **When:** day 4
- **Area:** architecture
- **Context:** my distance tier offered more than one stack; I had to pick one I don't know and ship in the time left.
- **Options considered:** Rust; the other stack on my dashboard.
- **Choice:** Rust.
- **Why:** the type system fits the problem (levels, statuses and goals are closed sets, ids must not mix), and the compiler catches agent mistakes early. Trade-off: slower start, toolchain had to be installed first.
- **Agent's role:** I chose the stack. The agent proposed the module split (pure domain, then web, storage, LLM) and wrote the domain core with tests; I approved the plan before any code.
- **Commits:** see `git log --grep="Decision: D1"`
- **Looking back:** to fill in at the end.

### D2. Server-rendered web UI with axum, askama and htmx

- **When:** day 4
- **Area:** interface
- **Context:** any interface is allowed; the demo is a 3-minute screen recording that must show five capabilities.
- **Options considered:** CLI with clap; JSON API plus a hand-written JS page; a Rust WASM frontend; server-rendered HTML with htmx.
- **Choice:** axum handlers rendering askama templates, htmx for partial updates, JSON routes alongside.
- **Why:** a UI shows the path and its changes better than terminal output, and this keeps all logic in the scored stack in one binary. Trade-off: more to learn than a CLI. The agent recommended CLI first; I overruled it for the demo value.
- **Agent's role:** laid out the options with trade-offs and checked current axum and askama docs (askama dropped its axum integration crate, so templates render to a string and are wrapped in `Html`).
- **Commits:** see `git log --grep="Decision: D2"`
- **Looking back:** to fill in at the end.

### D3. Keep the domain pure and model it with newtypes and enums

- **When:** day 4
- **Area:** architecture
- **Context:** gap analysis, path ordering and replanning are the core logic and must be testable without a server, database or LLM.
- **Options considered:** logic inside web handlers; a `domain` module with no I/O that everything else depends on.
- **Choice:** `src/domain/` with a `SkillId` newtype, `Level`/`StepStatus`/`GoalKind`/`GapReason` enums and `thiserror` error enums. The skill tree gives the ordering: a parent is a prerequisite of its children.
- **Why:** invalid states don't compile, and unit tests run in milliseconds. Trade-off: mapping code between domain types and storage rows later.
- **Agent's role:** wrote the module and tests; I set the rule that parents count as prerequisites and that users can remove them from the gap.
- **Commits:** see `git log --grep="Decision: D3"`
- **Looking back:** to fill in at the end.

### D4. Fallback first for every agent feature

- **When:** day 4
- **Area:** agent feature
- **Context:** judges score how the agent feature behaves when an LLM call fails.
- **Options considered:** build LLM features first and add error handling after; build each feature's deterministic version first and let the LLM improve on it behind a trait.
- **Choice:** deterministic version first. Each LLM call goes through one `LlmClient` trait, its output is validated against the skill graph, and the UI labels which source answered.
- **Why:** the app works end to end with no key and no network, so a failed call degrades the answer instead of breaking the flow. Trade-off: every feature is written twice.
- **Agent's role:** proposed the approach; I added the scope (goal mapper, personalised steps, progress assessor, replan explainer) and a time tracker.
- **Commits:** see `git log --grep="Decision: D4"`
- **Looking back:** to fill in at the end.

### D5. SQLite through sqlx, one JSON document per learner

- **When:** day 4
- **Area:** data
- **Context:** profiles, goals, gap adjustments, paths and logged time must survive a restart, with about a day left to build everything else.
- **Options considered:** fully normalised tables (profile skills, requirements, adjustments, steps); one row per user holding the learner aggregate as JSON; no database, a JSON file on disk.
- **Choice:** sqlx with SQLite and an embedded migration. `users.state` holds the serialised `Learner`; custom skills, which are shared between users, get their own table.
- **Why:** the learner is always loaded and saved as a whole, so a document maps one-to-one onto the domain type and needs no row-mapping code. Trade-off: no SQL queries across learners (for example "who is learning Docker"), and a schema change means migrating JSON.
- **Agent's role:** the agent proposed the document approach to save time and wrote the store with in-memory tests; I accepted the trade-off given the deadline.
- **Commits:** see `git log --grep="Decision: D5"`
- **Looking back:** to fill in at the end.

## Anything else

Started on day 4 of 5, so scope is cut to fit.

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
| Extensions built, if any | Time tracker with pace projection; knowledge check before a step is done; explanation of path changes; simulated-outage switch; custom skills; JSON API |

## Decisions

### D1. Build in Rust

- **When:** day 4
- **Area:** architecture
- **Context:** my distance tier offered more than one stack; I had to pick one I don't know and ship in the time left. My everyday stacks are TypeScript (Node) and Dart (Flutter).
- **Options considered:** Rust; Go.
- **Choice:** Rust.
- **Why:** the type system fits the problem (levels, statuses and goals are closed sets, ids must not mix), and the compiler catches agent mistakes early. Trade-off: slower start, toolchain had to be installed first.
- **Agent's role:** I chose the stack. The agent proposed the module split (pure domain, then web, storage, LLM) and wrote the domain core with tests; I approved the plan before any code.
- **Commits:** see `git log --grep="Decision: D1"`
- **Looking back:** Rust was the right call. My daily stacks are TypeScript and Dart, so ownership and traits were new, but the compiler turned most agent mistakes into build errors before I saw them. The cost was real: the first hours went to the toolchain and to learning how axum, askama and sqlx fit together.

### D2. Server-rendered web UI with axum, askama and htmx

- **When:** day 4
- **Area:** interface
- **Context:** any interface is allowed; the demo is a 3-minute screen recording that must show five capabilities.
- **Options considered:** CLI with clap; JSON API plus a hand-written JS page; a Rust WASM frontend; server-rendered HTML with htmx.
- **Choice:** axum handlers rendering askama templates, htmx for partial updates, JSON routes alongside.
- **Why:** a UI shows the path and its changes better than terminal output, and this keeps all logic in the scored stack in one binary. Trade-off: more to learn than a CLI. The agent recommended CLI first; I overruled it for the demo value.
- **Agent's role:** laid out the options with trade-offs and checked current axum and askama docs (askama dropped its axum integration crate, so templates render to a string and are wrapped in `Html`).
- **Commits:** see `git log --grep="Decision: D2"`
- **Looking back:** htmx did not earn its place and was removed, see D8. Server-rendered pages held up.

### D3. Keep the domain pure and model it with newtypes and enums

- **When:** day 4
- **Area:** architecture
- **Context:** gap analysis, path ordering and replanning are the core logic and must be testable without a server, database or LLM.
- **Options considered:** logic inside web handlers; a `domain` module with no I/O that everything else depends on.
- **Choice:** `src/domain/` with a `SkillId` newtype, `Level`/`StepStatus`/`GoalKind`/`GapReason` enums and `thiserror` error enums. The skill tree gives the ordering: a parent is a prerequisite of its children.
- **Why:** invalid states don't compile, and unit tests run in milliseconds. Trade-off: mapping code between domain types and storage rows later.
- **Agent's role:** wrote the module and tests; I set the rule that parents count as prerequisites and that users can remove them from the gap.
- **Commits:** see `git log --grep="Decision: D3"`
- **Looking back:** paid off most. Replanning, the gap and progress are plain functions with 30+ unit tests and no mocks, and the web and agent layers never had to touch path rules. `SkillId` as a newtype caught id mix-ups at compile time.

### D4. Fallback first for every agent feature

- **When:** day 4
- **Area:** agent feature
- **Context:** judges score how the agent feature behaves when an LLM call fails.
- **Options considered:** build LLM features first and add error handling after; build each feature's deterministic version first and let the LLM improve on it behind a trait.
- **Choice:** deterministic version first. Each LLM call goes through one `LlmClient` trait, its output is validated against the skill graph, and the UI labels which source answered.
- **Why:** the app works end to end with no key and no network, so a failed call degrades the answer instead of breaking the flow. Trade-off: every feature is written twice.
- **Agent's role:** proposed the approach; I added the scope (goal mapper, personalised steps, progress assessor, replan explainer) and a time tracker.
- **Commits:** see `git log --grep="Decision: D4"`
- **Looking back:** writing the fallback before the LLM call meant the app was complete with no key, and the live test later changed nothing in the fallbacks. I would do this again on any LLM feature.

### D5. SQLite through sqlx, one JSON document per learner

- **When:** day 4
- **Area:** data
- **Context:** profiles, goals, gap adjustments, paths and logged time must survive a restart, with about a day left to build everything else.
- **Options considered:** fully normalised tables (profile skills, requirements, adjustments, steps); one row per user holding the learner aggregate as JSON; no database, a JSON file on disk.
- **Choice:** sqlx with SQLite and an embedded migration. `users.state` holds the serialised `Learner`; custom skills, which are shared between users, get their own table.
- **Why:** the learner is always loaded and saved as a whole, so a document maps one-to-one onto the domain type and needs no row-mapping code. Trade-off: no SQL queries across learners (for example "who is learning Docker"), and a schema change means migrating JSON.
- **Agent's role:** the agent proposed the document approach to save time and wrote the store with in-memory tests; I accepted the trade-off given the deadline.
- **Commits:** see `git log --grep="Decision: D5"`
- **Looking back:** good enough for the scope. One JSON document per learner kept storage to one small file and let the domain types change without migrations. It would not survive concurrent edits to one learner or queries across learners; with more time I would normalise steps and time logs.

### D6. Call Claude over plain HTTP behind one small trait

- **When:** day 4
- **Area:** agent feature
- **Context:** Anthropic ships no official Rust SDK, and every agent feature needs the same thing: send a prompt, get typed JSON back, or learn exactly why not.
- **Options considered:** a community SDK crate; an OpenAI-compatible shim; `reqwest` against the Messages API with structured outputs.
- **Choice:** `reqwest` plus an `LlmClient` trait with one method. The request asks for a JSON Schema reply (`output_config.format`), and `LlmError` names each failure: no key, timeout, transport, API status, refusal, cut-off, malformed. One retry on transient statuses only.
- **Why:** no dependency on an unofficial crate's idea of the API, and the trait lets tests script replies and failures without a network. Trade-off: I own the request shape, and it is untested against the live API until a key is set. The trait returns a boxed future instead of `async fn` so it works as `dyn LlmClient`.
- **Agent's role:** the agent read the current API reference before writing the request (model id, version header, structured output field, refusal handling) and wrote the client and a scripted fake. I chose the provider.
- **Commits:** see `git log --grep="Decision: D6"`
- **Looking back:** the request shape was accepted by the live API on the first try. The one live problem was schema key order, see D9.

### D7. Never trust the model's answer, always show who answered

- **When:** day 4
- **Area:** agent feature
- **Context:** four features use the LLM: goal mapping, personalised steps, a knowledge check before a step is done, and an explanation of path changes. Each can fail or return nonsense.
- **Options considered:** show an error and let the user retry; silently use a fallback; use a fallback and label it.
- **Choice:** every feature returns an `Outcome` carrying the value and an `Attribution` (Claude or fallback, plus the reason). Model output is validated first: skill ids must exist in the graph, steps must be open steps on the path, empty text is dropped. The UI tags each result and a header switch simulates an outage so the failure path can be shown on demand.
- **Why:** the user is never blocked and never misled about where an answer came from. Trade-off: the fallback knowledge check is self-certification, which proves less; it says so on screen.
- **Agent's role:** the agent proposed the outage switch for the demo and wrote the features; I asked for all four features plus the time tracker.
- **Commits:** see `git log --grep="Decision: D7"`
- **Looking back:** the labels made the live bug in D9 visible at once: the page said "fallback" and gave the reason, where a silent fallback would have hidden it. The self-certified check is still the weakest part.

### D8. Drop htmx, keep plain form posts with a small inline script

- **When:** day 4
- **Area:** UI
- **Context:** D2 planned htmx for partial updates. In practice every action changes several sections at once (a finished step moves the profile, the gap, the path and the progress), and htmx was only loaded from a CDN to boost full-page posts.
- **Options considered:** keep htmx from the CDN; vendor htmx into the repo; plain form posts with redirects plus a few lines of inline script.
- **Choice:** plain forms, a 303 redirect after each post, and about 25 lines of inline script that restore the scroll position, show a busy state during slow agent calls and tick the running timer.
- **Why:** no third-party script without an integrity hash, the page works offline for whoever runs it, and each response is the whole truth from the server. Trade-off: the whole page reloads on each action, which is fine at this size.
- **Agent's role:** the agent's own security review flagged the CDN script; it proposed and wrote the replacement. I asked for the UI polish.
- **Commits:** see `git log --grep="Decision: D8"`
- **Looking back:** no regrets. Scroll restore plus a busy state covers what htmx was doing here.

### D9. Personalise four steps per call, schema in reading order, one re-ask

- **When:** day 4
- **Area:** agent feature
- **Context:** first run against the live API. Goal mapping, quiz, grading and explanation worked unchanged. Personalised steps fell back about half the time: Claude answered with a 35-token stub (one step, empty activities).
- **Options considered:** leave it to the fallback; switch on thinking or raise effort; one call per step; fix the request.
- **Choice:** `serde_json` with `preserve_order`, so the schema reaches the API as written (`skill_id`, `rationale`, `activities`) instead of alphabetically; plan the next four unplanned steps per click; ask once more when a reply has no usable step, then fall back.
- **Why:** with sorted keys the model had to write activities before naming the skill. After the change six live calls out of six returned real plans in about 12s each. Four steps keep the call well inside the 45s timeout, and the user personalises what is next, not step eleven. Trade-off: several clicks to cover a long path.
- **Agent's role:** the agent ran the live calls, printed the raw replies to find the stub, spotted the key order and made the fix. I supplied the key in my own terminal and restarted the app.
- **Commits:** see `git log --grep="Decision: D9"`
- **Looking back:** I should have tested against the live API a day earlier; scripted tests cannot show how a real model reacts to a schema. Key order in a structured-output schema is now something I check first.

### D10. Restyle on an existing design system, with motion that shows what changed

- **When:** day 5
- **Area:** UI
- **Context:** the first UI worked but was generic and purple, every step was expanded, and a full-page reload after each action gave no hint of what had changed.
- **Options considered:** tune the existing styles; pull in a CSS framework; apply a design system I already maintain for my own products (tokens for colour, type, radius and motion) and add motion by hand.
- **Choice:** the design system's tokens as CSS variables (light and dark), its two fonts served from the binary, blocks told apart by fill instead of borders, one primary button per view, and a ring that marks every control and result that involves the agent. Open steps are `<details>`, only the next one expanded. Motion: cross-document view transitions between page states, with a scripted position-glide where the browser has none; the progress bar and step count animate from their previous value; busy line and button label during agent calls. All of it is off under `prefers-reduced-motion`.
- **Why:** state changes are the product here (gap shrinks, step completes, path replans), so motion earns its place by showing them. View transitions give that to a server-rendered app with no client framework. Self-hosted fonts keep D8's rule of no third-party requests. Trade-off: about 90 lines of inline script instead of 25.
- **Agent's role:** I asked for the design system, fluid micro-animations and no purple. The agent read the tokens, proposed the layout and motion, built it and tested it in a browser, including the case where view transitions do not run.
- **Commits:** see `git log --grep="Decision: D10"`
- **Looking back:** written on the last day, so only this: the hidden-tab test cost time, because view transitions are skipped when the page is not visible.

### D11. One section at a time, colour with a fixed meaning, light by default

- **When:** day 5
- **Area:** UI
- **Context:** after D10 the page was easier on the eye but still showed all four sections at once in black, white and grey. It was hard to see where to look or what had changed, and I prefer it light.
- **Options considered:** keep one dense page and only add colour; split into separate pages per section; keep one page but show one section at a time under four always-visible summary tiles.
- **Choice:** four tiles (skills known, skills missing, path as dots, steps done with the progress bar) that work as tabs and stay on screen, so every action still shows its effect on the other sections. Colour has one job each: blue for what I have (levels, experience, time put in), orange for what is missing or next, green for done, amber for fallback, black pill with a ring for anything the agent made. The path is a timeline, progress a ring plus time-per-step bars. Light is the default; a switch in the top bar keeps the dark theme and remembers the choice.
- **Why:** tabs cut what is on screen to one task without losing the overview, and a fixed colour meaning lets me read a row without reading its text. Trade-off: tabs need the inline script; without it all four sections are shown stacked, so nothing is lost.
- **Agent's role:** I said it was too monochrome and too dense and asked for a light default with a toggle. The agent proposed tiles-as-tabs and the colour roles, built them and checked light, dark and a phone-width screen in a browser.
- **Commits:** see `git log --grep="Decision: D11"`
- **Looking back:** written on the last day; the colour roles took one pass because the design system already had the tokens.

## Anything else

Started on day 4 of 5, so scope is cut to fit. What I left out: accounts and login (users are picked from a list), a normalised schema, streaming of agent replies, and a stronger fallback for the knowledge check.

All five agent calls were run against the live Claude API on day 4; the rest of the time they are covered by scripted-client tests, including the outage path.

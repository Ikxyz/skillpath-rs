# skillpath: agent notes

Hackathon entry, scored on idiomatic Rust, five core capabilities and an agent feature that survives LLM failure. Brief: `CHALLENGE.md`.

## Rules

- Stack is Rust only. No other backend language.
- Never store a secret: no keys, tokens or `.env` values in the repo, logs or database.
- Git history stays as is: no squash, rebase, amend of pushed commits or force-push.
- Every real decision gets an entry in `.worklog/README.md` in the same commit as (or before) the first code that carries it out, and each such commit ends with `Decision: Dn`.

## Code

- `src/domain/` stays pure: no I/O, no async, no web or database types.
- Newtype ids, enums over strings, `Result` with `thiserror` enums. No `unwrap`/`expect` outside tests.
- Every LLM call goes through the `LlmClient` trait and has a deterministic fallback; callers must be able to tell which one answered.
- Comments only for a non-obvious reason, two lines at most.

## Before each commit

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

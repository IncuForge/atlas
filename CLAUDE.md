# CLAUDE.md

Read **[AGENTS.md](AGENTS.md) first** — it holds the project identity, the Pi boundary, the
repository map, and the Rust style rules, and it is authoritative. This file adds only the
operational details that are easy to get wrong and are not covered there.

## What this checkout is

Atlas is a local-first terminal and agentic workspace: **Warp → Zap → Atlas**. Compass is Atlas's
graphical interface to the *externally installed* [Pi](https://pi.dev) coding agent, spoken over
Pi's JSON-RPC interface.

This directory is usually a **git worktree** (`zap/.worktrees/atlas-compass`, branch `atlas-main`,
remote `atlas` → `IncuForge/atlas`), not a standalone clone. The sibling `../../pi` checkout is a
read-only reference for Pi's RPC contract. Never edit it — see the Pi boundary in AGENTS.md.

## Build and test

Normal check for application changes:

```bash
CARGO_INCREMENTAL=0 cargo check -p warp --bin atlas
```

Run the app:

```bash
cargo run -p warp --bin atlas
```

**Tests live in the `warp` lib, not the `atlas` bin.** `cargo test -p warp --bin atlas` compiles
and reports `0 tests` — the bin is a thin wrapper and it looks like a pass. Always use:

```bash
CARGO_INCREMENTAL=0 cargo test -p warp --lib
```

Scope to the Compass surface while iterating:

```bash
CARGO_INCREMENTAL=0 cargo test -p warp --lib compass::
```

The Pi-boundary crates are small and fast, so test them directly:

```bash
CARGO_INCREMENTAL=0 cargo test -p pi_rpc -p compass_core
```

## The test suite does not pass clean

`cargo test -p warp --lib` currently reports roughly **282 pre-existing failures** out of ~3,740.
Nearly all panic with `Cannot get singleton model of type ... that was never registered` — an
inherited test-harness setup problem, not a regression.

**Never report a green or red suite from a single run.** Capture a baseline before judging:

```bash
git stash push -m baseline && CARGO_INCREMENTAL=0 cargo test -p warp --lib 2>&1 | grep -E '^test .*FAILED$' | sort > /tmp/fail_head.txt && git stash pop
```

Then diff your run's failures against `/tmp/fail_head.txt`. Only a *difference* is your regression.
The Compass tests (`compass::`) and the `pi_rpc`/`compass_core` crates do pass clean, so treat those
as the real signal for Compass work.

## Formatting

`.rustfmt.toml` pins `edition = "2018"`. rustfmt accepts either ordering of names inside a `use`
group, so it will **not** normalize them for you and it is **not** the cause of import churn — if a
diff reorders imports, something else did it, and per AGENTS.md that churn should be reverted rather
than committed.

## Where the Compass code lives

| Path | Role |
| --- | --- |
| `crates/pi_rpc/` | Pi process spawn, JSONL codec, command/protocol types. No panics; keep it that way. |
| `crates/compass_core/` | Backend-neutral event normalization and Pi model/state decoding. |
| `app/src/compass/` | Session model, runtime bridge, response plumbing. |
| `app/src/settings_view/` | Graphical settings pages. Large and currently untested. |

## Things worth knowing before you change Compass

- **Unknown Pi events must stay non-fatal.** `normalize_event` funnels anything unrecognized into
  `CompassEvent::Unknown`, which is what lets a newer Pi run against an older Atlas.
- **Streaming reads deltas only.** Pi 0.83 removed the cumulative `message` and
  `assistantMessageEvent.partial` fields. Do not reintroduce a dependency on them.
- **Failed-response handling is allowlisted** to `set_model` and `set_thinking_level`. That is
  deliberate: it lets commands an older Pi does not support fail silently instead of surfacing an
  error. Add to the allowlist only when a rejection genuinely deserves user-visible failure.
- **Per-session state is cloned wholesale** by `live_sessions()` on a settings render path. Anything
  added to `CompassSessionState` is copied per session, per render — keep it small and bounded.
- **`TESTED_PI_MINOR` in `crates/pi_rpc/src/process.rs`** drives the tested/untested compatibility
  banner. Only raise it after actually exercising Atlas against that Pi release.
- **The pi.dev package catalog is HTML-scraped** with regexes in `app/src/compass/model.rs`. It has
  one fixture test and no API contract, so treat it as fragile and fail loudly rather than silently
  showing an empty catalog.

## Validation before handing work back

1. Confirm no files under the Pi checkout changed.
2. `git diff --check`.
3. `CARGO_INCREMENTAL=0 cargo check -p warp --bin atlas`.
4. Relevant focused tests, compared against a baseline (see above).
5. Report remaining warnings and anything you could not verify — especially behavior that needs a
   live Pi or a specific platform.

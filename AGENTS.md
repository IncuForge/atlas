# AGENTS.md

This file guides automated agents and contributors working on Atlas.

## Project identity

Atlas is a local-first terminal and agentic workspace forked from Zap and Warp. Compass is Atlas's graphical interface for the external Pi coding-agent runtime.

- Keep user-facing text, documentation, code comments, and agent responses in English.
- Do not add Chinese or Japanese UI or documentation unless a maintainer who understands the language can author and review it confidently.
- Preserve the acknowledgements for Warp, Zap, Pi, and Pi package authors.
- Use Atlas for the application name and Compass for the Pi-powered agent workspace.

## Pi boundary

The Pi repository and installed Pi packages are external dependencies. Do not modify them.

- Never edit `../pi` or vendor Pi source into Atlas.
- Integrate Pi through its public CLI, JSON-RPC, configuration, session, and package interfaces.
- Do not inject Atlas, Compass, Warp, Zap, or Oz system prompts into Pi.
- Keep Pi independently updatable without requiring an Atlas release.
- Treat Pi configuration and session files as shared state that may also be used by other terminals.

## Repository map

- `app/`: Atlas application assembly, views, settings, persistence, and platform integration.
- `app/src/compass/`: Pi runtime bridge, providers, packages, sessions, and JSON-RPC state.
- `app/src/terminal/`: terminal and Compass conversation surfaces.
- `app/src/settings_view/`: graphical settings pages.
- `crates/warpui` and `crates/warpui_core`: cross-platform UI framework.
- `crates/ai`: legacy shared AI types and infrastructure still required by the application shell.
- `app/assets/`: bundled Atlas assets and shell integration resources.
- `docs/`: product and implementation documentation.

## Engineering rules

- Make the smallest change that fully addresses the request.
- Preserve unrelated user changes in a dirty worktree.
- Search with `rg` or `rg --files` before using slower alternatives.
- Use `apply_patch` for targeted file edits.
- Do not add dependencies when the standard library or an existing dependency is sufficient.
- Use existing UI components and patterns before creating new abstractions.
- Keep platform-specific behavior behind the appropriate `#[cfg(target_os = "...")]` boundary.
- Spawn child processes through the workspace `command` crate, not `std::process::Command`.
- Keep terminal-model lock scopes minimal and never call code that may re-lock the terminal model while holding a lock.
- Use Diesel migrations for persistent schema changes; do not edit generated schema files manually.
- Do not add telemetry, analytics, crash uploads, or background network reporting.
- Network access must be initiated by an explicit product feature, such as Pi provider checks, package browsing, or updates.

## Rust style

- Name context arguments `ctx` and place them last.
- Prefer imports over long inline module paths.
- Use inline format arguments such as `format!("{value}")`.
- Keep `match` statements exhaustive when practical.
- Remove unused parameters and update callers instead of adding underscore prefixes.
- Avoid unrelated formatting or comment changes.

## Validation

For normal application changes, run:

```bash
CARGO_INCREMENTAL=0 cargo check -p warp --bin atlas
```

Add the smallest focused test for non-trivial behavior. Run broader test suites only when the scope or risk warrants them.

Before handing work back:

1. Confirm no files under the Pi repository were changed.
2. Run `git diff --check`.
3. Run the relevant Cargo check or focused test.
4. Report any remaining warnings or unverified platform behavior clearly.

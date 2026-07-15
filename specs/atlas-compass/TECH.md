# Atlas Compass technical plan

## Boundary

The integration is a subprocess boundary. Atlas must not import Pi's TypeScript implementation or
read source files from a Pi checkout at build or runtime.

```text
Compass UI -> Compass session model -> pi_rpc -> `pi --mode rpc`
                                             -> Pi JSONL sessions
```

Each active Compass conversation owns one supervised Pi RPC process. Inactive conversations remain
Pi JSONL session files and are reopened with Pi's session options. Standard output is reserved for
strict LF-delimited JSON records; standard error is captured separately for diagnostics.

## Phases

1. Add a standalone `pi_rpc` Rust crate with tolerant protocol types, strict LF framing, request ID
   correlation primitives, and protocol fixture tests.
2. Add supervised Pi process lifecycle management using the workspace `command` crate.
3. Introduce a backend-neutral Compass session model and adapt Pi events into native conversation
   items.
4. Wire an experimental Compass entry point to prompt, stream, abort, select models, compact, and
   resume sessions.
5. Replace provider/model settings with Pi RPC model discovery plus Pi-owned authentication and
   custom-provider configuration.
6. Add Pi Packages, Knowledge > Skills, conditional MCP, and optional Web Search pages.
7. Add versioned Pi runtime installation, compatibility probes, atomic activation, and rollback.
8. Apply Atlas and Compass user-facing branding, then remove legacy agent/provider/MCP/skill code.
9. Audit requirements, migrations, licensing, cross-platform behavior, and release packaging.

## Compatibility rules

- Split incoming records on byte `0x0a` only. A trailing carriage return is accepted.
- Correlate responses by the optional string request ID; events remain asynchronous.
- Preserve unrecognized event kinds and payload fields.
- Bound individual records to prevent an untrusted subprocess from growing memory without limit.
- Never pass secrets in command-line arguments or logs.
- New Pi versions must pass version and capability probes before Atlas activates them.
- Existing processes continue on their original Pi version until their session becomes idle.

## Package policy

Atlas may recommend curated Pi packages, but package execution remains a disclosed user choice.
Curated defaults use reviewed, pinned versions. Users may choose a latest-version channel explicitly.
Atlas invokes Pi's own install, remove, and update commands rather than reimplementing its package
manager.

`pi-search-hub` is the first specialized package adapter. Its configuration adapter must be
versioned, preserve unknown JSON fields, store secrets outside `search.json` where possible, and
fall back to the extension's commands when its schema is newer than Atlas understands.


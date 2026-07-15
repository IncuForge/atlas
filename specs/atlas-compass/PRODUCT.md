# Atlas and Compass

## Product direction

Atlas is a terminal and agentic workspace built from Zap. Compass is Atlas's native graphical
workspace for the Pi coding agent and is presented as **"Compass - Agentic workspace for Pi!"**.

Atlas owns the native interface, process supervision, settings, package discovery, and rich tool
rendering. Pi owns the agent loop, provider calls, tools, extensions, skills, prompt templates,
compaction, and conversation sessions.

## Requirements

- Do not modify the Pi repository or require a private Pi fork.
- Communicate with released Pi runtimes only through Pi's documented RPC protocol and CLI.
- Allow the Pi runtime to update independently from the Atlas application within a tested RPC
  compatibility range.
- Make Pi the default and eventually the only built-in Compass agent backend.
- Retain Atlas's rich native conversation interface for Pi messages, tool calls, results, prompts,
  approvals, session navigation, and compaction.
- Replace the native Zap provider catalog and `models.dev` integration with Pi's provider and model
  registry.
- Replace Zap's runtime extension, skill, and MCP implementations with Pi-owned packages and
  resources.
- Populate the Compass slash-command menu and Knowledge > Skills page from Pi RPC discovery.
- Show MCP configuration only when a recognized Pi MCP extension is installed.
- Provide a Pi package gallery for extensions, skills, prompt templates, and themes.
- Treat web search as an optional extension capability. Recommend `pi-search-hub`, but do not assume
  it is the only supported search extension.
- Provide a specialized Compass Web Search page when `pi-search-hub` is installed and a generic tool
  presentation for other search extensions.
- Store provider and search credentials in the operating-system credential store and expose them to
  Pi through supported environment-variable references where possible.
- Change non-critical user-facing Zap and Warp branding to Atlas.
- Change user-facing Oz and Zap Agent branding to Compass while retaining required upstream license
  and attribution text.
- Preserve unknown RPC and third-party configuration fields so compatible updates do not silently
  lose data.
- Keep the legacy agent available behind a development feature flag only while the migration is in
  progress; remove it after the Pi-backed flows reach parity.

## First shippable slice

An experimental Compass session launches an unmodified Pi process in RPC mode, sends a prompt,
renders streamed messages and tool activity in the native interface, aborts a running turn, selects
a model, persists the Pi JSONL session, and resumes it after Atlas restarts.


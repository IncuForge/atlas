# Atlas roadmap

Atlas is a terminal and agentic workspace built on Zap and Warp, with Compass serving as a graphical interface for the independently installed Pi coding agent. Atlas is not building or maintaining a second agent runtime.

This roadmap describes the direction of the Atlas integration rather than commitments from the Pi, Zap, or Warp projects.

## Current foundation

- Compass streams Pi responses and tool activity through Pi's JSON-RPC interface.
- Desktop Compass uses Pi unconditionally; the former runtime migration switch and silent legacy-agent fallback have been removed.
- Pi remains external and independently upgradeable; Atlas does not patch Pi or its packages.
- Pi owns providers, authentication, models, sessions, compaction, extensions, skills, prompt templates, themes, and package installation.
- Atlas presents Pi providers and model catalogues graphically, including credentials, endpoint overrides, health checks, and model selection.
- Provider discovery supports Windows npm launchers and file URLs, reports incomplete nonstandard installations, and times out stalled Pi inventory requests.
- Provider/model catalogue work is deferred until a relevant view opens instead of delaying the first terminal window.
- The active-session model tooltip reports the provider, model, and thinking level confirmed by Pi rather than only the requested global selection.
- Atlas Model Sets provide named, ordered Pi model scopes with optional per-model thinking defaults for new Compass sessions without altering Pi's own settings.
- Atlas reads the live Pi package catalogue and delegates one-click package installation to Pi.
- Web search and MCP are optional Pi package capabilities, with `pi-search-hub` and `pi-mcp-adapter` presented as recommendations rather than mandatory dependencies.
- Atlas workspaces can retain the Pi session file and working directory needed to resume a Compass conversation.
- The Context Usage indicator follows Pi's current session context estimate.
- Compass exposes Pi's native follow-up queue, compaction events, session tree, branch points, and clone/fork operations without rewriting Pi session files.
- The slash menu combines Pi's live extension, skill, and prompt-template command inventory with the 11 built-ins that have faithful JSON-RPC or native desktop equivalents; TUI-only commands are identified explicitly instead of being sent as prompts.
- Portable Pi extension UI notifications, selections, confirmations, and editor-text updates are bridged into Atlas.
- Snippets provides a global, autosaved Markdown scratchpad outside project directories.
- Third-party CLI agents remain available as separate terminal integrations.
- Release builds currently target macOS Apple Silicon, Windows x64, and Linux x86_64 (AppImage and deb), and publish a SHA-256 manifest.
- Automatic updates fail closed when GitHub does not supply a valid SHA-256 digest for the selected asset.

## Near-term priorities

### Reliability and compatibility

- Exercise session restoration across app restarts, renamed directories, missing session files, and Pi upgrades.
- Test clean packaged installations on physical Windows and macOS systems in addition to CI coverage.
- Expand the fake-Pi integration harness beyond executable discovery to streaming, cancellation, model switching, thinking-level switching, and session resume.
- Improve capability negotiation and error messages when the installed Pi version lacks an RPC command Compass expects.
- Test provider-specific authentication paths, including OAuth and subscription-backed services, without treating them as API-key providers.
- Expand regression coverage for streaming, tool events, extension UI, cancellation, and session switching.

### Pi-native settings

- Refine provider and model discovery for very large catalogues.
- Show installed, available, updating, and failed package states clearly.
- Improve the Extensions, Skills, Web Search, and MCP pages while keeping Pi as their source of truth.
- Add a native free-text dialog for Pi extension `input` and `editor` requests; those requests currently receive an explicit cancellation rather than hanging.

### Workspace experience

- Make restored Pi sessions and their working-directory bindings easier to inspect and repair.
- Improve Snippets navigation, accessibility, and Markdown editing while preserving its simple single-document model.
- Continue removing obsolete legacy-agent UI and branding where it no longer represents Atlas behavior.
- Move the remaining rich conversation components out of legacy agent namespaces before deleting inherited execution-era models and startup services.
- Complete cross-platform packaging, signing, update, and release validation for Atlas builds.

## Release checklist

Before publishing an Atlas release, test a clean installation through terminal startup, Compass/Pi readiness, provider discovery, streamed responses, profile switching, session resume, restart restoration, Snippets persistence, and the update path from the previous release. macOS signing and notarization require an IncuForge-controlled Apple Developer certificate and notarization credentials; they are intentionally not simulated in public CI.

## Principles that constrain the roadmap

- **Do not fork Pi inside Atlas.** Improvements to the shell-side integration belong in Atlas; improvements to Pi belong upstream in Pi.
- **Do not silently fall back to a different agent.** Compass should report Pi failures clearly.
- **Do not inject an Atlas system prompt.** Pi should retain its normal behavior and extension model.
- **Do not require one provider or package.** Recommendations must remain replaceable.
- **Keep agent state portable.** Work done in Pi outside Atlas should remain visible and resumable through the same Pi storage.

Roadmap priorities may change as the integration is tested in daily use.

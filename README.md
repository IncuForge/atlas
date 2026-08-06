<div align="center">

<img src="app/assets/bundled/svg/atlas-logo-dark.svg" alt="Atlas" width="120" />

# Atlas

### A local-first terminal and agentic workspace powered by Pi

</div>

Atlas is an independent terminal workspace forked from [Zap](https://github.com/zerx-lab/zap), which itself is built on [Warp](https://github.com/warpdotdev/Warp)'s desktop terminal foundation. Its native agent experience is **Compass**: a rich graphical workspace that talks to the externally installed [Pi](https://pi.dev) coding agent over Pi's JSON-RPC interface.

Pi remains its own project. Atlas does not fork, patch, or write to Pi's source code. This separation lets Pi, its providers, sessions, extensions, skills, themes, and package ecosystem evolve independently from the shell.

## Language and documentation policy

We would love for Atlas to support more languages just like our base that is Zap Terminal. But for now, however, Atlas ships an English-only interface because the current team does not know Chinese or Japanese well enough to publish and maintain those translations with confidence. We removed the previous Chinese and Japanese localization components rather than present documentation or interface text that we could not review responsibly. This is a practical limitation of the team, not a judgment about those languages or their communities. We will gladly revisit additional language support when contributors who understand those languages can author and review it properly.

## What Atlas provides

- A fast, local-first terminal workspace with tabs, panes, SSH, and SFTP.
- **Compass**, a Pi-powered agent workspace with streaming output, the 11 Pi built-in slash commands that have faithful JSON-RPC or native desktop equivalents, live extension commands, question-command support, and session restore.
- Pi-backed context-window reporting: Compass's context-usage indicator reads Pi's current session statistics and resets correctly after compaction.
- Pi-native follow-up queues and session-tree controls, including live compaction state, branch inspection, cloning, and forking from a selected Pi message.
- A graphical Pi provider view: provider catalogues, model selection, configured credentials, endpoint overrides, and subscription-aware sign-in guidance.
- Named Model Sets that apply ordered Pi scoped-model lists and per-model thinking defaults to new Compass conversations.
- Pi-native settings for sessions, extensions, skills, MCP packages, web-search packages, and the live Pi package marketplace.
- **Snippets**, a global Markdown scratchpad that opens beside the Tools panel, autosaves in Atlas storage, and supports adding selected text to agent context.
- No Zap/Warp bundled skills ship with Atlas; install and manage agent capabilities through Pi packages and extensions instead.
- Optional integrations without locking users into one provider, extension, or search service.
- Third-party CLI agents remain available as a separate terminal-oriented integration; they do not replace Compass's rich Pi interface.

## Architecture

| Layer | Responsibility |
| --- | --- |
| Atlas | Terminal UI, workspaces, settings, and Compass presentation layer |
| Compass | Atlas's Pi-aware agent experience and JSON-RPC bridge |
| Pi | Agent runtime, providers, authentication, models, sessions, extensions, skills, themes, and packages |

The Pi process is deliberately external. Update Pi whenever you want newer agent functionality without rebuilding Atlas. Atlas reads and presents Pi-owned state, and it only asks Pi to make user-requested configuration changes.

Atlas does not add an Atlas, Compass, Zap, Oz, or Warp system prompt to Pi requests. Compass sends the user's prompt through Pi's documented RPC interface and lets Pi apply its own standard behavior, configuration, and installed extensions.

For the detailed feature and ownership model, see [Using Compass with Pi](docs/compass.md). Current development priorities are tracked in the [roadmap](docs/roadmap.md), and users coming from an upstream terminal can consult the [migration guide](docs/migrate-from-warp.md).

## Install requirements

Atlas does not bundle Pi. Before opening Compass, install the current Pi coding agent using Pi's official installer and complete at least one provider setup in Pi. Current Pi releases require Node.js 22.19 or newer. On Windows, install Git for Windows as well so Pi has the Bash environment it expects.

Atlas discovers `pi` from the user's login-shell `PATH`. If Pi is installed somewhere unusual, set `ATLAS_PI_BINARY` to the full Pi executable path before launching Atlas. Then open **Settings → Agents → Providers** to verify the detected Pi version, configure an API provider or local endpoint, or follow Pi's sign-in flow for a subscription-backed provider.

Current community builds are unsigned. macOS may require approval in **Privacy & Security**, and Windows may show a SmartScreen prompt. Linux desktop builds currently target x86_64 systems compatible with the Ubuntu 22.04 generation or newer.

## Getting started for development

1. Install the Pi coding agent separately using the requirements above.
2. Build and run Atlas:

   ```bash
   cargo run -p warp --bin atlas
   ```

3. Open **Settings → Agents → Compass** to configure providers, browse Pi packages, manage extensions and skills, configure web search or MCP support, or resume Pi sessions.

Atlas uses Pi's runtime and package configuration as the source of truth. You can use Pi in another terminal and then refresh or resume its sessions in Compass.

The Snippets button beside the Tools button opens a global Markdown scratchpad. It is stored as `snippets.md` in Atlas's data directory, autosaves as you type, and is shared across Atlas workspaces.

## Credits

Atlas exists because of the work of these open-source projects and communities:

- [Warp Terminal](https://github.com/warpdotdev/Warp) — the original terminal architecture and desktop workspace foundation.
- [Zap Terminal](https://github.com/zerx-lab/zap) — the local-first fork that Atlas builds upon.
- [Pi](https://pi.dev) — the independent coding-agent runtime that powers Compass.
- Every maintainer and author publishing extensions, skills, prompts, themes, and tools to the [Pi package ecosystem](https://pi.dev/packages).

Please review the upstream projects' licenses and notices before redistributing Atlas.

## Project principles

- **Local-first:** terminal state and agent workflows stay on the user's machine by default.
- **Pi stays independent:** Atlas never changes Pi source code or bundled extensions.
- **No proprietary agent lock-in:** bring the Pi provider, model, extension, skill, theme, or package you prefer.
- **Safe evolution:** update the agent runtime separately from the terminal workspace.

## Privacy and network behavior

Atlas is local-first and does not send terminal, Snippets, or Compass conversation content to an Atlas-operated service. Pi is run locally; it contacts only the model providers, package registries, or extensions the user has configured. Pi packages and third-party extensions have their own network behavior, so install them only from sources you trust.

The release updater checks [IncuForge/atlas](https://github.com/IncuForge/atlas) only when automatic updates are enabled or the user manually checks for an update. Atlas does not use the inherited Zap/Warp telemetry pipeline.

## License

Atlas inherits obligations from its upstream dependencies. Refer to the repository's license files and third-party notices for the applicable terms.

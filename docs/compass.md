# Using Compass with Pi

Compass is Atlas's graphical agent workspace for the independently installed [Pi coding agent](https://pi.dev). Atlas owns the terminal, panes, rich conversation interface, and settings presentation. Pi owns the agent loop and agent data.

## Runtime boundary

Atlas launches Pi as an external process in JSON-RPC mode and communicates through Pi's documented protocol. Desktop Atlas builds use this Pi-backed path unconditionally for Compass conversations; there is no runtime migration flag and no legacy-agent fallback. A Pi launch or RPC error is shown directly in the conversation.

Atlas does not modify the Pi repository, package source, or installed extensions. It also does not inject an Atlas, Compass, Zap, Oz, or Warp system prompt. User prompts are sent to Pi directly, after which Pi applies its own standard configuration and installed extensions.

This separation means Pi can be upgraded without rebuilding Atlas.

## Readiness and diagnostics

Atlas defers the provider/model catalogue until a Pi-backed settings view or model selector needs it, so opening the first terminal window does not start a temporary catalogue process. The Providers page then checks the local `pi` executable and reports its detected version and compatibility. If Pi is not on `PATH`, set `ATLAS_PI_BINARY` to its executable. A failed provider-catalogue load remains visible rather than continuously retrying; use **Retry** when Pi has been installed, upgraded, or reconfigured. **Copy diagnostics** copies only the local Pi version/path and catalogue error so it can be included in a bug report.

Atlas puts a deadline on Pi version, provider-catalogue, and command-inventory checks so a broken extension cannot leave the settings interface loading indefinitely. The provider catalogue uses a file URL when reading Pi's installed built-in models, including on Windows; if a nonstandard Pi installation does not expose that catalogue, Atlas keeps configured RPC models visible and reports that the list is incomplete.

On a clean Atlas install, onboarding now explains that Pi remains an external runtime and provides copy-only helpers for Pi's five official installation methods: curl, PowerShell, npm, pnpm, and bun. It also links to Pi's official installation page. Atlas does not execute remote installer scripts or modify the Pi source tree. The About page can reopen the same setup flow later without deleting projects, Atlas sessions, or Pi-owned configuration.

## Providers and models

The Providers page reads the provider and model catalogue exposed by the installed Pi agent. It can present providers before they are configured, save API credentials and optional endpoint overrides through Pi's configuration, check connectivity, and select the active model. Its **Custom provider** form writes Pi's documented `models.json` format for OpenAI Completions, OpenAI Responses, Anthropic Messages, and Google Generative AI endpoints; Atlas preserves unrelated JSON and does not create a parallel provider registry.

The full catalogue comes from the installed `@earendil-works/pi-ai` package, while availability comes from Pi's `get_available_models` RPC response. A model can therefore be absent when the installed Pi version does not catalogue it, a local server exposes only its currently loaded models, or Pi cannot resolve authentication for that provider. Custom providers require explicit model IDs because many OpenAI-compatible endpoints do not expose a reliable model-list API.

Not every provider uses an API key. OAuth and subscription-backed providers must use the authentication flow supported by Pi and the upstream service. Atlas should not present a subscription login as if it were a conventional metered API credential.

Pi remains the source of truth. Provider or model changes made through Pi outside Atlas become visible to Compass when its state is refreshed or a new session is started.

Compass serializes the selected provider, model, and thinking level immediately before each prompt, so an existing conversation can switch models without being recreated. Pi rejection is surfaced as a conversation error instead of silently sending the prompt to the previous model.

The model selector distinguishes the requested selection from the state confirmed by the active Pi session. Its tooltip shows the provider, model, and thinking level last reported by Pi, making it possible to verify which runtime actually answers a conversation.

Thinking choices come from Pi's model metadata. Models with provider-specific levels expose only those levels; LM Studio reasoning models use an **Off/On** control, with **On** mapped to Pi's `high` level. Models that do not advertise reasoning show no thinking control.

## Model Sets

Model Sets are Atlas-owned named presets for Pi's native scoped-model behavior. A set contains an ordered list of configured Pi models and may pin a Pi thinking level for each entry. Atlas passes the active set through Pi's `--models` launch option when starting a new Compass session; Pi remains responsible for resolving the models and applying the scope.

Changing the active Model Set does not restart an existing Pi process. Existing conversations retain their current process and can still switch individual models through Pi RPC. Selecting **Pi default scope** makes new conversations use Pi's normal global or project `enabledModels` configuration.

Model Sets are stored in Atlas state rather than Pi settings so multiple named presets can coexist without overwriting `~/.pi/agent/settings.json` or a project's `.pi/settings.json`. The existing Profiles feature remains separate.

## Profiles

Profiles are Atlas-owned workflow presets applied to Compass. Each profile can select its own Pi provider and model, enable or disable Pi web tools, and define allowlists and blocklists for Pi MCP servers and skills. The selected model is carried with each request, so separate terminal tabs can use different profiles without racing through one global model selection.

Web access is profile-specific, but search-backend credentials and fallback order remain in Pi Search Hub's global `search.json`; the extension does not expose a safe per-session backend selector. MCP and skill filters are Pi startup options, so they apply when a new Compass conversation starts. Existing Pi sessions keep the capability policy with which they were launched. A blocklist takes precedence over an allowlist.

The retained file, shell, and approval controls describe Atlas's legacy terminal permission policy. Pi's RPC mode does not currently expose an equivalent per-tool approval-policy API, so Atlas does not claim that those legacy approval choices constrain Pi's built-in tools. The Pi-native web, MCP, and skill capability controls are enforced through Pi launch options and extension configuration without modifying Pi.

## Packages, extensions, skills, and themes

The Packages & Marketplace page reads the current catalogue from [pi.dev/packages](https://pi.dev/packages) and delegates installation to Pi. Packages may contribute extensions, skills, prompt templates, themes, or commands. Atlas displays those contributions; it does not maintain a second package registry.

The Knowledge → Skills view presents skills discovered from Pi. Atlas does not ship the old Zap/Warp agent skills as Compass defaults.

## Web search and MCP

Web search is optional. Atlas recommends [`pi-search-hub`](https://pi.dev/packages/pi-search-hub), while allowing users to choose another Pi-compatible search package or provider.

MCP support is also extension-driven rather than inherited from Atlas's third-party CLI-agent settings. Atlas recommends [`pi-mcp-adapter`](https://pi.dev/packages/pi-mcp-adapter), and users may install another compatible package without an Atlas-specific allowlist. When the adapter is detected, the Compass MCP page can add, list, and remove stdio or HTTP servers in Pi's global `mcp.json`. Project `.mcp.json` files remain workspace-owned and are loaded directly by the adapter.

The separate Third Party CLI Agents page remains available for terminal-oriented agent integrations. Those sessions do not use Compass's rich Pi conversation interface.

## Sessions and workspaces

Pi sessions remain in Pi's normal session storage, including sessions created from another terminal. Compass records the Pi session file and working directory associated with an Atlas conversation so a restored Atlas workspace can reattach to the same Pi session and reopen it in the correct directory.

Atlas owns tab and workspace layout restoration. Pi owns conversation history, compaction state, and agent session contents.

The Sessions page also shows live Compass sessions. Its status cards read Pi's current context usage, compaction state, steering and follow-up queues, active tree leaf, and available fork points. **Refresh tree** asks the running Pi process for fresh session state; **Fork here** sends the selected Pi entry ID back through JSON-RPC. Atlas does not reconstruct or rewrite the JSONL tree.

Prompts queued while Pi is generating are sent through Pi's native `follow_up` queue. Queue changes shown by Atlas come from Pi's `queue_update` events rather than a second Atlas-owned prompt queue.

## Slash commands and extension UI

Pi's `get_commands` response contains extension commands, prompt templates, and skills. Compass merges that live response with only the built-ins it can reproduce faithfully through JSON-RPC or a native desktop view: `/model`, `/export`, `/import`, `/copy`, `/name`, `/session`, `/fork`, `/clone`, `/new`, `/compact`, and `/resume`.

Pi deliberately omits its interactive TUI commands from `get_commands`, and sending their slash text through `prompt` does not execute them. Compass therefore does not advertise `/settings`, `/scoped-models`, `/share`, `/changelog`, `/hotkeys`, `/tree`, `/trust`, `/login`, `/logout`, `/reload`, or `/quit` as supported Pi commands. If one is typed manually, Compass reports that it requires Pi's interactive terminal instead of sending it to the model or approximating it with a different Atlas action. In particular, `/new` uses Pi's native `new_session` RPC operation and `/quit` never quits Atlas.

Extension, skill, and prompt-template commands returned by `get_commands` continue to be interpreted by Pi. Atlas does not maintain a second inventory for package-contributed commands.

Pi extension UI requests are bridged into Atlas where the RPC protocol provides a portable representation. Notifications become Atlas toasts, confirmations and selections use native dialogs, and `set_editor_text` updates the rich input. Free-text `input` and `editor` dialogs are currently cancelled explicitly because Atlas does not yet have a compatible extension text-dialog surface; cancelling prevents the extension from waiting indefinitely. Pi's RPC mode itself does not support custom TUI component factories, headers, footers, or raw terminal input.

Atlas never synthesizes a continuation prompt for Pi. Pi's RPC API does not expose a prompt-free manual resume command, so a legacy retry request now reports that limitation and waits for a direct user follow-up instead of inserting Atlas-authored text.

## Context-window usage

The circular Context Usage indicator is connected to Pi's `get_session_stats` RPC response. Compass uses Pi's current `contextUsage.percent`, the same session estimate Pi uses for its own footer and compaction decisions.

Immediately after compaction, Pi may report the current percentage as unknown until another assistant response supplies fresh usage data. Atlas displays the indicator in its neutral state during that interval instead of retaining the stale pre-compaction percentage.

## Snippets

Snippets is a global Markdown scratchpad available from the notebook button beside the Tools button. It opens in Atlas's native split editor, supports Markdown source and rendered views, and reuses the editor's selected-text “add as context” behavior.

The document is stored as `snippets.md` in Atlas's application data directory and is shared by every Atlas workspace for the same installation profile. Changes autosave after a short debounce. Snippets does not live in the active repository and Atlas does not send or log its contents unless the user explicitly adds selected text to agent context.

Typical locations for the OSS build are:

| Platform | Atlas data directory |
| --- | --- |
| macOS | `~/.atlas/` |
| Linux | `${XDG_DATA_HOME:-~/.local/share}/atlas/` |
| Windows | `%APPDATA%\atlas\Atlas\data\` |

Development and named data-profile builds use their own corresponding application data directory.

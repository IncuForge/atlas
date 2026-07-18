# Using Compass with Pi

Compass is Atlas's graphical agent workspace for the independently installed [Pi coding agent](https://pi.dev). Atlas owns the terminal, panes, rich conversation interface, and settings presentation. Pi owns the agent loop and agent data.

## Runtime boundary

Atlas launches Pi as an external process in JSON-RPC mode and communicates through Pi's documented protocol. The normal Atlas build uses this Pi-backed path for Compass conversations; a Pi launch or RPC error is shown as an error instead of silently switching the conversation to the legacy Zap agent.

Atlas does not modify the Pi repository, package source, or installed extensions. It also does not inject an Atlas, Compass, Zap, Oz, or Warp system prompt. User prompts are sent to Pi directly, after which Pi applies its own standard configuration and installed extensions.

This separation means Pi can be upgraded without rebuilding Atlas.

## Readiness and diagnostics

The Providers page checks the local `pi` executable at startup and reports its detected version and compatibility. If Pi is not on `PATH`, set `ATLAS_PI_BINARY` to its executable. A failed provider-catalog load remains visible rather than continuously retrying; use **Retry** when Pi has been installed, upgraded, or reconfigured. **Copy diagnostics** copies only the local Pi version/path and catalog error so it can be included in a bug report.

Atlas puts a deadline on Pi version, provider-catalogue, and command-inventory checks so a broken extension cannot leave the settings interface loading indefinitely. The provider catalogue uses a file URL when reading Pi's installed built-in models, including on Windows; if a nonstandard Pi installation does not expose that catalogue, Atlas keeps configured RPC models visible and reports that the list is incomplete.

## Providers and models

The Providers page reads the provider and model catalogue exposed by the installed Pi agent. It can present providers before they are configured, save API credentials and optional endpoint overrides through Pi's configuration, check connectivity, and select the active model.

Not every provider uses an API key. OAuth and subscription-backed providers must use the authentication flow supported by Pi and the upstream service. Atlas should not present a subscription login as if it were a conventional metered API credential.

Pi remains the source of truth. Provider or model changes made through Pi outside Atlas become visible to Compass when its state is refreshed or a new session is started.

Compass serializes the selected provider, model, and thinking level immediately before each prompt, so an existing conversation can switch models without being recreated. Pi rejection is surfaced as a conversation error instead of silently sending the prompt to the previous model.

Thinking choices come from Pi's model metadata. Models with provider-specific levels expose only those levels; LM Studio reasoning models use an **Off/On** control, with **On** mapped to Pi's `high` level. Models that do not advertise reasoning show no thinking control.

## Packages, extensions, skills, and themes

The Packages & Marketplace page reads the current catalogue from [pi.dev/packages](https://pi.dev/packages) and delegates installation to Pi. Packages may contribute extensions, skills, prompt templates, themes, or commands. Atlas displays those contributions; it does not maintain a second package registry.

The Knowledge → Skills view presents skills discovered from Pi. Atlas does not ship the old Zap/Warp agent skills as Compass defaults.

## Web search and MCP

Web search is optional. Atlas recommends [`pi-search-hub`](https://pi.dev/packages/pi-search-hub), while allowing users to choose another Pi-compatible search package or provider.

MCP support is also extension-driven rather than inherited from Atlas's third-party CLI-agent settings. Atlas recommends [`pi-mcp-adapter`](https://pi.dev/packages/pi-mcp-adapter), and users may install another compatible package without an Atlas-specific allowlist. The Compass MCP page is meaningful only when Pi has an MCP-capable package installed.

The separate Third Party CLI Agents page remains available for terminal-oriented agent integrations. Those sessions do not use Compass's rich Pi conversation interface.

## Sessions and workspaces

Pi sessions remain in Pi's normal session storage, including sessions created from another terminal. Compass records the Pi session file and working directory associated with an Atlas conversation so a restored Atlas workspace can reattach to the same Pi session and reopen it in the correct directory.

Atlas owns tab and workspace layout restoration. Pi owns conversation history, compaction state, and agent session contents.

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

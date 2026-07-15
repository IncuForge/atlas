# Migrating terminal settings to Atlas

Atlas is forked from [Zap](https://github.com/zerx-lab/zap), which is based on [Warp](https://github.com/warpdotdev/Warp). Some text-based terminal settings can be brought into Atlas, but agent state must follow a different rule: Compass uses Pi, so Pi-owned configuration should remain in Pi's normal storage.

## Before migrating

Quit Atlas and the source terminal before copying files. Back up both locations, copy individual files instead of an entire application directory, and never delete the source until Atlas has started successfully with the copied settings.

Do not copy these items:

- SQLite databases, WAL files, caches, logs, crash reports, or update state.
- Account, authentication, Keychain, DPAPI, or libsecret data.
- Private Warp cloud state or machine-bound identifiers.
- Legacy Zap/Warp agent profiles, bundled skills, or MCP state as Compass configuration.

Atlas does not modify the source installation during migration.

## Atlas paths

The Atlas OSS build uses these primary locations:

| Category | macOS | Linux | Windows |
| --- | --- | --- | --- |
| Config | `~/.atlas/` | `${XDG_CONFIG_HOME:-~/.config}/atlas/` | `%LOCALAPPDATA%\atlas\Atlas\config\` |
| Data | `~/.atlas/` | `${XDG_DATA_HOME:-~/.local/share}/atlas/` | `%APPDATA%\atlas\Atlas\data\` |
| Home configuration | `~/.atlas/` | `~/.atlas/` | `%USERPROFILE%\.atlas\` |

Development, local, integration, and named data-profile builds intentionally use separate directories.

## Settings that can usually be copied

The safest candidates are human-readable files whose contents you can review:

| File or directory | Destination category | Notes |
| --- | --- | --- |
| `settings.toml` | Config | Review entries that refer to Warp/Zap accounts, cloud services, or removed agent features. |
| `keybindings.yaml` | Config | Remove bindings for actions that Atlas no longer exposes. |
| Custom themes | Data | Copy only user-authored theme files. |
| Workflows | Data | Review commands and absolute paths before running them. |
| Launch configurations | Data | Review shells, directories, and environment variables. |
| Tab configurations | Data | Review referenced workflows and local paths. |

The source locations vary by product and platform. Common macOS locations are `~/.zap/`, `~/.openwarp/`, and `~/.warp/`; Linux and Windows builds generally follow their platform's config and data conventions.

Do not overwrite an existing Atlas file automatically. Compare and merge settings where possible.

## Pi providers, packages, skills, and sessions

Compass treats the installed Pi agent as the source of truth. If the same Pi installation is already used in another terminal, there is normally nothing to copy: Atlas reads Pi's providers, authentication status, models, packages, extensions, skills, and sessions from Pi.

Do not move legacy Zap/Warp `.mcp.json` or bundled skill directories into Atlas expecting Compass to use them. Install MCP, web search, skills, and other capabilities as Pi packages instead. Atlas recommends `pi-mcp-adapter` for MCP and `pi-search-hub` for web search, but neither package is mandatory.

Pi sessions created outside Atlas remain in Pi's session storage. When a session is resumed through Compass, Atlas records the Pi session file and working directory needed to reconnect the restored workspace.

## Verify the migration

After starting Atlas:

1. Confirm the intended theme, keybindings, workflows, and launch configurations appear.
2. Open Compass and verify that its provider and model list matches Pi.
3. Check Packages & Marketplace, Skills, Web Search, and MCP independently; these come from Pi rather than the copied terminal settings.
4. Open Snippets once and confirm Atlas creates the global `snippets.md` file in its own data directory.
5. Keep the backup until Atlas has been used through at least one complete restart and workspace restore.

If Atlas fails after a copied setting is introduced, remove that copied item and let Atlas recreate its default before merging the setting manually.

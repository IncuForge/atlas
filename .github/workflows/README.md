# Atlas automation

Atlas uses two GitHub Actions workflows:

- `build.yml` checks the Atlas OSS build on macOS, Windows, and Linux for pushes and pull requests.
- `atlas_release.yml` builds unsigned installers and CLI archives for all three platforms when a `v*` tag is pushed. It publishes the GitHub release only after the required platform jobs succeed.

The release workflow reads the OSS display name from `release_configurations.json` and uses the root `CHANGELOG.md` as the concise release description. Atlas does not include or deploy a website from this repository.

## Release configuration

`release_configurations.json` retains the upstream channel shape because the shared `get_channel_config` action consumes it. Atlas currently ships only the `oss` channel. The fields relevant to Atlas are:

- `channel`: channel identifier; currently `oss`.
- `is_prerelease`: whether GitHub marks the release as a prerelease.
- `release_base_name`: display name prepended to the version tag.

The remaining empty fields preserve compatibility with the shared action and can be removed later if that action is simplified.

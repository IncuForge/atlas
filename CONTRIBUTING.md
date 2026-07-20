# Contributing to Atlas

Thank you for helping improve Atlas. Atlas is maintained by a very small team, so contributions that move the project forward without compromising its local-first, privacy-conscious design are especially valuable.

## Before you contribute

Please keep these expectations in mind:

- Atlas releases updates when they are ready and when maintainers have time to review, test, and package them. There is no fixed release cadence or guaranteed response time.
- The team is also exploring other projects and technical areas. Issues and pull requests may take time to review, even when they are useful and well prepared.
- Opening an issue or pull request does not guarantee that a change will be accepted or shipped.
- Contributions should align with Atlas's direction. A focused change that fits the project is easier to review and maintain than a broad rewrite.
- Please be patient and kind. We are doing our best to build Atlas sustainably, and community help is sincerely appreciated.

## Project direction

Atlas is a local-first terminal and agentic workspace. Compass is its graphical interface for the independently installed [Pi](https://pi.dev) coding agent.

Good contributions generally support one or more of these goals:

- Improve the terminal, workspace, or cross-platform desktop experience.
- Improve Compass's presentation of Pi providers, models, sessions, packages, extensions, skills, and commands.
- Strengthen reliability, performance, accessibility, privacy, or platform compatibility.
- Remove unused inherited behavior, branding, telemetry, or agent integrations that Atlas no longer supports.
- Improve documentation, testing, onboarding, or contributor experience.

Please preserve the following boundaries:

- Do not modify, vendor, or fork Pi source code. Atlas integrates with Pi through its public CLI, JSON-RPC, configuration, session, and package interfaces.
- Do not inject Atlas, Compass, Warp, Zap, or Oz system prompts into Pi.
- Do not add telemetry, analytics, crash uploads, or background reporting.
- Do not introduce an Atlas-operated model gateway, account requirement, or proprietary agent lock-in.
- Keep user-facing text and project documentation in English unless a maintainer who understands another language can confidently author and review it.

See [README.md](README.md), [AGENTS.md](AGENTS.md), and [Using Compass with Pi](docs/compass.md) for more context.

## Issues

Search [existing issues](https://github.com/IncuForge/atlas/issues) before opening a new one.

### Bug reports

Include:

- A clear summary of the problem.
- Steps to reproduce it.
- Expected and actual behavior.
- Atlas version, operating system, and architecture.
- Relevant logs, screenshots, or screen recordings with secrets removed.
- Whether the behavior occurs in a local debug build, a packaged release, or both.
- For Compass issues, the Pi version and provider type when relevant. Never post API keys or credentials.

Security vulnerabilities must follow [SECURITY.md](SECURITY.md) and should not be reported in a public issue.

### Feature requests

Describe the user problem first, then the proposed behavior. Explain how it fits Atlas's local-first terminal and Pi integration. Mockups and examples are welcome when the request affects the interface.

For a substantial feature, please wait for maintainer feedback before investing in a large implementation. This reduces the chance of building something the project cannot adopt or maintain.

## Pull requests

1. Start from the current `main` branch.
2. Keep the pull request focused on one logical change.
3. Link the relevant issue, or explain the problem directly when the change is small.
4. Add or update the smallest useful tests and documentation.
5. Run the relevant validation commands.
6. Explain what changed, why it changed, and any platform behavior you could not verify.

Maintainers may ask for a change to be narrowed, redesigned, or split before it can be merged. Reviews and merges happen as team availability permits. Please do not repeatedly ping maintainers for status; a concise follow-up after a reasonable interval is welcome.

Contributions made with a coding agent are welcome, but the contributor remains responsible for understanding, testing, and explaining the submitted change. Do not include generated changes that you have not reviewed.

## Development setup

Atlas uses an external Pi installation; it does not bundle Pi. Install Pi separately using its official instructions before testing Compass.

From the repository root:

```bash
./script/bootstrap
cargo run -p warp --bin atlas
```

Large Rust builds can consume substantial disk space. The repository's recommended validation command disables incremental compilation:

```bash
CARGO_INCREMENTAL=0 cargo check -p warp --bin atlas
```

Run formatting and focused tests appropriate to your change. Before opening a pull request, also run:

```bash
cargo fmt --all -- --check
git diff --check
```

Broader test suites are valuable when the scope warrants them, but a focused test that covers the changed behavior is preferable to unrelated test churn.

## Code and documentation style

- Follow [AGENTS.md](AGENTS.md), including the Pi integration and privacy boundaries.
- Reuse existing components and patterns before adding abstractions or dependencies.
- Preserve unrelated work in the repository.
- Keep platform-specific behavior behind the appropriate platform boundary.
- Use `Atlas` for the application and `Compass` for its Pi-powered agent workspace.
- Do not present inherited Warp or Zap services as Atlas features.
- Write commit messages that explain both what changed and why.

## Upstream acknowledgement

Atlas stands on substantial work by the communities behind:

- [Warp Terminal](https://github.com/warpdotdev/Warp), which provides the original terminal architecture and desktop workspace foundation.
- [Zap Terminal](https://github.com/zerx-lab/zap), the local-first fork on which Atlas is based.
- [Pi](https://pi.dev), the independent coding-agent runtime used by Compass.
- The maintainers and authors of packages in the [Pi ecosystem](https://pi.dev/packages).

We preserve and appreciate those credits, but Atlas has its own contribution process. Contributors are not expected to use upstream Warp, Zap, or Oz workflows when working on this repository.

## Code of conduct

Atlas follows the [Contributor Covenant](https://www.contributor-covenant.org/) v2.1. See [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) for the full policy.

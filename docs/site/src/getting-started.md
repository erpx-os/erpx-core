# Getting Started

> **Status: Developer workspace available. End-user product walkthroughs planned.** The shared Linux development workspace described below exists today. Step-by-step guides for each finished product journey will be added as those products complete their release review.

## For developers

You need a Git checkout and a running Docker engine with Compose. No operator database, production credentials, or native Rust installation is required to start.

1. Go to the repository root in your checkout.
2. Start the shared Foundation workspace once, and reuse it for every change:

```sh
export ERPX_FOUNDATION_KEY="erpx-$(pwd -P | cksum | cut -d' ' -f1)-$(uname -m)"
foundation_compose() {
  docker compose -f .devcontainer/foundation/compose.yaml "$@"
}
foundation_compose config --quiet
foundation_compose up -d --no-recreate --pull never workspace
foundation_compose exec -T workspace sh -ec 'test "$PWD" = /workspace/erpx && test -f Cargo.toml && rustc -V'
```

On WSL 2, run every step inside the distro with the checkout in the WSL filesystem. On macOS, use Docker Desktop or Colima with your own local engine. Never redirect another project's Docker daemon, and never start a second workspace for the same checkout.

3. Run focused checks inside the workspace for the crate or app you changed. Defer broad suites until the final release gate.

For the full manual, including cache volumes, tool layers, and host exceptions, see `.devcontainer/foundation/README.md` in this repository. To try a fictional workflow instead of the full platform, see the separate Service Count quickstart at `docs/start-here.md`.

## For future users

> **Status: Planned.** A guided first-run experience, covering the first administrator account, company and branch setup, and a role-based start page, is part of the shared-base work. Until it is delivered and verified, use the development setup above with fictional data only.

When the first-run guide lands, this page will walk through, in order:

1. Creating the first administrator.
2. Signing in as a branch or organization account.
3. Choosing a start page from the choices your role allows.

Until then, do not treat screenshots or examples elsewhere in this repository as a supported sign-in path.

## Where to go next

- [Installation](installation.md) distinguishes the developer workspace from product installation.
- [Development](development.md) explains owner boundaries, focused changes, and checks.
- [User Guide](user-guide.md) tracks the planned end-user guides.

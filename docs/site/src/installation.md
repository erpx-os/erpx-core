# Installation

> **Status: Developer workspace available. Product installers planned.** You can install the development workspace today. Installable product packages, signed independent installation, and upgrade rehearsals are planned and have no public release yet. See [Release Notes](release-notes.md).

## Developer workspace

This is the supported way to work in the source today. It provisions nothing by itself: starting it migrates no database, seeds no data, and starts no service.

Prerequisites:

- A Git checkout of this repository.
- A running Docker engine with Compose on your own machine.
- Enough disk space for the shared container image and its cargo caches.

Steps:

1. From the repository root, create your checkout key and confirm the workspace definition parses:

```sh
export ERPX_FOUNDATION_KEY="erpx-$(pwd -P | cksum | cut -d' ' -f1)-$(uname -m)"
docker compose -f .devcontainer/foundation/compose.yaml config --quiet
```

2. Build the image only if your engine does not have it yet, then start the single shared workspace:

```sh
docker image inspect erpx-foundation-rust1.99.1:local >/dev/null 2>&1 || docker compose -f .devcontainer/foundation/compose.yaml build workspace
docker compose -f .devcontainer/foundation/compose.yaml up -d --no-recreate --pull never workspace
```

3. Verify the mount and toolchain, then work inside the container:

```sh
docker compose -f .devcontainer/foundation/compose.yaml exec -T workspace sh -ec 'test "$PWD" = /workspace/erpx && test -f Cargo.toml && rustc -V'
docker compose -f .devcontainer/foundation/compose.yaml exec workspace sh
```

The workspace provides the pinned Rust toolchain, Node.js 26.11.1, Bun 1.4.3, Python 3 with pip and venv, the WebAssembly target, and the Dioxus CLI. Specialist tools are added as shared layers only for tasks that need them. See [Development](development.md).

Notes:

- Keep one workspace per checkout. Only the workspace owner stops it, after all users finish.
- Keep caches in the named volumes. Stopping the workspace preserves them.
- Use macOS only for tasks that genuinely require Apple frameworks or native interaction, with separate build output.

## Product installation

> **Status: Planned.** There is no community production release yet, and no published stable support window. Installed private services do not imply support for every historical snapshot.

Planned installation forms, each to be documented with exact steps before release:

- Standalone install for one company, on macOS Local, Server, or LAN sharing modes.
- Independent product installation without rebuilding Core, so a product can be added after install.
- Upgrade across one supported step back (N and N-1) with restore and data verification rehearsed before any release claim.

Do not use operator deployment material in this repository as an installation guide. It describes a private installation, not a public one. When installers ship, this page will gain exact commands, system requirements, and rollback steps, and each step will be verified from a fresh clone with fictional data.

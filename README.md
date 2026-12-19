# Murmur

A desktop chat app for communities, with a Rust backend, a Tauri client and opt-in AI features that run beside the chat instead of inside it.

**Status:** project skeleton. The services start and the app opens, but there are no chat features yet.

## Run it

You need:

- [Rust](https://rustup.rs). The right version installs itself on first use.
- [Node.js 24](https://nodejs.org) and [pnpm 12](https://pnpm.io/installation)
- [Docker Desktop](https://www.docker.com/products/docker-desktop/)
- [just](https://just.systems)
- The [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your system. On Windows, that is Visual Studio's "Desktop development with C++" workload.

```sh
git clone https://github.com/VoidLabs-org/Murmur.git
cd Murmur
just setup   # install JavaScript packages
just up      # start Postgres, Redis and Floci
just dev     # run the API, the gateway and the desktop app
```

The first `just dev` compiles everything, so it takes several minutes. A window opens and reports that the API is running.

To change addresses or log levels, copy `.env.example` to `.env`. If you move the API, change `API_ADDR` and `VITE_API_URL` together. A release build also needs the new address in `connect-src` in `tauri.conf.json`, and fails with a reminder if it is missing.

## Commands

| Command                 | What it does                                                                                                     |
| ----------------------- | ---------------------------------------------------------------------------------------------------------------- |
| `just dev`              | Run the API, gateway and desktop app                                                                             |
| `just up` / `just down` | Start or stop the local services                                                                                 |
| `just gen-types`        | Regenerate the TypeScript types after changing `crates/protocol`                                                 |
| `just fmt`              | Format everything                                                                                                |
| `just check`            | Run what CI runs, except the Windows app build. Needs [cargo-deny](https://embarkstudios.github.io/cargo-deny/). |

## Claude Code

`.claude/settings.json` turns on three plugins for this repo: Matt Pocock's skills, and code intelligence for Rust and TypeScript. Claude Code offers to install them when you trust the folder. The TypeScript one also needs `npm install -g typescript-language-server typescript@6`.

## Layout

| Path                                | Contents                                                     |
| ----------------------------------- | ------------------------------------------------------------ |
| `crates/api`, `gateway`, `worker`   | The three backend programs                                   |
| `crates/protocol`                   | REST and WebSocket types, the source of truth for both sides |
| `crates/common`, `db`, `auth`, `ai` | Shared libraries                                             |
| `crates/loadtest`                   | Benchmark scenarios                                          |
| `apps/desktop`                      | The Tauri app                                                |
| `packages/protocol-ts`              | TypeScript generated from `crates/protocol`. Do not edit it. |

## Docs

- [Project plan](docs/plan.md): scope, architecture, API, data model and milestones
- [Design](docs/design.md): screens and design tokens
- [Decisions](docs/adr/): why we chose what we chose
- [Glossary](GLOSSARY.md): the words we use

## Licence

[MIT](LICENSE)

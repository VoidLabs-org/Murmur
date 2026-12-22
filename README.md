# Murmur

A desktop chat app for communities, with a Rust backend, a Tauri client and opt-in AI features that run beside the chat instead of inside it.

**Status:** project skeleton. The services start and the app opens, but there are no chat features yet.

## Run it

### 1. Check what you have

Run these in a terminal. A line that gives an error is a tool you still need:

```sh
git --version
rustup --version
node --version     # 24 or newer
pnpm --version     # 12
docker --version
just --version
```

This does not check the C++ build tools, which Windows also needs. They are covered in the next step.

### 2. Install what is missing

| Tool                                                                                   | What it is for                                                                 |
| -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| [Git](https://git-scm.com)                                                             | Getting the code                                                               |
| [Rust](https://rustup.rs)                                                              | The backend and the app's native side. The right version installs on first use |
| C++ build tools                                                                        | Rust needs them to build on Windows                                            |
| [Node.js 24](https://nodejs.org) or newer, and [pnpm 12](https://pnpm.io/installation) | The app's interface                                                            |
| [Docker Desktop](https://www.docker.com/products/docker-desktop/)                      | Runs Postgres, Redis and Floci, so you do not install them yourself            |
| [just](https://just.systems)                                                           | Runs the project's commands                                                    |

On Windows, paste only the lines you need into PowerShell:

```powershell
winget install --no-upgrade -e --id Git.Git
winget install --no-upgrade -e --id Rustlang.Rustup
winget install --no-upgrade -e --id OpenJS.NodeJS.24
winget install --no-upgrade -e --id pnpm.pnpm
winget install --no-upgrade -e --id Docker.DockerDesktop
winget install --no-upgrade -e --id Casey.Just
winget install --no-upgrade -e --id Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

`--no-upgrade` leaves a tool alone if winget finds it already installed. The last line is the C++ build tools, a download of several GB. If you already have Visual Studio, skip it: open Visual Studio Installer, choose **Modify** and tick **Desktop development with C++**.

Then restart the computer if an installer asks, open Docker Desktop once and wait until it says it is running, and open a new terminal.

On macOS or Linux, use the links above and follow the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) in place of the C++ build tools.

### 3. Start Murmur

```sh
git clone https://github.com/VoidLabs-org/Murmur.git
cd Murmur
just setup   # install JavaScript packages
just up      # start Postgres, Redis and Floci
just dev     # run the API, the gateway and the desktop app
```

The first `just dev` compiles everything, so it takes several minutes. A window opens and reports that the API is running.

### Run a second copy

Only one copy of Murmur runs at a time: opening it again brings the open window forward. To chat with yourself while developing, start a second copy with its own sign-in while `just dev` runs:

```powershell
$env:MURMUR_PROFILE = "second"; cargo run -p murmur-desktop
```

On macOS or Linux, run `MURMUR_PROFILE=second cargo run -p murmur-desktop`. Any name made of letters, digits and dashes works, and each name keeps its own saved sign-in and settings. Release builds ignore `MURMUR_PROFILE`. Development builds never read the release app's saved sign-in: they keep theirs under a name of their own.

To change addresses or log levels, copy `.env.example` to `.env`. If you move the API, change `API_ADDR` and `VITE_API_URL` together, and for the gateway `GATEWAY_ADDR` and `VITE_GATEWAY_URL`. A release build also needs the new address in `connect-src` in `tauri.conf.json`, and fails with a reminder if it is missing.

## Commands

| Command                 | What it does                                                                                                                  |
| ----------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| `just dev`              | Run the API, gateway and desktop app                                                                                          |
| `just up` / `just down` | Start or stop the local services                                                                                              |
| `just gen-types`        | Regenerate the TypeScript types after changing `crates/protocol`                                                              |
| `just prepare`          | Save the metadata of the SQL queries after changing one. Needs sqlx-cli, see below.                                           |
| `just fmt`              | Format everything                                                                                                             |
| `just check`            | Run what CI runs, except the Windows app build. Needs [cargo-deny](https://embarkstudios.github.io/cargo-deny/) and sqlx-cli. |

`just prepare` and `just check` need sqlx-cli:

```sh
cargo install sqlx-cli --version 0.9.1 --locked --no-default-features --features postgres,rustls
```

## Tests

The Rust tests need Postgres and Redis, so run `just up` before `cargo test` or `just check`. Each network test gets its own empty database, so your local data is not touched.

## Formatting

In VS Code, install the extensions it recommends for this folder. Files are then formatted when you save, with the project's settings instead of your own. In any other editor, run `just fmt` before you push. CI fails on code that is not formatted.

## Claude Code

`.claude/settings.json` turns on three plugins for this repo: Matt Pocock's skills, and code intelligence for Rust and TypeScript. Claude Code offers to install them when you trust the folder. The TypeScript one also needs `npm install -g typescript-language-server typescript@6`.

## Layout

| Path                                | Contents                                                     |
| ----------------------------------- | ------------------------------------------------------------ |
| `crates/api`, `gateway`, `worker`   | The three backend programs                                   |
| `crates/protocol`                   | REST and WebSocket types, the source of truth for both sides |
| `crates/common`, `db`, `auth`, `ai` | Shared libraries                                             |
| `crates/loadtest`                   | Benchmark scenarios                                          |
| `crates/tests`                      | Network tests that run the real API and gateway              |
| `migrations`                        | SQL migrations, which the API applies when it starts         |
| `apps/desktop`                      | The Tauri app                                                |
| `packages/protocol-ts`              | TypeScript generated from `crates/protocol`. Do not edit it. |

## Docs

- [Project plan](docs/plan.md): scope, architecture, API, data model and milestones
- [Design](docs/design.md): screens and design tokens
- [Decisions](docs/adr/): why we chose what we chose
- [Glossary](GLOSSARY.md): the words we use

## Licence

[MIT](LICENSE)

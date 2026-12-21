# Murmur

Desktop chat for communities: Axum services, Postgres, Redis, and a Tauri 2 + React client.

- `docs/plan.md`: scope, API, data model, milestones. Read the relevant section before building a feature.
- `docs/design.md`: which design board shows each screen.
- `docs/adr/`: past decisions. Say so when a change contradicts one.
- `GLOSSARY.md`: use these terms in code, issues and docs.

The plan decides behaviour, data and scope. The design decides how things look. A later ADR overrides both. If the plan and the design clash, ask, then record the answer in the doc that was wrong.

## Commands

`just --list` shows all of them.

- `just check` before a commit. It runs what CI runs, except the Windows app build.
- `just gen-types` after any change to `crates/protocol`. Never edit `packages/protocol-ts/src`.
- `just up` starts Postgres (port 5433), Redis and Floci (S3, port 4566).

## Structure

- `protocol` depends on no other workspace crate.
- Logic lives in library crates. `api`, `gateway` and `worker` only wire it together.
- REST errors are `murmur_common::error::ApiError`, so every route returns the same JSON shape.

## Rules no tool checks

**Backend**

- Check permissions on the server for every route and every outgoing gateway event.
- Paginate with `before`, `after` and `limit`, never offsets.
- Never log tokens, passwords or message bodies.
- Publish events only after the database commit. A slow AI worker must never delay chat.
- AI features are off until someone enables them for the server and the channel. A user never gets an answer drawn from a channel they cannot read.

**Client**

- Use the token utilities from `src/styles/index.css` (`bg-chat`, `text-muted`, `rounded-panel`). No raw hex values and no new colours.
- One main component per file. Shared ones go in `src/components/`, and ones for a single feature in its folder, such as `src/auth/`. Small variants that share styles can share a file, like `buttons.tsx`.
- Virtualize every long list: messages, members, search results.
- No blurs, backdrop filters or JavaScript animation.
- Load no remote code, fonts or styles. Widen the CSP or Tauri capabilities only for a feature that needs it.
- Use one WebSocket for all servers.

## Workflow

Skills come from the `mattpocock-skills` plugin.

| When                                   | Use                            |
| -------------------------------------- | ------------------------------ |
| A feature is not pinned down           | `/grill-with-docs`             |
| Turning a milestone into GitHub issues | `/to-spec`, then `/to-tickets` |
| Building one ticket                    | `/implement`                   |
| A hard bug                             | `diagnosing-bugs`              |
| Writing a pull request                 | `pr`                           |
| Ending a session                       | `/handoff`, `/retro`           |

Skip `/implement-spec`: it runs many agents at once. Every pull request needs green CI and one review.

## Agent skills

### Issue tracker

Issues and specs live in GitHub Issues, through the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

The five default labels: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: one `GLOSSARY.md` and `docs/adr/` at the root. See `docs/agents/domain.md`.

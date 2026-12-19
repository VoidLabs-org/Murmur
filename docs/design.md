# Design

The final direction is **G, Obsidian and Electric Blue**: [open the design](https://claude.ai/artifact/Y9GxaapqgSTCZcnK7x8MWT) (the team needs access to view it). Boards A to K at the top are earlier studies. Build from the boards below; each has a `-dark` and a `-light` version.

| Board              | Screen                             |
| ------------------ | ---------------------------------- |
| `s01-login`        | Login                              |
| `s02-register`     | Register                           |
| `s03-restore`      | Session restore                    |
| `s04-main`         | Main layout                        |
| `s05-dm`           | Direct messages                    |
| `s06-search`       | Search overlay                     |
| `s07-catchup`      | Catch-up panel                     |
| `s08-srv-channels` | Server settings: channels and AI   |
| `s09-srv-roles`    | Server settings: roles and invites |
| `s10-usr-profile`  | User settings: profile             |
| `s11-usr-notif`    | User settings: notifications       |
| `s12-st-loading`   | State: loading                     |
| `s13-st-empty`     | State: empty channel               |
| `s14-st-problems`  | State: problems                    |
| `s15-components`   | Components                         |
| `s16-tokens`       | Tokens                             |

## Tokens

The values live in [`tokens.css`](../apps/desktop/src/styles/tokens.css), copied from `s16-tokens`. [`index.css`](../apps/desktop/src/styles/index.css) turns them into Tailwind utilities and removes Tailwind's own palette, so a colour outside the design does not compile to anything.

Dark is the default theme. Both themes use the same token names.

## Differences from the design file

- Inter is bundled with the app. The design file loads it from Google Fonts, which the app's security policy blocks.

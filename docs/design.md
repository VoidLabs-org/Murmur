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

## Logo

The logo is **Bars**. `Logo-variations` shows its lockups, colours and app icons; `Logo-directions` holds the options we did not pick. Where a screen board draws the bars slightly shorter, follow `Logo-variations`.

- Keep one bar width of clear space around the mark.
- The mark is at least 16px, and the mark with the name at least 80px wide.
- The app icon is the obsidian version. After changing [`icon.svg`](../apps/desktop/public/icon.svg), run `pnpm tauri icon public/icon.svg` in `apps/desktop` and keep only the files listed in `tauri.conf.json`.

## Tokens

The values live in [`tokens.css`](../apps/desktop/src/styles/tokens.css), copied from `s16-tokens`. [`index.css`](../apps/desktop/src/styles/index.css) turns them into Tailwind utilities and removes Tailwind's own palette, so a colour outside the design does not compile to anything.

Dark is the default theme. Both themes use the same token names.

## Differences from the design file

- The register screen needs a **username** field, which `s02-register` does not draw. The display name field stays, and login is still by email.
- The register screen has no "I agree to the Terms and the Privacy Policy" checkbox, because neither document exists.
- The login screen leaves out the "Forgot password?" link until password reset exists.
- Inter is bundled with the app. The design file loads it from Google Fonts, which the app's security policy blocks.

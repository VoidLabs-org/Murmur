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
- The login screen has no "Forgot password?" link. Password reset needs email, which is not in v1.
- The restore screen lists only the steps the app takes so far: checking the saved sign-in and loading the account. "Loaded your servers", "Reconnecting" and "Catching up" from `s03-restore` join once the app does them. While the server cannot be reached, it says so under the steps and keeps trying.
- A control appears only once its feature works. Until then, leave it out: no disabled buttons and no "coming soon" labels.
- The sidebar shows one flat list under a "Channels" heading until categories exist. `s04-main` groups channels under Info, Craft and Events.
- The member list has no "Organizers" group until roles exist, only Online and Offline.
- Profiles have no custom status text, and user settings have no message density option.
- Avatars show initials until photo uploads exist.
- Avatars use the accent colours, because the pastel backgrounds in `s04-main` are not tokens.
- The top of the server rail shows the logo, not a button, until direct messages exist.
- Until presence exists, the user bar says whether the app is connected, in place of "Online". The member list and the user bar's presence are built but stay switched off until the API and gateway serve presence ([#42](https://github.com/VoidLabs-org/Murmur/issues/42)). `VITE_PRESENCE=on` shows them for development.
- User settings show only "Profile and appearance" until notifications exist. Log out sits in their sidebar, as in `s10-usr-profile`.
- In user settings, a theme takes effect as soon as it is chosen and stays chosen on Cancel. "Save changes" saves the display name; Cancel, the close button and Escape leave without saving it.
- The theme previews in user settings are drawn with each theme's tokens, not the colours in `s10-usr-profile`.
- Invites are codes that people paste, not `murmur.app` links, until a link can open the app.
- No board draws "Add a server". It opens a dialog in the style of the `s15-components` modal, with a segmented control to create a server or join with a code. A person without servers gets the same two choices in the message area.
- Until server settings exist, the owner makes invites in an "Invite people" dialog, opened from a button beside the server's name. It holds the invite card from `s09-srv-roles`: the code with Copy, then Expires and Max uses. The list of active invites and Revoke wait for the Community features milestone.
- Messages written offline wait as "Sending…" and go out by themselves. "Not sent", with Retry and Delete, shows only if the server rejects a message or it has waited 5 minutes. `s14-st-problems` shows both behaviours for an offline message.
- Inter is bundled with the app. The design file loads it from Google Fonts, which the app's security policy blocks.

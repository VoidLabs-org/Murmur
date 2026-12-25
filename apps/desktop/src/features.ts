/**
 * Presence and the member list wait for the API's member route and the gateway's presence (#42).
 * Until then they stay out of the app, as design.md asks of controls that do not work yet. Set
 * `VITE_PRESENCE=on` to try them; delete this switch once the backend has them.
 */
export function presenceEnabled(): boolean {
  return import.meta.env.VITE_PRESENCE === "on";
}

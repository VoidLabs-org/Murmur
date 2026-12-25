import type { Presence } from "@murmur/protocol";

// The dot's ring takes the colour of the panel behind it, as in `s04-main`. Offline is a hollow
// ring, so it is filled with that colour too.
const SURFACES = {
  sidebar: { ring: "ring-sidebar", hollow: "bg-sidebar" },
  rail: { ring: "ring-rail", hollow: "bg-rail" },
} as const;

export type PresenceSurface = keyof typeof SURFACES;

/** Online, idle or offline, at the bottom right of an avatar. Say it in text beside it too. */
export function PresenceDot({
  presence,
  surface,
}: {
  presence: Presence;
  surface: PresenceSurface;
}) {
  const { ring, hollow } = SURFACES[surface];
  const fill =
    presence === "online"
      ? "bg-online"
      : presence === "idle"
        ? "bg-idle"
        : `${hollow} border-muted border-2`;
  return (
    <span
      aria-hidden="true"
      className={`absolute -right-0.75 -bottom-0.75 size-3 rounded-full ring-3 ${ring} ${fill}`}
    />
  );
}

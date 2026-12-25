import type { Presence } from "@murmur/protocol";

import type { PresenceSurface } from "./PresenceDot";
import { PresenceDot } from "./PresenceDot";

/** The first letters of up to two words, as avatars and server tiles show them. */
export function initials(name: string): string {
  return name
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((word) => Array.from(word)[0] ?? "")
    .join("")
    .toUpperCase();
}

const AVATAR_SIZES = {
  md: "text-label size-8",
  // The profile card in `s10-usr-profile`.
  lg: "text-avatar size-22",
} as const;

/**
 * A person's initials in a circle, until photo uploads exist. With `presence`, a dot shows it;
 * `surface` is the panel behind the avatar, which the dot's ring matches.
 */
export function Avatar({
  name,
  size = "md",
  presence,
  surface = "sidebar",
}: {
  name: string;
  size?: keyof typeof AVATAR_SIZES;
  presence?: Presence;
  surface?: PresenceSurface;
}) {
  return (
    <span
      aria-hidden="true"
      className={`bg-accent-soft text-accent relative grid flex-none place-items-center rounded-full font-semibold ${AVATAR_SIZES[size]}`}
    >
      {initials(name)}
      {presence && <PresenceDot presence={presence} surface={surface} />}
    </span>
  );
}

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

/** A person's initials in a circle, until photo uploads exist. */
export function Avatar({ name, size = "md" }: { name: string; size?: keyof typeof AVATAR_SIZES }) {
  return (
    <span
      aria-hidden="true"
      className={`bg-accent-soft text-accent grid flex-none place-items-center rounded-full font-semibold ${AVATAR_SIZES[size]}`}
    >
      {initials(name)}
    </span>
  );
}

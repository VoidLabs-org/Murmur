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

/** A person's initials in a circle, until photo uploads exist. */
export function Avatar({ name }: { name: string }) {
  return (
    <span
      aria-hidden="true"
      className="bg-accent-soft text-accent text-label grid size-8 flex-none place-items-center rounded-full font-semibold"
    >
      {initials(name)}
    </span>
  );
}

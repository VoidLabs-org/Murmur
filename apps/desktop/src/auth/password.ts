export const MIN_PASSWORD_LENGTH = 10;
export const MAX_PASSWORD_LENGTH = 128;

/** Counts what a person sees as characters, as the API does. */
export function characterCount(text: string): number {
  return Array.from(text).length;
}

export type Strength = { level: 1 | 2 | 3 | 4; label: string };

/** A rough guide for the person typing: length counts most, then the mix of characters. */
export function passwordStrength(password: string): Strength | null {
  if (password === "") return null;
  const length = characterCount(password);
  const kinds = [/[a-z]/, /[A-Z]/, /\d/, /[^a-zA-Z\d]/].filter((kind) =>
    kind.test(password),
  ).length;
  let points = kinds - 1;
  if (length >= MIN_PASSWORD_LENGTH) points += 1;
  if (length >= 14) points += 1;
  if (length >= 20) points += 1;
  if (length < MIN_PASSWORD_LENGTH) points = Math.min(points, 0);
  if (points <= 0) return { level: 1, label: "Weak" };
  if (points <= 2) return { level: 2, label: "Fair" };
  if (points <= 3) return { level: 3, label: "Good" };
  return { level: 4, label: "Strong" };
}

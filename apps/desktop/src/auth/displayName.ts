import { characterCount } from "./password";

/**
 * What is wrong with a display name, by the API's rules, or null if it is allowed. Check the name
 * as it will be sent: trimmed.
 */
export function displayNameProblem(name: string): string | null {
  const length = characterCount(name);
  return length < 1 || length > 32 ? "Use 1 to 32 characters." : null;
}

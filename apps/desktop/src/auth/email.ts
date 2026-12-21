export const EMAIL_MESSAGE = "Enter a full email address, like name@example.com.";

/** The same rule as the API, so nobody with an account is turned away. */
export function isEmail(text: string): boolean {
  return /^[^\s@]+@[^\s@]+$/.test(text.trim());
}

import { ApiError } from "../http";

/** What to tell the person about a failed request that no field explains. */
export function describeFailure(error: unknown): string {
  if (!(error instanceof ApiError)) return "Something went wrong. Try again.";
  switch (error.code) {
    case null:
      return "Murmur cannot reach the server. Check your connection and try again.";
    case "invalid_credentials":
      return "The email or password is wrong.";
    case "rate_limited":
      return error.retryAfter
        ? `Too many attempts. Try again in ${error.retryAfter} ${error.retryAfter === 1 ? "second" : "seconds"}.`
        : "Too many attempts. Wait a moment and try again.";
    default:
      return "Something went wrong on our side. Try again.";
  }
}

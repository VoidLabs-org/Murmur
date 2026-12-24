import { describeFailure } from "../auth/errors";
import { ApiError } from "../http";

/** What to tell the person when creating or joining a server, or making an invite, failed. */
export function describeServerFailure(
  error: unknown,
  action: "create" | "join" | "invite",
): string {
  if (!(error instanceof ApiError)) return describeFailure(error);
  switch (error.code) {
    case "server_limit_reached":
      return `You are in as many servers as Murmur allows, so you cannot ${action} another one.`;
    case "server_full":
      return "This server is full, so no one else can join it.";
    case "forbidden":
      return "Only the owner of the server can create invites.";
    case "invalid_invite":
      return "This invite code does not work. It may be mistyped, expired or used up.";
    default:
      return describeFailure(error);
  }
}

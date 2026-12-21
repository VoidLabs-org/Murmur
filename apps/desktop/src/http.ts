import type {
  AuthResponse,
  ErrorCode,
  ErrorResponse,
  RefreshResponse,
  Secret,
} from "@murmur/protocol";

const API_URL = import.meta.env.VITE_API_URL ?? "http://127.0.0.1:8080";

/** A REST request that failed. `code` is `null` when no answer came, for example offline. */
export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: ErrorCode | null,
    message: string,
    readonly details: Record<string, string> = {},
    /** Seconds to wait, from the `Retry-After` header. */
    readonly retryAfter: number | null = null,
  ) {
    super(message);
  }
}

interface Tokens {
  access: Secret;
  refresh: Secret;
}

// Tokens live in memory only, so a person stays logged in while the app is open.
let tokens: Tokens | null = null;
let refreshing: Promise<void> | null = null;
let onSessionEnded: () => void = () => {};

/** Calls `listener` when the refresh token is rejected, so the app can show the login screen. */
export function setSessionEndedListener(listener: () => void): void {
  onSessionEnded = listener;
}

export function storeTokens(response: Pick<AuthResponse, "access_token" | "refresh_token">): void {
  tokens = { access: response.access_token, refresh: response.refresh_token };
}

export function forgetTokens(): void {
  tokens = null;
}

interface Options {
  body?: unknown;
  /** Adds the access token, and refreshes it when it has expired. Default true. */
  auth?: boolean;
}

/** Calls the API and returns its JSON reply, or `undefined` for an empty one. */
export async function request<T>(method: string, path: string, options: Options = {}): Promise<T> {
  const { body, auth = true } = options;
  const usedToken = tokens?.access;
  let response = await send(method, path, body, auth ? usedToken : undefined);

  if (response.status === 401 && auth && tokens) {
    // Another request may have refreshed already: then the new token is all that is needed.
    if (tokens.access === usedToken) await refreshTokens();
    const fresh = currentAccessToken();
    if (!fresh) throw await toError(response);
    response = await send(method, path, body, fresh);
  }

  if (!response.ok) throw await toError(response);
  if (response.status === 204) return undefined as T;
  return (await response.json()) as T;
}

// A function, so that the type checker does not assume that `tokens` kept its value over an await.
function currentAccessToken(): Secret | undefined {
  return tokens?.access;
}

function currentRefreshToken(): Secret | undefined {
  return tokens?.refresh;
}

/** Only one refresh runs at a time: the refresh token is rotated, so a second one would fail. */
function refreshTokens(): Promise<void> {
  refreshing ??= doRefresh().finally(() => {
    refreshing = null;
  });
  return refreshing;
}

async function doRefresh(): Promise<void> {
  if (!tokens) return;
  const sent = tokens.refresh;
  const response = await send("POST", "/v1/auth/refresh", { refresh_token: sent });
  // The person may have logged out, or in again, while this was in flight. Then it is stale.
  const stale = currentRefreshToken() !== sent;
  if (response.ok) {
    if (stale) return;
    const fresh = (await response.json()) as RefreshResponse;
    tokens = { access: fresh.access_token, refresh: fresh.refresh_token };
  } else if (response.status === 401) {
    if (stale) return;
    tokens = null;
    onSessionEnded();
  } else {
    // A refusal such as a rate limit does not end the session: the caller gets that error.
    throw await toError(response);
  }
}

async function send(
  method: string,
  path: string,
  body?: unknown,
  accessToken?: Secret,
): Promise<Response> {
  const headers: Record<string, string> = {};
  if (body !== undefined) headers["Content-Type"] = "application/json";
  if (accessToken) headers.Authorization = `Bearer ${accessToken}`;
  try {
    return await fetch(`${API_URL}${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch {
    throw new ApiError(0, null, "The server cannot be reached.");
  }
}

async function toError(response: Response): Promise<ApiError> {
  const retryAfter = Number(response.headers.get("Retry-After"));
  const wait = Number.isFinite(retryAfter) && retryAfter > 0 ? retryAfter : null;
  try {
    const body = (await response.clone().json()) as ErrorResponse;
    return new ApiError(response.status, body.code, body.message, body.details, wait);
  } catch {
    return new ApiError(
      response.status,
      null,
      `Request failed with status ${response.status}.`,
      {},
      wait,
    );
  }
}

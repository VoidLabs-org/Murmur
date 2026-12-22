import type {
  AuthResponse,
  ErrorCode,
  ErrorResponse,
  RefreshResponse,
  Secret,
} from "@murmur/protocol";

import type { SavedSignIn } from "./native";
import { forgetSignIn, saveSignIn } from "./native";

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

type TokenPair = Pick<AuthResponse, "access_token" | "refresh_token">;

// Tokens live in memory. With "Keep me signed in", the refresh token is also in the keychain,
// under the name of the person it belongs to, and each new one replaces it there.
let tokens: Tokens | null = null;
let savedName: string | null = null;
let refreshing: Promise<void> | null = null;
let onSessionEnded: () => void = () => {};
// Counts sessions, so that a restore still in flight after signing out does not bring one back.
let generation = 0;
// Keychain writes run one after another, so an older token never overwrites a newer one and
// forgetting is never overtaken by a save queued before it.
let keychain: Promise<void> = Promise.resolve();

/** Calls `listener` when the refresh token is rejected, so the app can show the login screen. */
export function setSessionEndedListener(listener: () => void): void {
  onSessionEnded = listener;
}

/**
 * Starts a session. With `keepAs`, the person's display name, the refresh token is saved in the
 * keychain; without it, any saved sign-in is forgotten and the session lasts while the app runs.
 */
export function startSession(pair: TokenPair, keepAs: string | null): void {
  generation += 1;
  setTokens(pair);
  savedName = keepAs;
  if (keepAs === null) queueKeychain(forgetSignIn);
  else save();
}

/** Signs in again with a saved refresh token. A rejected one is forgotten. */
export async function resumeSession(saved: SavedSignIn): Promise<void> {
  const started = generation;
  const response = await send("POST", "/v1/auth/refresh", { refresh_token: saved.refresh_token });
  // Read the whole reply before checking, so that signing out meanwhile is never missed.
  const fresh = response.ok ? ((await response.json()) as RefreshResponse) : null;
  if (generation !== started) throw new ApiError(0, null, "Signed out while restoring.");
  if (fresh) {
    setTokens(fresh);
    savedName = saved.display_name;
    save();
    return;
  }
  if (response.status === 401) queueKeychain(forgetSignIn);
  throw await toError(response);
}

/** Updates the name saved with the sign-in, for the next restore screen. */
export function setSavedName(name: string): void {
  if (savedName === null || savedName === name) return;
  savedName = name;
  save();
}

/** Forgets the saved sign-in and saves no new one; the session goes on while the app runs. */
export function forgetSavedSignIn(): void {
  savedName = null;
  queueKeychain(forgetSignIn);
}

/** Ends the session in this app and forgets the saved sign-in, without asking the server. */
export function endSession(): void {
  generation += 1;
  tokens = null;
  savedName = null;
  queueKeychain(forgetSignIn);
}

/** Resolves once every keychain write so far has finished. */
export function keychainSettled(): Promise<void> {
  return keychain;
}

function setTokens(pair: TokenPair): void {
  tokens = { access: pair.access_token, refresh: pair.refresh_token };
}

function save(): void {
  if (!tokens || savedName === null) return;
  const signIn: SavedSignIn = { refresh_token: tokens.refresh, display_name: savedName };
  queueKeychain(() => saveSignIn(signIn));
}

function queueKeychain(write: () => Promise<void>): void {
  // Without a keychain, as in a browser tab, the session still works for as long as the app runs.
  keychain = keychain.then(write).catch(() => {});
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

/**
 * Gets a new access token after the gateway refused this one. If the refresh token is rejected,
 * the session ends and the login screen shows.
 */
export async function renewAccessToken(refused: Secret): Promise<void> {
  // Another request may have refreshed already: then the new token is all that is needed.
  if (tokens && tokens.access === refused) await refreshTokens();
}

/**
 * The access token, for the gateway's `IDENTIFY`. Undefined when signed out. A function, so that
 * the type checker does not assume that `tokens` kept its value over an await.
 */
export function currentAccessToken(): Secret | undefined {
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
  const fresh = response.ok ? ((await response.json()) as RefreshResponse) : null;
  // The person may have logged out, or in again, while this was in flight. Then it is stale.
  // Checked after reading the reply, so that nothing can change between the check and the save.
  const stale = currentRefreshToken() !== sent;
  if (fresh) {
    if (stale) return;
    setTokens(fresh);
    save();
  } else if (response.status === 401) {
    if (stale) return;
    endSession();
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

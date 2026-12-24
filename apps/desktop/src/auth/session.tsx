import type {
  AuthResponse,
  CurrentUser,
  LoginRequest,
  RegisterRequest,
  UpdateUserRequest,
} from "@murmur/protocol";
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { ReactNode } from "react";

import {
  ApiError,
  endSession,
  forgetSavedSignIn,
  request,
  resumeSession,
  setSavedName,
  setSessionEndedListener,
  startSession,
} from "../http";
import { loadSignIn } from "../native";

export type SessionStatus =
  /** Looking for a saved sign-in. */
  | { kind: "starting" }
  /** Signing in with a saved sign-in. `problem` says why it is still waiting, if it is. */
  | { kind: "restoring"; name: string; problem: string | null }
  | { kind: "signed-out" }
  | { kind: "signed-in"; user: CurrentUser };

interface Session {
  status: SessionStatus;
  user: CurrentUser | null;
  /** `keep` saves the sign-in in the keychain, so the next start restores it. */
  login: (body: LoginRequest, keep: boolean) => Promise<void>;
  register: (body: RegisterRequest) => Promise<void>;
  logout: () => Promise<void>;
  /** Stops restoring a saved sign-in and forgets it: "Not you? Sign out". */
  cancelRestore: () => void;
  /** Changes the person's profile on the server, then everywhere in the app. */
  saveProfile: (body: UpdateUserRequest) => Promise<void>;
  /** Shows the person as the server last described them, for example after `USER_UPDATE`. */
  updateUser: (user: CurrentUser) => void;
}

const SessionContext = createContext<Session | null>(null);

/** Seconds to wait before each new try at restoring, so an offline start does not spin. */
const RETRY_SECONDS = [1, 2, 5, 10, 30];

export function SessionProvider({ children }: { children: ReactNode }) {
  const [status, setStatus] = useState<SessionStatus>({ kind: "starting" });
  // A restore spends the saved refresh token, so it must run once, even when React mounts twice.
  const restoreStarted = useRef(false);
  const restoreStopped = useRef(false);

  useEffect(() => {
    // A rejected refresh token ends the session, which shows the login screen.
    setSessionEndedListener(() => {
      setStatus({ kind: "signed-out" });
    });
    return () => {
      setSessionEndedListener(() => {});
    };
  }, []);

  useEffect(() => {
    if (restoreStarted.current) return;
    restoreStarted.current = true;
    void restore(setStatus, () => restoreStopped.current);
  }, []);

  const start = useCallback((response: AuthResponse, keep: boolean) => {
    restoreStopped.current = true;
    startSession(response, keep ? response.user.display_name : null);
    setStatus({ kind: "signed-in", user: response.user });
  }, []);

  const login = useCallback(
    async (body: LoginRequest, keep: boolean) => {
      const response = await request<AuthResponse>("POST", "/v1/auth/login", { body, auth: false });
      start(response, keep);
    },
    [start],
  );
  const register = useCallback(
    async (body: RegisterRequest) => {
      // The register screen has no "Keep me signed in" box, so this session lasts while the app runs.
      const response = await request<AuthResponse>("POST", "/v1/auth/register", {
        body,
        auth: false,
      });
      start(response, false);
    },
    [start],
  );
  const logout = useCallback(async () => {
    try {
      await request("POST", "/v1/auth/logout");
    } catch (error) {
      // A 401 means the session is over already. Any other failure leaves it alive on the server,
      // so the person stays signed in and is told, rather than believing they left. Offline, this
      // computer still stops keeping them signed in, so closing the app signs them out.
      if (!(error instanceof ApiError && error.status === 401)) {
        if (error instanceof ApiError && error.status === 0) forgetSavedSignIn();
        throw error;
      }
    }
    endSession();
    setStatus({ kind: "signed-out" });
  }, []);
  const cancelRestore = useCallback(() => {
    restoreStopped.current = true;
    endSession();
    setStatus({ kind: "signed-out" });
  }, []);

  // Who is signed in, for callbacks that must not act on a reply meant for an earlier session.
  const signedInAs = useRef<string | null>(null);
  useEffect(() => {
    signedInAs.current = status.kind === "signed-in" ? status.user.id : null;
  }, [status]);

  const updateUser = useCallback((user: CurrentUser) => {
    // A reply or event that arrives after signing out, or in again as someone else, is stale.
    if (signedInAs.current !== user.id) return;
    setStatus((old) =>
      old.kind === "signed-in" && old.user.id === user.id ? { kind: "signed-in", user } : old,
    );
    // The restore screen greets the person by the name saved with the sign-in.
    setSavedName(user.display_name);
  }, []);
  const saveProfile = useCallback(
    async (body: UpdateUserRequest) => {
      updateUser(await request<CurrentUser>("PATCH", "/v1/users/@me", { body }));
    },
    [updateUser],
  );

  const value = useMemo(
    () => ({
      status,
      user: status.kind === "signed-in" ? status.user : null,
      login,
      register,
      logout,
      cancelRestore,
      saveProfile,
      updateUser,
    }),
    [status, login, register, logout, cancelRestore, saveProfile, updateUser],
  );
  return <SessionContext value={value}>{children}</SessionContext>;
}

async function restore(setStatus: (status: SessionStatus) => void, stopped: () => boolean) {
  let saved;
  try {
    saved = await loadSignIn();
  } catch {
    // No keychain, as in a browser tab, or it failed: start signed out, and keep what is saved.
    saved = null;
  }
  if (stopped()) return;
  if (!saved) {
    setStatus({ kind: "signed-out" });
    return;
  }

  const name = saved.display_name;
  setStatus({ kind: "restoring", name, problem: null });
  // The saved token works once: after it is spent, a new try only repeats what failed.
  let resumed = false;
  for (let attempt = 0; ; attempt += 1) {
    try {
      if (!resumed) {
        await resumeSession(saved);
        resumed = true;
      }
      const user = await request<CurrentUser>("GET", "/v1/users/@me");
      if (stopped()) return;
      setSavedName(user.display_name);
      setStatus({ kind: "signed-in", user });
      return;
    } catch (error) {
      if (stopped()) return;
      // Only a rejected refresh token ends it, and `resumeSession` has forgotten that token.
      if (error instanceof ApiError && error.status === 401) {
        endSession();
        setStatus({ kind: "signed-out" });
        return;
      }
      setStatus({ kind: "restoring", name, problem: describeRestoreProblem(error) });
    }
    const seconds = RETRY_SECONDS[Math.min(attempt, RETRY_SECONDS.length - 1)] ?? 30;
    // Up to a quarter more, so that many apps coming back online do not all try at once.
    await sleep(seconds * 1000 * (1 + Math.random() / 4));
    if (stopped()) return;
  }
}

function describeRestoreProblem(error: unknown): string {
  if (error instanceof ApiError && error.status === 0)
    return "Murmur cannot reach the server. Trying again…";
  return "Something went wrong on our side. Trying again…";
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export function useSession(): Session {
  const session = useContext(SessionContext);
  if (!session) throw new Error("useSession needs a SessionProvider");
  return session;
}

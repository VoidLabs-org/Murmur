import type { AuthResponse, CurrentUser, LoginRequest, RegisterRequest } from "@murmur/protocol";
import { createContext, useCallback, useContext, useEffect, useMemo, useState } from "react";
import type { ReactNode } from "react";

import { ApiError, forgetTokens, request, setSessionEndedListener, storeTokens } from "../http";

interface Session {
  user: CurrentUser | null;
  login: (body: LoginRequest) => Promise<void>;
  register: (body: RegisterRequest) => Promise<void>;
  logout: () => Promise<void>;
}

const SessionContext = createContext<Session | null>(null);

export function SessionProvider({ children }: { children: ReactNode }) {
  const [user, setUser] = useState<CurrentUser | null>(null);

  useEffect(() => {
    // A rejected refresh token ends the session, which shows the login screen.
    setSessionEndedListener(() => {
      setUser(null);
    });
    return () => {
      setSessionEndedListener(() => {});
    };
  }, []);

  const start = useCallback((response: AuthResponse) => {
    storeTokens(response);
    setUser(response.user);
  }, []);

  const login = useCallback(
    async (body: LoginRequest) => {
      start(await request<AuthResponse>("POST", "/v1/auth/login", { body, auth: false }));
    },
    [start],
  );
  const register = useCallback(
    async (body: RegisterRequest) => {
      start(await request<AuthResponse>("POST", "/v1/auth/register", { body, auth: false }));
    },
    [start],
  );
  const logout = useCallback(async () => {
    try {
      await request("POST", "/v1/auth/logout");
    } catch (error) {
      // A 401 means the session is over already. Any other failure leaves it alive on the
      // server, so the person stays signed in and is told, rather than believing they left.
      if (!(error instanceof ApiError && error.status === 401)) throw error;
    }
    forgetTokens();
    setUser(null);
  }, []);

  const value = useMemo(() => ({ user, login, register, logout }), [user, login, register, logout]);
  return <SessionContext value={value}>{children}</SessionContext>;
}

export function useSession(): Session {
  const session = useContext(SessionContext);
  if (!session) throw new Error("useSession needs a SessionProvider");
  return session;
}

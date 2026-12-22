import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { App } from "./App";
import { SessionProvider } from "./auth/session";
import { endSession, keychainSettled, request } from "./http";
import type { SavedSignIn } from "./native";
import { applyTheme } from "./theme";

const user = { id: "u1", username: "ada", display_name: "Ada", email: "ada@example.com" };

interface Call {
  method: string;
  path: string;
  authorization: string | null;
  body: unknown;
}

type Handler = (call: Call) => Response | Promise<Response>;

let calls: Call[];

/** Fakes the network only: every other part of the app is real. */
function fakeApi(handler: Handler) {
  calls = [];
  vi.stubGlobal("fetch", async (url: string, init: RequestInit) => {
    const headers = new Headers(init.headers);
    const call: Call = {
      method: init.method ?? "GET",
      path: new URL(url).pathname,
      authorization: headers.get("Authorization"),
      body: typeof init.body === "string" ? JSON.parse(init.body) : undefined,
    };
    calls.push(call);
    return handler(call);
  });
}

const signedIn = (access = "access-1", refresh = "refresh-1") =>
  Response.json({ user, access_token: access, refresh_token: refresh });

const failure = (status: number, code: string, message: string, details = {}, headers = {}) =>
  Response.json({ code, message, details }, { status, headers });

/** The OS keychain, as the Rust core keeps it. */
let keychain: SavedSignIn | null;
/** Every value sent to the Rust core, to check that no access token goes there. */
let sentToCore: unknown[];

/** Fakes the Rust core's sign-in commands. */
function fakeCore(saved: SavedSignIn | null = null) {
  keychain = saved;
  sentToCore = [];
  mockIPC((command, args) => {
    sentToCore.push(args);
    switch (command) {
      case "load_sign_in":
        return keychain;
      case "save_sign_in":
        keychain = (args as { signIn: SavedSignIn }).signIn;
        return null;
      case "forget_sign_in":
        keychain = null;
        return null;
      default:
        throw new Error(`unexpected command ${command}`);
    }
  });
}

beforeEach(() => {
  applyTheme("dark");
  fakeCore();
});

afterEach(async () => {
  cleanup();
  endSession();
  await keychainSettled();
  clearMocks();
  vi.unstubAllGlobals();
});

/** Renders the app and waits until it has looked for a saved sign-in and found none. */
async function renderApp() {
  startApp();
  await screen.findByRole("heading", { name: "Welcome back" });
}

/** Renders the app without waiting for anything. */
function startApp() {
  render(
    <SessionProvider>
      <App />
    </SessionProvider>,
  );
}

function type(label: string, value: string) {
  fireEvent.change(screen.getByLabelText(label), { target: { value } });
}

function logIn() {
  type("Email", "ada@example.com");
  type("Password", "correct horse");
  fireEvent.click(screen.getByRole("button", { name: "Log in" }));
}

function fillRegisterForm() {
  type("Username", "ada");
  type("Display name", "Ada");
  type("Email", "ada@example.com");
  type("Password", "a long enough pass");
  type("Confirm password", "a long enough pass");
}

function openRegister() {
  fireEvent.click(screen.getByRole("button", { name: "Create an account" }));
}

test("the app starts at the login screen, without a health check", async () => {
  fakeApi(() => failure(500, "internal_error", "no"));
  await renderApp();
  expect(screen.getByRole("heading", { name: "Welcome back" })).toBeTruthy();
  expect(screen.queryByText(/API is/)).toBeNull();
  expect(calls).toHaveLength(0);
});

test("the login screen has no forgot password link, and keeps the person signed in by default", async () => {
  fakeApi(() => signedIn());
  await renderApp();
  expect(screen.queryByText(/forgot/i)).toBeNull();
  const boxes = screen.getAllByRole("checkbox");
  expect(boxes).toHaveLength(1);
  expect(
    screen.getByLabelText<HTMLInputElement>("Keep me signed in on this computer").checked,
  ).toBe(true);
});

test("logging in shows who is signed in", async () => {
  fakeApi(() => signedIn());
  await renderApp();
  logIn();
  expect(await screen.findByText("Signed in as Ada")).toBeTruthy();
  expect(calls[0]).toMatchObject({
    method: "POST",
    path: "/v1/auth/login",
    body: { email: "ada@example.com", password: "correct horse" },
  });
});

test("an empty login form says what is missing next to each field", async () => {
  fakeApi(() => signedIn());
  await renderApp();
  fireEvent.click(screen.getByRole("button", { name: "Log in" }));
  expect(screen.getByLabelText("Email").getAttribute("aria-invalid")).toBe("true");
  expect(screen.getByText("Enter your email address.")).toBeTruthy();
  expect(screen.getByText("Enter your password.")).toBeTruthy();
  expect(calls).toHaveLength(0);
});

test("an incomplete email is caught before logging in", async () => {
  fakeApi(() => signedIn());
  await renderApp();
  type("Email", "ada");
  type("Password", "correct horse");
  fireEvent.click(screen.getByRole("button", { name: "Log in" }));
  expect(screen.getByText("Enter a full email address, like name@example.com.")).toBeTruthy();
  expect(calls).toHaveLength(0);
});

test("the typed password can be shown and hidden again", async () => {
  fakeApi(() => signedIn());
  await renderApp();
  const type = () => screen.getByLabelText("Password").getAttribute("type");
  expect(type()).toBe("password");
  fireEvent.click(screen.getByRole("button", { name: "Show password" }));
  expect(type()).toBe("text");
  fireEvent.click(screen.getByRole("button", { name: "Hide password" }));
  expect(type()).toBe("password");
});

test("a failed login says the email or password is wrong", async () => {
  fakeApi(() => failure(401, "invalid_credentials", "The email or password is wrong."));
  await renderApp();
  logIn();
  expect(await screen.findByText("The email or password is wrong.")).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Welcome back" })).toBeTruthy();
});

test("a rate limit says how long to wait", async () => {
  fakeApi(() => failure(429, "rate_limited", "Slow down.", {}, { "Retry-After": "42" }));
  await renderApp();
  logIn();
  expect(await screen.findByText("Too many attempts. Try again in 42 seconds.")).toBeTruthy();
});

test("an unreachable server is reported", async () => {
  vi.stubGlobal("fetch", () => Promise.reject(new TypeError("refused")));
  await renderApp();
  logIn();
  expect(await screen.findByText(/cannot reach the server/)).toBeTruthy();
});

test("the register screen asks for a username, and has no terms checkbox", async () => {
  fakeApi(() => signedIn());
  await renderApp();
  openRegister();
  expect(screen.getByLabelText("Username")).toBeTruthy();
  expect(screen.getByLabelText("Password")).toBeTruthy();
  expect(screen.getByLabelText("Confirm password")).toBeTruthy();
  expect(screen.queryByRole("checkbox")).toBeNull();
});

test("each invalid register field shows its message", async () => {
  fakeApi(() => signedIn());
  await renderApp();
  openRegister();
  type("Username", "a!");
  type("Email", "nope");
  type("Password", "short");
  type("Confirm password", "different");
  fireEvent.click(screen.getByRole("button", { name: "Create account" }));
  expect(screen.getByText("Use 3 to 32 letters, digits, underscores or full stops.")).toBeTruthy();
  expect(screen.getByText("Use 1 to 32 characters.")).toBeTruthy();
  expect(screen.getByText("Enter a full email address, like name@example.com.")).toBeTruthy();
  expect(screen.getByText("Use at least 10 characters.")).toBeTruthy();
  expect(screen.getByText("The passwords do not match.")).toBeTruthy();
  expect(calls).toHaveLength(0);
});

test("the register screen shows how strong the password is", async () => {
  fakeApi(() => signedIn());
  await renderApp();
  openRegister();
  expect(screen.queryByText(/Strength:/)).toBeNull();
  type("Password", "abc");
  expect(screen.getByText("Strength: weak")).toBeTruthy();
  type("Password", "Correct-Horse-Battery-9 staple");
  expect(screen.getByText("Strength: strong")).toBeTruthy();
});

test("registering signs the person in", async () => {
  fakeApi(() => signedIn());
  await renderApp();
  openRegister();
  fillRegisterForm();
  fireEvent.click(screen.getByRole("button", { name: "Create account" }));
  expect(await screen.findByText("Signed in as Ada")).toBeTruthy();
  expect(calls[0]).toMatchObject({
    path: "/v1/auth/register",
    body: {
      username: "ada",
      display_name: "Ada",
      email: "ada@example.com",
      password: "a long enough pass",
    },
  });
});

test("a taken email is shown next to the email field", async () => {
  fakeApi(() => failure(409, "email_taken", "This email already has an account."));
  await renderApp();
  openRegister();
  fillRegisterForm();
  fireEvent.click(screen.getByRole("button", { name: "Create account" }));
  const message = await screen.findByText("This email already has an account.");
  expect(screen.getByLabelText("Email").getAttribute("aria-describedby")).toBe(
    message.parentElement?.id,
  );
});

test("a taken username is shown next to the username field", async () => {
  fakeApi(() => failure(409, "username_taken", "This username is taken."));
  await renderApp();
  openRegister();
  fillRegisterForm();
  fireEvent.click(screen.getByRole("button", { name: "Create account" }));
  const message = await screen.findByText("This username is taken.");
  expect(screen.getByLabelText("Username").getAttribute("aria-describedby")).toBe(
    message.parentElement?.id,
  );
});

test("a register rate limit has its own message", async () => {
  fakeApi(() => failure(429, "rate_limited", "Slow down.", {}, { "Retry-After": "1" }));
  await renderApp();
  openRegister();
  fillRegisterForm();
  fireEvent.click(screen.getByRole("button", { name: "Create account" }));
  expect(await screen.findByText("Too many attempts. Try again in 1 second.")).toBeTruthy();
});

test("the API's own field messages are shown when it rejects a field", async () => {
  fakeApi(() =>
    failure(422, "validation_failed", "Invalid.", { display_name: "Use 1 to 32 characters." }),
  );
  await renderApp();
  openRegister();
  fillRegisterForm();
  fireEvent.click(screen.getByRole("button", { name: "Create account" }));
  expect(await screen.findByText("Use 1 to 32 characters.")).toBeTruthy();
});

test("an expired access token is refreshed and the request repeated", async () => {
  fakeApi((call) => {
    if (call.path === "/v1/auth/login") return signedIn("old-access", "old-refresh");
    if (call.path === "/v1/auth/refresh")
      return Response.json({ access_token: "new-access", refresh_token: "new-refresh" });
    if (call.authorization === "Bearer old-access") return failure(401, "unauthorized", "Expired.");
    return new Response(null, { status: 204 });
  });
  await renderApp();
  logIn();
  fireEvent.click(await screen.findByRole("button", { name: "Log out" }));
  await screen.findByRole("heading", { name: "Welcome back" });
  expect(calls.map((call) => [call.path, call.authorization])).toEqual([
    ["/v1/auth/login", null],
    ["/v1/auth/logout", "Bearer old-access"],
    ["/v1/auth/refresh", null],
    ["/v1/auth/logout", "Bearer new-access"],
  ]);
  expect(calls[2]?.body).toEqual({ refresh_token: "old-refresh" });
});

test("many requests that need a refresh share one refresh", async () => {
  fakeApi(async (call) => {
    if (call.path === "/v1/auth/login") return signedIn("old-access", "old-refresh");
    if (call.path === "/v1/auth/refresh") {
      await new Promise((resolve) => setTimeout(resolve, 20));
      return Response.json({ access_token: "new-access", refresh_token: "new-refresh" });
    }
    if (call.authorization === "Bearer old-access") return failure(401, "unauthorized", "Expired.");
    return Response.json({ ok: true });
  });
  await renderApp();
  logIn();
  await screen.findByText("Signed in as Ada");

  await Promise.all([1, 2, 3, 4].map((n) => request("GET", `/v1/thing/${n}`)));

  expect(calls.filter((call) => call.path === "/v1/auth/refresh")).toHaveLength(1);
  const repeated = calls.filter((call) => call.authorization === "Bearer new-access");
  expect(repeated).toHaveLength(4);
});

test("a rejected refresh token leads back to the login screen", async () => {
  fakeApi((call) => {
    if (call.path === "/v1/auth/login") return signedIn();
    return failure(401, "unauthorized", "Expired.");
  });
  await renderApp();
  logIn();
  fireEvent.click(await screen.findByRole("button", { name: "Log out" }));
  await screen.findByRole("heading", { name: "Welcome back" });
  expect(calls.map((call) => call.path)).toEqual([
    "/v1/auth/login",
    "/v1/auth/logout",
    "/v1/auth/refresh",
  ]);
});

test("a request that fails to refresh because the token was rejected ends the session", async () => {
  fakeApi((call) => {
    if (call.path === "/v1/auth/login") return signedIn();
    return failure(401, "unauthorized", "Expired.");
  });
  await renderApp();
  logIn();
  await screen.findByText("Signed in as Ada");
  await expect(request("GET", "/v1/users/@me")).rejects.toMatchObject({ status: 401 });
  expect(await screen.findByRole("heading", { name: "Welcome back" })).toBeTruthy();
});

test("the theme switch changes the page and is remembered", async () => {
  fakeApi(() => signedIn());
  await renderApp();
  logIn();
  fireEvent.click(await screen.findByRole("button", { name: "Switch to light theme" }));
  expect(document.documentElement.dataset.theme).toBe("light");
  expect(localStorage.getItem("theme")).toBe("light");
});

test("an error goes away when the field is edited", async () => {
  fakeApi(() => signedIn());
  await renderApp();
  fireEvent.click(screen.getByRole("button", { name: "Log in" }));
  type("Email", "ada@example.com");
  expect(screen.queryByText("Enter your email address.")).toBeNull();
  expect(screen.getByLabelText("Email").getAttribute("aria-invalid")).toBeNull();
  expect(screen.getByText("Enter your password.")).toBeTruthy();
});

test("a rejected field the form does not show still gets a message", async () => {
  fakeApi(() => failure(422, "validation_failed", "Invalid.", { body: "Bad request body." }));
  await renderApp();
  openRegister();
  fillRegisterForm();
  fireEvent.click(screen.getByRole("button", { name: "Create account" }));
  expect(await screen.findByText(/Something went wrong/)).toBeTruthy();
});

test("a logout the server could not complete leaves the person signed in, and says so", async () => {
  fakeApi((call) => {
    if (call.path === "/v1/auth/login") return signedIn();
    return failure(500, "internal_error", "Oops.");
  });
  await renderApp();
  logIn();
  fireEvent.click(await screen.findByRole("button", { name: "Log out" }));
  expect(await screen.findByText(/You are still signed in/)).toBeTruthy();
  expect(screen.getByText("Signed in as Ada")).toBeTruthy();
});

test("a refresh that finishes after logging out does not bring the session back", async () => {
  let finishRefresh: () => void = () => {};
  fakeApi(async (call) => {
    if (call.path === "/v1/auth/login") return signedIn("old-access", "old-refresh");
    if (call.path === "/v1/auth/refresh") {
      await new Promise<void>((resolve) => {
        finishRefresh = resolve;
      });
      return Response.json({ access_token: "new-access", refresh_token: "new-refresh" });
    }
    if (call.path === "/v1/auth/logout") return new Response(null, { status: 204 });
    return failure(401, "unauthorized", "Expired.");
  });
  await renderApp();
  logIn();
  await screen.findByText("Signed in as Ada");

  const pending = request("GET", "/v1/thing").catch(() => {});
  await waitFor(() => {
    expect(calls.some((call) => call.path === "/v1/auth/refresh")).toBe(true);
  });
  fireEvent.click(screen.getByRole("button", { name: "Log out" }));
  await screen.findByRole("heading", { name: "Welcome back" });
  finishRefresh();
  await pending;

  await request("GET", "/v1/after").catch(() => {});
  expect(calls.at(-1)?.authorization).toBeNull();
});

// Staying signed in

const saved = (refresh = "saved-refresh", name = "Ada") => ({
  refresh_token: refresh,
  display_name: name,
});

const rotated = (access = "new-access", refresh = "new-refresh") =>
  Response.json({ access_token: access, refresh_token: refresh });

function uncheckKeepSignedIn() {
  fireEvent.click(screen.getByLabelText("Keep me signed in on this computer"));
}

test("keeping the person signed in saves the refresh token, never the access token", async () => {
  fakeApi(() => signedIn("access-1", "refresh-1"));
  await renderApp();
  logIn();
  await screen.findByText("Signed in as Ada");
  await keychainSettled();
  expect(keychain).toEqual({ refresh_token: "refresh-1", display_name: "Ada" });
  expect(JSON.stringify(sentToCore)).not.toContain("access-1");
});

test("without the box ticked, nothing is saved", async () => {
  fakeApi(() => signedIn("access-1", "refresh-1"));
  await renderApp();
  uncheckKeepSignedIn();
  logIn();
  await screen.findByText("Signed in as Ada");
  await keychainSettled();
  expect(keychain).toBeNull();
  expect(JSON.stringify(sentToCore)).not.toContain("refresh-1");
});

test("registering keeps the session in memory only", async () => {
  fakeApi(() => signedIn("access-1", "refresh-1"));
  await renderApp();
  openRegister();
  fillRegisterForm();
  fireEvent.click(screen.getByRole("button", { name: "Create account" }));
  await screen.findByText("Signed in as Ada");
  await keychainSettled();
  expect(keychain).toBeNull();
});

test("each new refresh token replaces the saved one", async () => {
  fakeApi((call) => {
    if (call.path === "/v1/auth/login") return signedIn("old-access", "old-refresh");
    if (call.path === "/v1/auth/refresh") return rotated();
    if (call.authorization === "Bearer old-access") return failure(401, "unauthorized", "Expired.");
    return Response.json({ ok: true });
  });
  await renderApp();
  logIn();
  await screen.findByText("Signed in as Ada");
  await request("GET", "/v1/thing");
  await keychainSettled();
  expect(keychain).toEqual({ refresh_token: "new-refresh", display_name: "Ada" });
});

test("starting with a saved sign-in shows the restore screen, then signs in", async () => {
  fakeCore(saved());
  let finishRefresh: () => void = () => {};
  fakeApi(async (call) => {
    if (call.path === "/v1/auth/refresh") {
      await new Promise<void>((resolve) => {
        finishRefresh = resolve;
      });
      return rotated();
    }
    if (call.path === "/v1/users/@me") return Response.json({ ...user, display_name: "Ada L." });
    return failure(404, "not_found", "No.");
  });
  startApp();
  expect(await screen.findByRole("heading", { name: "Restoring your session" })).toBeTruthy();
  expect(screen.getByText("Signing in as Ada")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Sign out" })).toBeTruthy();

  finishRefresh();
  expect(await screen.findByText("Signed in as Ada L.")).toBeTruthy();
  expect(calls.map((call) => [call.path, call.authorization])).toEqual([
    ["/v1/auth/refresh", null],
    ["/v1/users/@me", "Bearer new-access"],
  ]);
  expect(calls[0]?.body).toEqual({ refresh_token: "saved-refresh" });
  await keychainSettled();
  expect(keychain).toEqual({ refresh_token: "new-refresh", display_name: "Ada L." });
});

test("'Not you? Sign out' forgets the saved sign-in, even if the refresh finishes later", async () => {
  fakeCore(saved());
  let finishRefresh: () => void = () => {};
  fakeApi(async (call) => {
    if (call.path === "/v1/auth/refresh") {
      await new Promise<void>((resolve) => {
        finishRefresh = resolve;
      });
      return rotated();
    }
    return Response.json(user);
  });
  startApp();
  fireEvent.click(await screen.findByRole("button", { name: "Sign out" }));
  await screen.findByRole("heading", { name: "Welcome back" });
  finishRefresh();
  await keychainSettled();
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(screen.getByRole("heading", { name: "Welcome back" })).toBeTruthy();
  expect(keychain).toBeNull();
});

test("a rejected saved sign-in is forgotten and leads to the login screen", async () => {
  fakeCore(saved());
  fakeApi(() => failure(401, "unauthorized", "Expired."));
  startApp();
  await screen.findByRole("heading", { name: "Welcome back" });
  await keychainSettled();
  expect(keychain).toBeNull();
});

test("starting offline keeps the saved sign-in and tries again", async () => {
  fakeCore(saved());
  let online = false;
  calls = [];
  vi.stubGlobal("fetch", (url: string, init: RequestInit) => {
    const path = new URL(url).pathname;
    calls.push({ method: init.method ?? "GET", path, authorization: null, body: undefined });
    if (!online) return Promise.reject(new TypeError("offline"));
    return Promise.resolve(path === "/v1/auth/refresh" ? rotated() : Response.json(user));
  });
  startApp();
  expect(await screen.findByText("Murmur cannot reach the server. Trying again…")).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Restoring your session" })).toBeTruthy();
  await keychainSettled();
  expect(keychain).toEqual(saved());

  online = true;
  expect(await screen.findByText("Signed in as Ada", {}, { timeout: 3000 })).toBeTruthy();
});

test("losing the connection after the refresh never sends the spent token again", async () => {
  fakeCore(saved());
  let meFailures = 1;
  fakeApi((call) => {
    if (call.path === "/v1/auth/refresh") return rotated();
    if (meFailures > 0) {
      meFailures -= 1;
      return failure(503, "unavailable", "Busy.");
    }
    return Response.json(user);
  });
  startApp();
  expect(await screen.findByText("Signed in as Ada", {}, { timeout: 3000 })).toBeTruthy();
  expect(calls.filter((call) => call.path === "/v1/auth/refresh")).toHaveLength(1);
});

test("logging out forgets the saved sign-in", async () => {
  fakeApi((call) =>
    call.path === "/v1/auth/login" ? signedIn() : new Response(null, { status: 204 }),
  );
  await renderApp();
  logIn();
  fireEvent.click(await screen.findByRole("button", { name: "Log out" }));
  await screen.findByRole("heading", { name: "Welcome back" });
  await keychainSettled();
  expect(keychain).toBeNull();
});

test("logging out offline forgets the saved sign-in, and says the session goes on", async () => {
  let online = true;
  calls = [];
  vi.stubGlobal("fetch", () =>
    online ? Promise.resolve(signedIn()) : Promise.reject(new TypeError("offline")),
  );
  await renderApp();
  logIn();
  await screen.findByText("Signed in as Ada");
  await keychainSettled();
  expect(keychain).not.toBeNull();
  online = false;
  fireEvent.click(screen.getByRole("button", { name: "Log out" }));
  expect(await screen.findByText(/will not keep you signed in/)).toBeTruthy();
  expect(screen.getByText("Signed in as Ada")).toBeTruthy();
  await keychainSettled();
  expect(keychain).toBeNull();
});

test("signing out while the restore's reply is still being read keeps the person signed out", async () => {
  fakeCore(saved());
  let finishBody: () => void = () => {};
  let replied = false;
  fakeApi((call) => {
    if (call.path !== "/v1/auth/refresh") return Response.json(user);
    const response = rotated();
    const body = response.json();
    // The headers have arrived; the body comes only when the test says so.
    Object.defineProperty(response, "json", {
      value: () =>
        new Promise((resolve) => {
          finishBody = () => {
            resolve(body);
          };
        }),
    });
    replied = true;
    return response;
  });
  startApp();
  await waitFor(() => {
    expect(replied).toBe(true);
  });
  fireEvent.click(await screen.findByRole("button", { name: "Sign out" }));
  await screen.findByRole("heading", { name: "Welcome back" });
  finishBody();
  await new Promise((resolve) => setTimeout(resolve, 20));
  await keychainSettled();
  expect(keychain).toBeNull();
  expect(screen.getByRole("heading", { name: "Welcome back" })).toBeTruthy();
});

test("a logout the server refused keeps the saved sign-in", async () => {
  fakeApi((call) =>
    call.path === "/v1/auth/login" ? signedIn() : failure(500, "internal_error", "Oops."),
  );
  await renderApp();
  logIn();
  fireEvent.click(await screen.findByRole("button", { name: "Log out" }));
  await screen.findByText(/You are still signed in/);
  await keychainSettled();
  expect(keychain).toEqual({ refresh_token: "refresh-1", display_name: "Ada" });
});

test("without a keychain, as in a browser tab, the app starts at the login screen", async () => {
  clearMocks();
  fakeApi(() => signedIn());
  await renderApp();
  logIn();
  expect(await screen.findByText("Signed in as Ada")).toBeTruthy();
});

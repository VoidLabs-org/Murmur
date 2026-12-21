import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { App } from "./App";
import { SessionProvider } from "./auth/session";
import { forgetTokens, request } from "./http";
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

beforeEach(() => {
  applyTheme("dark");
});

afterEach(() => {
  cleanup();
  forgetTokens();
  vi.unstubAllGlobals();
});

function renderApp() {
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

test("the app starts at the login screen, without a health check", () => {
  fakeApi(() => failure(500, "internal_error", "no"));
  renderApp();
  expect(screen.getByRole("heading", { name: "Welcome back" })).toBeTruthy();
  expect(screen.queryByText(/API is/)).toBeNull();
  expect(calls).toHaveLength(0);
});

test("the login screen has no forgot password link and no terms checkbox", () => {
  fakeApi(() => signedIn());
  renderApp();
  expect(screen.queryByText(/forgot/i)).toBeNull();
  expect(screen.queryByRole("checkbox")).toBeNull();
});

test("logging in shows who is signed in", async () => {
  fakeApi(() => signedIn());
  renderApp();
  logIn();
  expect(await screen.findByText("Signed in as Ada")).toBeTruthy();
  expect(calls[0]).toMatchObject({
    method: "POST",
    path: "/v1/auth/login",
    body: { email: "ada@example.com", password: "correct horse" },
  });
});

test("an empty login form says what is missing next to each field", () => {
  fakeApi(() => signedIn());
  renderApp();
  fireEvent.click(screen.getByRole("button", { name: "Log in" }));
  expect(screen.getByLabelText("Email").getAttribute("aria-invalid")).toBe("true");
  expect(screen.getByText("Enter your email address.")).toBeTruthy();
  expect(screen.getByText("Enter your password.")).toBeTruthy();
  expect(calls).toHaveLength(0);
});

test("an incomplete email is caught before logging in", () => {
  fakeApi(() => signedIn());
  renderApp();
  type("Email", "ada");
  type("Password", "correct horse");
  fireEvent.click(screen.getByRole("button", { name: "Log in" }));
  expect(screen.getByText("Enter a full email address, like name@example.com.")).toBeTruthy();
  expect(calls).toHaveLength(0);
});

test("the typed password can be shown and hidden again", () => {
  fakeApi(() => signedIn());
  renderApp();
  const type = () => screen.getByLabelText("Password").getAttribute("type");
  expect(type()).toBe("password");
  fireEvent.click(screen.getByRole("button", { name: "Show password" }));
  expect(type()).toBe("text");
  fireEvent.click(screen.getByRole("button", { name: "Hide password" }));
  expect(type()).toBe("password");
});

test("a failed login says the email or password is wrong", async () => {
  fakeApi(() => failure(401, "invalid_credentials", "The email or password is wrong."));
  renderApp();
  logIn();
  expect(await screen.findByText("The email or password is wrong.")).toBeTruthy();
  expect(screen.getByRole("heading", { name: "Welcome back" })).toBeTruthy();
});

test("a rate limit says how long to wait", async () => {
  fakeApi(() => failure(429, "rate_limited", "Slow down.", {}, { "Retry-After": "42" }));
  renderApp();
  logIn();
  expect(await screen.findByText("Too many attempts. Try again in 42 seconds.")).toBeTruthy();
});

test("an unreachable server is reported", async () => {
  vi.stubGlobal("fetch", () => Promise.reject(new TypeError("refused")));
  renderApp();
  logIn();
  expect(await screen.findByText(/cannot reach the server/)).toBeTruthy();
});

test("the register screen asks for a username, and has no terms checkbox", () => {
  fakeApi(() => signedIn());
  renderApp();
  openRegister();
  expect(screen.getByLabelText("Username")).toBeTruthy();
  expect(screen.getByLabelText("Password")).toBeTruthy();
  expect(screen.getByLabelText("Confirm password")).toBeTruthy();
  expect(screen.queryByRole("checkbox")).toBeNull();
});

test("each invalid register field shows its message", () => {
  fakeApi(() => signedIn());
  renderApp();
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

test("the register screen shows how strong the password is", () => {
  fakeApi(() => signedIn());
  renderApp();
  openRegister();
  expect(screen.queryByText(/Strength:/)).toBeNull();
  type("Password", "abc");
  expect(screen.getByText("Strength: weak")).toBeTruthy();
  type("Password", "Correct-Horse-Battery-9 staple");
  expect(screen.getByText("Strength: strong")).toBeTruthy();
});

test("registering signs the person in", async () => {
  fakeApi(() => signedIn());
  renderApp();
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
  renderApp();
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
  renderApp();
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
  renderApp();
  openRegister();
  fillRegisterForm();
  fireEvent.click(screen.getByRole("button", { name: "Create account" }));
  expect(await screen.findByText("Too many attempts. Try again in 1 second.")).toBeTruthy();
});

test("the API's own field messages are shown when it rejects a field", async () => {
  fakeApi(() =>
    failure(422, "validation_failed", "Invalid.", { display_name: "Use 1 to 32 characters." }),
  );
  renderApp();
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
  renderApp();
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
  renderApp();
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
  renderApp();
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
  renderApp();
  logIn();
  await screen.findByText("Signed in as Ada");
  await expect(request("GET", "/v1/users/@me")).rejects.toMatchObject({ status: 401 });
  expect(await screen.findByRole("heading", { name: "Welcome back" })).toBeTruthy();
});

test("the theme switch changes the page and is remembered", async () => {
  fakeApi(() => signedIn());
  renderApp();
  logIn();
  fireEvent.click(await screen.findByRole("button", { name: "Switch to light theme" }));
  expect(document.documentElement.dataset.theme).toBe("light");
  expect(localStorage.getItem("theme")).toBe("light");
});

test("an error goes away when the field is edited", () => {
  fakeApi(() => signedIn());
  renderApp();
  fireEvent.click(screen.getByRole("button", { name: "Log in" }));
  type("Email", "ada@example.com");
  expect(screen.queryByText("Enter your email address.")).toBeNull();
  expect(screen.getByLabelText("Email").getAttribute("aria-invalid")).toBeNull();
  expect(screen.getByText("Enter your password.")).toBeTruthy();
});

test("a rejected field the form does not show still gets a message", async () => {
  fakeApi(() => failure(422, "validation_failed", "Invalid.", { body: "Bad request body." }));
  renderApp();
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
  renderApp();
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
  renderApp();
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

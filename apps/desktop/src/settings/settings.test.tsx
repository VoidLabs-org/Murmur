import type { ServerWithChannels } from "@murmur/protocol";
import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { endSession, keychainSettled } from "../http";
import type { SavedSignIn } from "../native";
import { calls, failure, fakeApi, logInWith, send, user } from "../testing/app";
import { fakeGateway } from "../testing/socket";
import { applyTheme } from "../theme";

beforeEach(() => {
  localStorage.clear();
  applyTheme("dark");
  mockIPC((command) => (command === "load_sign_in" ? null : undefined));
  fakeGateway();
});

afterEach(async () => {
  cleanup();
  endSession();
  await keychainSettled();
  clearMocks();
  vi.unstubAllGlobals();
});

const fernwood: ServerWithChannels = {
  id: "s1",
  owner_id: "u2",
  name: "Fernwood Studio",
  channels: [{ id: "c1", type: "text", name: "general", topic: "" }],
};

/** The API accepts any allowed name and answers with the changed user. */
function acceptNames() {
  fakeApi((call) => {
    if (call.method === "PATCH" && call.path === "/v1/users/@me")
      return Response.json({ ...user, ...(call.body as object) });
    return undefined;
  });
}

const settings = () => within(screen.getByRole("dialog", { name: "User settings" }));
const userBar = () => within(screen.getByRole("region", { name: "You" }));

function openSettings() {
  fireEvent.click(userBar().getByRole("button", { name: "User settings" }));
}

function typeName(name: string) {
  fireEvent.change(settings().getByLabelText("Display name"), { target: { value: name } });
}

test("a new display name is saved, and shows in the user bar and the settings at once", async () => {
  acceptNames();
  await logInWith([fernwood]);
  openSettings();
  expect(settings().getByRole("heading", { name: "Profile and appearance" })).toBeTruthy();
  expect(settings().getByLabelText<HTMLInputElement>("Display name").value).toBe("Ada");

  typeName("  Ada Lovelace ");
  fireEvent.click(settings().getByRole("button", { name: "Save changes" }));

  expect(await settings().findByText("Ada Lovelace")).toBeTruthy();
  fireEvent.click(settings().getByRole("button", { name: "Close settings" }));
  expect(userBar().getByText("Ada Lovelace")).toBeTruthy();
  const patch = calls.find((call) => call.method === "PATCH");
  expect(patch).toMatchObject({
    path: "/v1/users/@me",
    authorization: "Bearer access-1",
    body: { display_name: "Ada Lovelace" },
  });
});

test("a name that isn't allowed is explained next to the field, and nothing is sent", async () => {
  acceptNames();
  await logInWith([fernwood]);
  openSettings();
  typeName("   ");
  fireEvent.click(settings().getByRole("button", { name: "Save changes" }));
  const field = settings().getByLabelText("Display name");
  expect(field.getAttribute("aria-invalid")).toBe("true");
  expect(settings().getByRole("alert").textContent).toBe("Use 1 to 32 characters.");

  typeName("x".repeat(33));
  expect(settings().queryByRole("alert")).toBeNull();
  fireEvent.click(settings().getByRole("button", { name: "Save changes" }));
  expect(settings().getByRole("alert").textContent).toBe("Use 1 to 32 characters.");
  expect(calls.some((call) => call.method === "PATCH")).toBe(false);
});

test("a name the API refuses shows the API's message next to the field", async () => {
  fakeApi((call) =>
    call.method === "PATCH"
      ? failure(422, "validation_failed", "Invalid.", { display_name: "That name is not allowed." })
      : undefined,
  );
  await logInWith([fernwood]);
  openSettings();
  typeName("Ada L");
  fireEvent.click(settings().getByRole("button", { name: "Save changes" }));
  expect(await settings().findByText("That name is not allowed.")).toBeTruthy();
  expect(settings().getByLabelText("Display name").getAttribute("aria-invalid")).toBe("true");
  fireEvent.click(settings().getByRole("button", { name: "Close settings" }));
  expect(userBar().getByText("Ada")).toBeTruthy();
});

test("a save that fails for another reason says so, and keeps what was typed", async () => {
  fakeApi((call) =>
    call.method === "PATCH" ? Promise.reject(new TypeError("offline")) : undefined,
  );
  await logInWith([fernwood]);
  openSettings();
  typeName("Ada L");
  fireEvent.click(settings().getByRole("button", { name: "Save changes" }));
  expect(await settings().findByText(/cannot reach the server/)).toBeTruthy();
  expect(settings().getByLabelText<HTMLInputElement>("Display name").value).toBe("Ada L");
});

test("a name changed on another computer shows at once", async () => {
  fakeApi();
  await logInWith([fernwood]);
  send({ op: "USER_UPDATE", d: { ...user, display_name: "Countess Ada" } });
  expect(userBar().getByText("Countess Ada")).toBeTruthy();
  openSettings();
  expect(settings().getByText("Countess Ada")).toBeTruthy();
});

test("READY after connecting again brings the latest name", async () => {
  fakeApi();
  await logInWith([fernwood]);
  send({
    op: "READY",
    d: { gateway_session_id: "g2", user: { ...user, display_name: "A. L." }, servers: [fernwood] },
  });
  expect(userBar().getByText("A. L.")).toBeTruthy();
});

test("the new name is saved with the sign-in, for the next restore screen", async () => {
  let saved: SavedSignIn | null = null;
  mockIPC((command, args) => {
    if (command === "save_sign_in") saved = (args as { signIn: SavedSignIn }).signIn;
    return command === "load_sign_in" ? null : undefined;
  });
  acceptNames();
  // "Keep me signed in" is ticked by default.
  await logInWith([fernwood]);
  openSettings();
  typeName("Ada Lovelace");
  fireEvent.click(settings().getByRole("button", { name: "Save changes" }));
  await settings().findByText("Ada Lovelace");
  await keychainSettled();
  expect(saved).toEqual({ refresh_token: "refresh-1", display_name: "Ada Lovelace" });
});

/** Fakes the operating system's light or dark mode, which the webview reports. */
function fakeSystemTheme(dark: boolean) {
  const listeners = new Set<() => void>();
  const query = {
    get matches() {
      return dark;
    },
    addEventListener: (_type: string, listener: () => void) => listeners.add(listener),
    removeEventListener: (_type: string, listener: () => void) => listeners.delete(listener),
  };
  vi.stubGlobal("matchMedia", (media: string) => {
    expect(media).toBe("(prefers-color-scheme: dark)");
    return query;
  });
  return {
    change(nowDark: boolean) {
      dark = nowDark;
      for (const listener of listeners) listener();
    },
  };
}

const page = () => document.documentElement.dataset.theme;
const themeButton = (name: string) =>
  within(settings().getByRole("group", { name: "Theme" })).getByRole("button", { name });

test("the theme can be dark or light, and is remembered on this computer", async () => {
  fakeApi();
  await logInWith([fernwood]);
  openSettings();
  expect(themeButton("Dark").getAttribute("aria-pressed")).toBe("true");

  fireEvent.click(themeButton("Light"));
  expect(page()).toBe("light");
  expect(themeButton("Light").getAttribute("aria-pressed")).toBe("true");
  expect(themeButton("Dark").getAttribute("aria-pressed")).toBe("false");

  // Cancel leaves the theme as chosen, and the settings show it next time.
  fireEvent.click(settings().getByRole("button", { name: "Cancel" }));
  expect(page()).toBe("light");
  expect(localStorage.getItem("theme")).toBe("light");
  openSettings();
  expect(themeButton("Light").getAttribute("aria-pressed")).toBe("true");

  fireEvent.click(themeButton("Dark"));
  expect(page()).toBe("dark");
  expect(localStorage.getItem("theme")).toBe("dark");
});

test("the system's theme is followed, also when it changes", async () => {
  const system = fakeSystemTheme(false);
  fakeApi();
  await logInWith([fernwood]);
  openSettings();
  fireEvent.click(themeButton("System"));
  expect(page()).toBe("light");
  expect(localStorage.getItem("theme")).toBe("system");

  act(() => {
    system.change(true);
  });
  expect(page()).toBe("dark");
  act(() => {
    system.change(false);
  });
  expect(page()).toBe("light");

  // A theme chosen by hand stops following the system.
  fireEvent.click(themeButton("Dark"));
  act(() => {
    system.change(false);
  });
  expect(page()).toBe("dark");
});

test("Escape closes the settings without saving the name", async () => {
  acceptNames();
  await logInWith([fernwood]);
  openSettings();
  typeName("Someone else");
  fireEvent.keyDown(document, { key: "Escape" });
  expect(screen.queryByRole("dialog", { name: "User settings" })).toBeNull();
  expect(userBar().getByText("Ada")).toBeTruthy();
  expect(calls.some((call) => call.method === "PATCH")).toBe(false);
  openSettings();
  expect(settings().getByLabelText<HTMLInputElement>("Display name").value).toBe("Ada");
});

test("a name changed on another computer while the settings are open is not undone by Save", async () => {
  acceptNames();
  await logInWith([fernwood]);
  openSettings();
  send({ op: "USER_UPDATE", d: { ...user, display_name: "Countess Ada" } });
  expect(settings().getByLabelText<HTMLInputElement>("Display name").value).toBe("Countess Ada");
  fireEvent.click(themeButton("Light"));
  fireEvent.click(settings().getByRole("button", { name: "Save changes" }));
  expect(calls.some((call) => call.method === "PATCH")).toBe(false);
});

test("opening the settings moves focus into them, and closing gives it back", async () => {
  fakeApi();
  await logInWith([fernwood]);
  const button = userBar().getByRole("button", { name: "User settings" });
  button.focus();
  fireEvent.click(button);
  const dialog = screen.getByRole("dialog", { name: "User settings" });
  expect(dialog.contains(document.activeElement)).toBe(true);
  fireEvent.keyDown(document, { key: "Escape" });
  await waitFor(() => {
    expect(document.activeElement).toBe(button);
  });
});

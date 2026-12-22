import type { Channel, GatewayFrame, ServerWithChannels } from "@murmur/protocol";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { App } from "../App";
import { SessionProvider } from "../auth/session";
import { endSession, keychainSettled } from "../http";
import { fakeGateway, lastSocket, sockets } from "../testing/socket";
import { applyTheme } from "../theme";

const user = { id: "u1", username: "ada", display_name: "Ada", email: "ada@example.com" };

let accessToken = "access-1";

/** Fakes the API: logging in works, and refreshing hands out the next access token. */
function fakeApi() {
  accessToken = "access-1";
  let refreshes = 0;
  vi.stubGlobal("fetch", (url: string) => {
    const path = new URL(url).pathname;
    if (path === "/v1/auth/login")
      return Response.json({ user, access_token: accessToken, refresh_token: "refresh-1" });
    if (path === "/v1/auth/refresh") {
      refreshes += 1;
      accessToken = `access-${refreshes + 1}`;
      return Response.json({
        access_token: accessToken,
        refresh_token: `refresh-${refreshes + 1}`,
      });
    }
    return new Response(null, { status: 204 });
  });
}

beforeEach(() => {
  applyTheme("dark");
  // The Rust core has no saved sign-in, so the app starts at the login screen.
  mockIPC((command) => (command === "load_sign_in" ? null : undefined));
  fakeApi();
  fakeGateway();
});

afterEach(async () => {
  cleanup();
  endSession();
  await keychainSettled();
  clearMocks();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const channel = (id: string, name: string, topic = ""): Channel => ({
  id,
  type: "text",
  name,
  topic,
});

const fernwood: ServerWithChannels = {
  id: "s1",
  owner_id: "u2",
  name: "Fernwood Studio",
  channels: [
    channel("c1", "announcements", "News from the organizers"),
    channel("c2", "general", "Workshop talk, day to day"),
  ],
};

const tidal: ServerWithChannels = {
  id: "s2",
  owner_id: "u1",
  name: "Tidal Lab",
  channels: [channel("c3", "lab-notes")],
};

let seq = 0;

/** Sends an event from the gateway, numbered as the gateway numbers them. */
function send(frame: Omit<GatewayFrame, "seq">) {
  seq += 1;
  act(() => {
    lastSocket().receive({ ...frame, seq } as GatewayFrame);
  });
}

function ready(servers: ServerWithChannels[]) {
  seq = 0;
  send({ op: "READY", d: { gateway_session_id: "g1", user, servers } });
}

/** Logs in and waits for the app to open its WebSocket. */
async function logIn() {
  render(
    <SessionProvider>
      <App />
    </SessionProvider>,
  );
  await screen.findByRole("heading", { name: "Welcome back" });
  fireEvent.change(screen.getByLabelText("Email"), { target: { value: "ada@example.com" } });
  fireEvent.change(screen.getByLabelText("Password"), { target: { value: "correct horse" } });
  fireEvent.click(screen.getByRole("button", { name: "Log in" }));
  await screen.findByLabelText("Servers");
  // The rail can show before the effect that connects has run.
  await waitFor(() => {
    expect(sockets).toHaveLength(1);
  });
}

/** Logs in, and the gateway says hello and sends READY with these servers. */
async function logInWith(servers: ServerWithChannels[]) {
  await logIn();
  act(() => {
    lastSocket().hello();
  });
  ready(servers);
}

const rail = () => within(screen.getByRole("navigation", { name: "Servers" }));
const channels = () => within(screen.getByRole("navigation", { name: "Channels" }));
const header = () => screen.getByRole("heading", { level: 1 });

test("after logging in, one WebSocket identifies with the access token", async () => {
  await logIn();
  expect(sockets).toHaveLength(1);
  expect(lastSocket().url).toBe("ws://127.0.0.1:8081/gateway?v=1");
  act(() => {
    lastSocket().hello();
  });
  expect(lastSocket().sent).toEqual([{ op: "IDENTIFY", seq: null, d: { token: "access-1" } }]);
});

test("the servers from READY fill the rail, and the first channel opens", async () => {
  await logInWith([fernwood, tidal]);
  expect(rail().getByRole("button", { name: "Fernwood Studio" })).toBeTruthy();
  expect(rail().getByRole("button", { name: "Tidal Lab" }).textContent).toBe("TL");
  expect(screen.getByRole("heading", { name: "Fernwood Studio", level: 2 })).toBeTruthy();
  expect(screen.getByText("Channels")).toBeTruthy();
  expect(
    channels()
      .getAllByRole("button")
      .map((button) => button.textContent),
  ).toEqual(["#announcements", "#general"]);
  expect(header().textContent).toBe("announcements");
  expect(screen.getByText("News from the organizers")).toBeTruthy();
  expect(screen.getByText("Ada")).toBeTruthy();
});

test("the person can switch servers and channels, and each server remembers its channel", async () => {
  await logInWith([fernwood, tidal]);
  fireEvent.click(channels().getByRole("button", { name: "general" }));
  expect(header().textContent).toBe("general");
  expect(channels().getByRole("button", { name: "general" }).getAttribute("aria-current")).toBe(
    "page",
  );

  fireEvent.click(rail().getByRole("button", { name: "Tidal Lab" }));
  expect(screen.getByRole("heading", { name: "Tidal Lab", level: 2 })).toBeTruthy();
  expect(header().textContent).toBe("lab-notes");
  expect(rail().getByRole("button", { name: "Tidal Lab" }).getAttribute("aria-current")).toBe(
    "page",
  );

  fireEvent.click(rail().getByRole("button", { name: "Fernwood Studio" }));
  expect(header().textContent).toBe("general");
});

test("a server without channels has its own screen", async () => {
  await logInWith([{ ...tidal, channels: [] }]);
  expect(screen.getByRole("heading", { name: "No channels yet" })).toBeTruthy();
  expect(channels().queryAllByRole("button")).toHaveLength(0);
});

test("a person without servers is told so", async () => {
  await logInWith([]);
  expect(screen.getByRole("heading", { name: "You are not in any server yet" })).toBeTruthy();
});

test("the layout leaves out controls that do not work yet", async () => {
  await logInWith([fernwood]);
  for (const name of [
    "Direct messages",
    "Add a server",
    "Search",
    "Pinned messages",
    "Hide member list",
    "User settings",
    /server menu/,
    /Catch up/,
  ]) {
    expect(screen.queryByRole("button", { name })).toBeNull();
  }
  expect(screen.queryByRole("textbox")).toBeNull();
});

test("the app sends heartbeats at the interval the gateway asks for", async () => {
  await logIn();
  vi.useFakeTimers();
  act(() => {
    lastSocket().hello(1000);
  });
  ready([fernwood]);
  send({ op: "SERVER_CREATE", d: tidal });
  act(() => {
    vi.advanceTimersByTime(1000);
  });
  expect(lastSocket().sent.at(-1)).toEqual({ op: "HEARTBEAT", seq: null, d: { last_seq: 2 } });
  act(() => {
    vi.advanceTimersByTime(1000);
  });
  expect(lastSocket().ops()).toEqual(["IDENTIFY", "HEARTBEAT", "HEARTBEAT"]);
});

test("servers that are added, renamed or deleted update live", async () => {
  await logInWith([fernwood]);
  send({ op: "SERVER_CREATE", d: tidal });
  expect(rail().getByRole("button", { name: "Tidal Lab" })).toBeTruthy();

  send({ op: "SERVER_UPDATE", d: { id: "s1", owner_id: "u2", name: "Kiln Club" } });
  expect(rail().getByRole("button", { name: "Kiln Club" }).textContent).toBe("KC");
  expect(screen.getByRole("heading", { name: "Kiln Club", level: 2 })).toBeTruthy();

  send({ op: "SERVER_DELETE", d: { server_id: "s2" } });
  expect(rail().queryByRole("button", { name: "Tidal Lab" })).toBeNull();
});

test("channels that are added, changed or deleted update live", async () => {
  await logInWith([fernwood]);
  send({ op: "CHANNEL_CREATE", d: { server_id: "s1", channel: channel("c9", "weekend-sprint") } });
  expect(
    channels()
      .getAllByRole("button")
      .map((button) => button.textContent),
  ).toEqual(["#announcements", "#general", "#weekend-sprint"]);

  send({
    op: "CHANNEL_UPDATE",
    d: { server_id: "s1", channel: channel("c1", "news", "Read this first") },
  });
  expect(header().textContent).toBe("news");
  expect(screen.getByText("Read this first")).toBeTruthy();

  send({ op: "CHANNEL_DELETE", d: { server_id: "s1", channel_id: "c9" } });
  expect(channels().queryByRole("button", { name: "weekend-sprint" })).toBeNull();
});

test("when the open channel is deleted, another one opens", async () => {
  await logInWith([fernwood]);
  fireEvent.click(channels().getByRole("button", { name: "general" }));
  send({ op: "CHANNEL_DELETE", d: { server_id: "s1", channel_id: "c2" } });
  expect(header().textContent).toBe("announcements");

  send({ op: "CHANNEL_DELETE", d: { server_id: "s1", channel_id: "c1" } });
  expect(screen.getByRole("heading", { name: "No channels yet" })).toBeTruthy();
});

test("when the open server is deleted, another one opens", async () => {
  await logInWith([fernwood, tidal]);
  fireEvent.click(rail().getByRole("button", { name: "Tidal Lab" }));
  send({ op: "SERVER_DELETE", d: { server_id: "s2" } });
  expect(screen.getByRole("heading", { name: "Fernwood Studio", level: 2 })).toBeTruthy();
  expect(header().textContent).toBe("announcements");

  send({ op: "SERVER_DELETE", d: { server_id: "s1" } });
  expect(screen.getByRole("heading", { name: "You are not in any server yet" })).toBeTruthy();
});

test("a dropped connection connects again, waiting longer after each failure", async () => {
  await logInWith([fernwood]);
  vi.useFakeTimers();
  vi.spyOn(Math, "random").mockReturnValue(0);

  // Each wait before connecting again, in milliseconds, while the gateway stays down.
  const waits: number[] = [];
  act(() => {
    lastSocket().drop();
  });
  for (let attempt = 0; attempt < 7; attempt += 1) {
    const before = sockets.length;
    let waited = 0;
    while (sockets.length === before) {
      act(() => {
        vi.advanceTimersByTime(100);
      });
      waited += 100;
    }
    waits.push(waited);
    act(() => {
      lastSocket().fail();
    });
  }
  expect(waits).toEqual([1000, 2000, 4000, 8000, 16000, 30000, 30000]);
  expect(screen.getByText("Connecting…")).toBeTruthy();
  // The servers stay on screen while it reconnects.
  expect(rail().getByRole("button", { name: "Fernwood Studio" })).toBeTruthy();
});

test("the waits before connecting again have some randomness", async () => {
  await logInWith([fernwood]);
  vi.useFakeTimers();
  vi.spyOn(Math, "random").mockReturnValue(1);
  act(() => {
    lastSocket().drop();
  });
  act(() => {
    vi.advanceTimersByTime(1200);
  });
  expect(sockets).toHaveLength(1);
  act(() => {
    vi.advanceTimersByTime(100);
  });
  expect(sockets).toHaveLength(2);
});

test("after connecting again, READY replaces the servers and the waits start over", async () => {
  await logInWith([fernwood, tidal]);
  vi.useFakeTimers();
  vi.spyOn(Math, "random").mockReturnValue(0);
  act(() => {
    lastSocket().drop();
  });
  act(() => {
    vi.advanceTimersByTime(1000);
  });
  act(() => {
    lastSocket().fail();
  });
  act(() => {
    vi.advanceTimersByTime(2000);
  });
  act(() => {
    lastSocket().hello();
  });
  expect(lastSocket().ops()).toEqual(["IDENTIFY"]);
  ready([tidal]);
  expect(rail().queryByRole("button", { name: "Fernwood Studio" })).toBeNull();
  expect(screen.getByText("Connected")).toBeTruthy();

  const count = sockets.length;
  act(() => {
    lastSocket().drop();
  });
  act(() => {
    vi.advanceTimersByTime(1000);
  });
  expect(sockets).toHaveLength(count + 1);
});

test("a refused access token is refreshed, and the app identifies again with the new one", async () => {
  await logInWith([fernwood]);
  act(() => {
    lastSocket().drop(4002);
  });
  await waitFor(() => {
    expect(sockets).toHaveLength(2);
  });
  act(() => {
    lastSocket().hello();
  });
  expect(lastSocket().sent).toEqual([{ op: "IDENTIFY", seq: null, d: { token: "access-2" } }]);
});

test("logging out closes the WebSocket and connects no more", async () => {
  await logInWith([fernwood]);
  const socket = lastSocket();
  fireEvent.click(screen.getByRole("button", { name: "Log out" }));
  await screen.findByRole("heading", { name: "Welcome back" });
  expect(socket.readyState).toBe(3);
  await new Promise((resolve) => setTimeout(resolve, 1200));
  expect(sockets).toHaveLength(1);
});

test("a gateway that keeps refusing the token gets the same growing waits", async () => {
  await logInWith([fernwood]);
  act(() => {
    lastSocket().drop(4002);
  });
  await waitFor(() => {
    expect(sockets).toHaveLength(2);
  });
  vi.useFakeTimers();
  vi.spyOn(Math, "random").mockReturnValue(0);
  act(() => {
    lastSocket().drop(4002);
  });
  // Let the refresh finish, then wait just short of the second wait.
  await act(async () => {
    await vi.advanceTimersByTimeAsync(1900);
  });
  expect(sockets).toHaveLength(2);
  await act(async () => {
    await vi.advanceTimersByTimeAsync(100);
  });
  expect(sockets).toHaveLength(3);
});

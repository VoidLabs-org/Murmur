import type { Channel, ServerWithChannels } from "@murmur/protocol";
import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { endSession, keychainSettled } from "../http";
import type { Route } from "../testing/app";
import { calls, failure, fakeApi, logInWith, ready, send } from "../testing/app";
import { fakeGateway, lastSocket, sockets } from "../testing/socket";
import { applyTheme } from "../theme";

beforeEach(() => {
  applyTheme("dark");
  // The Rust core has no saved sign-in, so the app starts at the login screen.
  mockIPC((command) => (command === "load_sign_in" ? null : undefined));
  fakeGateway();
});

afterEach(async () => {
  cleanup();
  endSession();
  await keychainSettled();
  clearMocks();
  // jsdom has no clipboard: remove the fake that the invite tests add.
  Reflect.deleteProperty(navigator, "clipboard");
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const channel = (id: string, name: string): Channel => ({ id, type: "text", name, topic: "" });

const fernwood: ServerWithChannels = {
  id: "s1",
  owner_id: "u2",
  name: "Fernwood Studio",
  channels: [channel("c1", "announcements")],
};

const kiln: ServerWithChannels = {
  id: "s9",
  owner_id: "u1",
  name: "Kiln Club",
  channels: [channel("c9", "general")],
};

/** Logs in with these servers, and the API answers with `route`. */
async function start(servers: ServerWithChannels[], route?: Route) {
  fakeApi(route);
  await logInWith(servers);
}

const rail = () => within(screen.getByRole("navigation", { name: "Servers" }));
const dialog = () => within(screen.getByRole("dialog"));
const serverHeading = (name: string) => screen.getByRole("heading", { name, level: 2 });
const posts = (path: string) =>
  calls.filter((call) => call.method === "POST" && call.path === path);

test("a person creates a server from Add a server, and it opens", async () => {
  await start([fernwood], ({ path }) =>
    path === "/v1/servers" ? Response.json(kiln, { status: 201 }) : undefined,
  );
  fireEvent.click(rail().getByRole("button", { name: "Add a server" }));
  expect(dialog().getByRole("heading", { name: "Add a server" })).toBeTruthy();
  fireEvent.change(dialog().getByLabelText("Server name"), { target: { value: "  Kiln Club " } });
  fireEvent.click(dialog().getByRole("button", { name: "Create server" }));

  expect(await screen.findByRole("heading", { name: "Kiln Club", level: 2 })).toBeTruthy();
  expect(posts("/v1/servers").map((call) => call.body)).toEqual([{ name: "Kiln Club" }]);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(rail().getByRole("button", { name: "Kiln Club" }).getAttribute("aria-current")).toBe(
    "page",
  );
  expect(serverHeading("Kiln Club")).toBeTruthy();
});

/** The API accepts the invite code `7Kq2fernwoodXa9b` and answers with `server`. */
const acceptsInvite =
  (server: ServerWithChannels): Route =>
  ({ path }) =>
    path === "/v1/invites/7Kq2fernwoodXa9b/accept" ? Response.json(server) : undefined;

/** Opens "Add a server", picks joining and sends this code. */
function join(code: string) {
  fireEvent.click(rail().getByRole("button", { name: "Add a server" }));
  fireEvent.click(dialog().getByRole("button", { name: "Join with a code" }));
  fireEvent.change(dialog().getByLabelText("Invite code"), { target: { value: code } });
  fireEvent.click(dialog().getByRole("button", { name: "Join server" }));
}

test("a person joins a server with a pasted code, and it opens", async () => {
  await start([kiln], acceptsInvite(fernwood));
  join(" 7Kq2fernwoodXa9b\n");

  expect(await screen.findByRole("heading", { name: "Fernwood Studio", level: 2 })).toBeTruthy();
  expect(posts("/v1/invites/7Kq2fernwoodXa9b/accept")).toHaveLength(1);
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(
    rail()
      .getAllByRole("button")
      .map((button) => button.getAttribute("aria-label")),
  ).toEqual(["Kiln Club", "Fernwood Studio", "Add a server"]);
});

test("a code for a server the person is already in just opens it", async () => {
  await start([fernwood, kiln], acceptsInvite(fernwood));
  fireEvent.click(rail().getByRole("button", { name: "Kiln Club" }));
  join("7Kq2fernwoodXa9b");

  await screen.findByRole("heading", { name: "Fernwood Studio", level: 2 });
  expect(
    rail()
      .getAllByRole("button")
      .map((button) => button.getAttribute("aria-label")),
  ).toEqual(["Fernwood Studio", "Kiln Club", "Add a server"]);
});

test.each([
  [
    404,
    "invalid_invite",
    "This invite code does not work. It may be mistyped, expired or used up.",
  ],
  [409, "server_full", "This server is full, so no one else can join it."],
  [
    409,
    "server_limit_reached",
    "You are in as many servers as Murmur allows, so you cannot join another one.",
  ],
])("a refused code (%i %s) says why, and the dialog stays open", async (status, code, message) => {
  await start([kiln], ({ path }) =>
    path.startsWith("/v1/invites/") ? failure(status, code, "Refused.") : undefined,
  );
  join("7Kq2fernwoodXa9b");

  expect(await dialog().findByText(message)).toBeTruthy();
  expect(dialog().getByLabelText("Invite code")).toHaveProperty("value", "7Kq2fernwoodXa9b");
  expect(rail().queryByRole("button", { name: "Fernwood Studio" })).toBeNull();
});

test("an empty code or name is caught before anything is sent", async () => {
  await start([kiln]);
  fireEvent.click(rail().getByRole("button", { name: "Add a server" }));
  fireEvent.change(dialog().getByLabelText("Server name"), { target: { value: "   " } });
  fireEvent.click(dialog().getByRole("button", { name: "Create server" }));
  expect(dialog().getByText("Enter a name for the server.")).toBeTruthy();

  fireEvent.click(dialog().getByRole("button", { name: "Join with a code" }));
  fireEvent.click(dialog().getByRole("button", { name: "Join server" }));
  expect(dialog().getByText("Enter the invite code you were sent.")).toBeTruthy();
  // The member list reads; the dialog must have sent nothing.
  expect(
    calls.filter((call) => call.method !== "GET" && !call.path.startsWith("/v1/auth/")),
  ).toEqual([]);
});

test("creating a server past the limit says why", async () => {
  await start([kiln], ({ path }) =>
    path === "/v1/servers"
      ? failure(409, "server_limit_reached", "You can be a member of at most 100 servers.")
      : undefined,
  );
  fireEvent.click(rail().getByRole("button", { name: "Add a server" }));
  fireEvent.change(dialog().getByLabelText("Server name"), { target: { value: "Kiln Club 2" } });
  fireEvent.click(dialog().getByRole("button", { name: "Create server" }));
  expect(
    await dialog().findByText(
      "You are in as many servers as Murmur allows, so you cannot create another one.",
    ),
  ).toBeTruthy();
});

test("a name over 100 characters is caught, counting each emoji once", async () => {
  await start([kiln], ({ path }) =>
    path === "/v1/servers" ? Response.json(kiln, { status: 201 }) : undefined,
  );
  fireEvent.click(rail().getByRole("button", { name: "Add a server" }));
  fireEvent.change(dialog().getByLabelText("Server name"), { target: { value: "🏺".repeat(101) } });
  fireEvent.click(dialog().getByRole("button", { name: "Create server" }));
  expect(dialog().getByText("Use at most 100 characters.")).toBeTruthy();

  fireEvent.change(dialog().getByLabelText("Server name"), { target: { value: "🏺".repeat(100) } });
  fireEvent.click(dialog().getByRole("button", { name: "Create server" }));
  await screen.findByRole("heading", { name: "Kiln Club", level: 2 });
  expect(posts("/v1/servers")).toHaveLength(1);
});

test("Escape closes Add a server", async () => {
  await start([kiln]);
  fireEvent.click(rail().getByRole("button", { name: "Add a server" }));
  fireEvent.keyDown(document, { key: "Escape" });
  expect(screen.queryByRole("dialog")).toBeNull();
});

test("a person without servers is offered to create one or join with a code", async () => {
  await start([], ({ path }) =>
    path === "/v1/invites/7Kq2fernwoodXa9b/accept" ? Response.json(fernwood) : undefined,
  );
  const main = within(screen.getByRole("main"));
  fireEvent.click(main.getByRole("button", { name: "Create a server" }));
  expect(dialog().getByLabelText("Server name")).toBeTruthy();
  fireEvent.click(dialog().getByRole("button", { name: "Cancel" }));

  fireEvent.click(main.getByRole("button", { name: "Join with a code" }));
  fireEvent.change(dialog().getByLabelText("Invite code"), {
    target: { value: "7Kq2fernwoodXa9b" },
  });
  fireEvent.click(dialog().getByRole("button", { name: "Join server" }));
  expect(await screen.findByRole("heading", { name: "Fernwood Studio", level: 2 })).toBeTruthy();
});

/** The API makes invites for Kiln Club, and `navigator.clipboard` records what is copied. */
async function startAsOwner() {
  await start([kiln, fernwood], ({ path, body }) => {
    if (path !== "/v1/servers/s9/invites") return undefined;
    const { max_uses = null } = body as { max_uses?: number };
    return Response.json(
      { code: `code${calls.length}`, expires_at_ms: Date.UTC(2026, 11, 25, 12), max_uses },
      { status: 201 },
    );
  });
  const copied: string[] = [];
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: {
      writeText: (text: string) => {
        copied.push(text);
        return Promise.resolve();
      },
    },
  });
  return copied;
}

test("the owner picks an invite's expiry and uses, and copies its code in one click", async () => {
  const copied = await startAsOwner();
  fireEvent.click(screen.getByRole("button", { name: "Invite people" }));
  expect(dialog().getByRole("heading", { name: "Invite people to Kiln Club" })).toBeTruthy();
  // The plan's defaults.
  expect(dialog().getByLabelText("Expires")).toHaveProperty("value", "seven_days");
  expect(dialog().getByLabelText("Max uses")).toHaveProperty("value", "unlimited");

  fireEvent.change(dialog().getByLabelText("Expires"), { target: { value: "one_day" } });
  fireEvent.change(dialog().getByLabelText("Max uses"), { target: { value: "10" } });
  fireEvent.click(dialog().getByRole("button", { name: "Create invite" }));

  const code = await dialog().findByLabelText("Invite code");
  expect(posts("/v1/servers/s9/invites").map((call) => call.body)).toEqual([
    { expires_in: "one_day", max_uses: 10 },
  ]);
  expect((code as HTMLInputElement).value).toMatch(/^code\d+$/);
  expect(dialog().getByText(/up to 10 uses/)).toBeTruthy();

  fireEvent.click(dialog().getByRole("button", { name: "Copy" }));
  expect(await dialog().findByRole("button", { name: "Copied" })).toBeTruthy();
  expect(copied).toEqual([(code as HTMLInputElement).value]);
});

test("an invite with the defaults lasts 7 days with no limit on uses", async () => {
  await startAsOwner();
  fireEvent.click(screen.getByRole("button", { name: "Invite people" }));
  fireEvent.click(dialog().getByRole("button", { name: "Create invite" }));
  await dialog().findByLabelText("Invite code");
  expect(posts("/v1/servers/s9/invites").map((call) => call.body)).toEqual([
    { expires_in: "seven_days" },
  ]);
  expect(dialog().getByText(/no limit on uses/)).toBeTruthy();

  fireEvent.click(dialog().getByRole("button", { name: "Create new invite" }));
  await waitFor(() => {
    expect(posts("/v1/servers/s9/invites")).toHaveLength(2);
  });
});

test("only the owner sees the invite controls", async () => {
  await startAsOwner();
  expect(screen.getByRole("button", { name: "Invite people" })).toBeTruthy();
  fireEvent.click(rail().getByRole("button", { name: "Fernwood Studio" }));
  expect(screen.queryByRole("button", { name: "Invite people" })).toBeNull();
});

test("an invite the server refuses says only the owner can create them", async () => {
  await start([kiln], ({ path }) =>
    path === "/v1/servers/s9/invites"
      ? failure(403, "forbidden", "Only the owner can create invites.")
      : undefined,
  );
  fireEvent.click(screen.getByRole("button", { name: "Invite people" }));
  fireEvent.click(dialog().getByRole("button", { name: "Create invite" }));
  expect(
    await dialog().findByText("Only the owner of the server can create invites."),
  ).toBeTruthy();
  expect(dialog().queryByLabelText("Invite code")).toBeNull();
});

/** An answer the test sends when it chooses, to play a slow API. */
function slowReply() {
  let answer: (response: Response) => void = () => {};
  const reply = new Promise<Response>((resolve) => {
    answer = resolve;
  });
  return { reply, answer };
}

const railNames = () =>
  rail()
    .getAllByRole("button")
    .map((button) => button.getAttribute("aria-label"));

test("a slow join reply does not undo what the gateway said meanwhile", async () => {
  const slow = slowReply();
  await start([kiln], ({ path }) => (path.endsWith("/accept") ? slow.reply : undefined));
  join("7Kq2fernwoodXa9b");
  // The gateway announces the server, and a new channel, before the API's reply arrives.
  send({ op: "SERVER_CREATE", d: fernwood });
  send({ op: "CHANNEL_CREATE", d: { server_id: "s1", channel: channel("c5", "design") } });
  await act(async () => {
    slow.answer(Response.json(fernwood));
    await slow.reply;
  });

  await screen.findByRole("heading", { name: "Fernwood Studio", level: 2 });
  const channels = within(screen.getByRole("navigation", { name: "Channels" }));
  expect(channels.getByRole("button", { name: "design" })).toBeTruthy();
  expect(railNames()).toEqual(["Kiln Club", "Fernwood Studio", "Add a server"]);
});

test("a slow join reply does not bring back a server deleted meanwhile", async () => {
  const slow = slowReply();
  await start([kiln], ({ path }) => (path.endsWith("/accept") ? slow.reply : undefined));
  join("7Kq2fernwoodXa9b");
  send({ op: "SERVER_CREATE", d: fernwood });
  send({ op: "SERVER_DELETE", d: { server_id: "s1" } });
  await act(async () => {
    slow.answer(Response.json(fernwood));
    await slow.reply;
  });

  await waitFor(() => {
    expect(screen.queryByRole("dialog")).toBeNull();
  });
  expect(railNames()).toEqual(["Kiln Club", "Add a server"]);
  expect(screen.getByRole("heading", { name: "Kiln Club", level: 2 })).toBeTruthy();
});

test("a new server stays open when a READY from before it arrives", async () => {
  await start([kiln], ({ path }) =>
    path === "/v1/servers" ? Response.json(fernwood, { status: 201 }) : undefined,
  );
  fireEvent.click(rail().getByRole("button", { name: "Add a server" }));
  fireEvent.change(dialog().getByLabelText("Server name"), {
    target: { value: "Fernwood Studio" },
  });
  fireEvent.click(dialog().getByRole("button", { name: "Create server" }));
  await screen.findByRole("heading", { name: "Fernwood Studio", level: 2 });

  // The connection drops, and the new one read the servers before the create was saved.
  act(() => {
    lastSocket().drop();
  });
  await waitFor(
    () => {
      expect(sockets).toHaveLength(2);
    },
    { timeout: 3000 },
  );
  act(() => {
    lastSocket().hello();
  });
  ready([kiln]);
  expect(screen.getByRole("heading", { name: "Fernwood Studio", level: 2 })).toBeTruthy();
  expect(railNames()).toEqual(["Kiln Club", "Fernwood Studio", "Add a server"]);

  // Then the gateway announces it, as it does for a READY read before the save.
  send({ op: "SERVER_CREATE", d: fernwood });
  expect(railNames()).toEqual(["Kiln Club", "Fernwood Studio", "Add a server"]);
});

test("a server the gateway announces is not kept after a later READY without it", async () => {
  await start([kiln], ({ path }) =>
    path === "/v1/servers" ? Response.json(fernwood, { status: 201 }) : undefined,
  );
  fireEvent.click(rail().getByRole("button", { name: "Add a server" }));
  fireEvent.change(dialog().getByLabelText("Server name"), {
    target: { value: "Fernwood Studio" },
  });
  fireEvent.click(dialog().getByRole("button", { name: "Create server" }));
  await screen.findByRole("heading", { name: "Fernwood Studio", level: 2 });
  // Once the gateway has confirmed it, READY decides again.
  send({ op: "SERVER_CREATE", d: fernwood });
  ready([kiln]);
  expect(railNames()).toEqual(["Kiln Club", "Add a server"]);
});

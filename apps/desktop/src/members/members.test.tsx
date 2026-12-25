import type { Member, Presence, ServerWithChannels } from "@murmur/protocol";
import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { endSession, keychainSettled } from "../http";
import type { Call } from "../testing/app";
import { calls, fakeApi, logInWith, ready, send, user } from "../testing/app";
import { lastSocket, fakeGateway } from "../testing/socket";
import { applyTheme } from "../theme";

afterEach(async () => {
  cleanup();
  endSession();
  await keychainSettled();
  clearMocks();
  vi.useRealTimers();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.unstubAllEnvs();
});

const fernwood: ServerWithChannels = {
  id: "s1",
  owner_id: "u2",
  name: "Fernwood Studio",
  channels: [{ id: "c1", type: "text", name: "general", topic: "" }],
};

const tidal: ServerWithChannels = {
  id: "s2",
  owner_id: "u1",
  name: "Tidal Lab",
  channels: [{ id: "c2", type: "text", name: "lab-notes", topic: "" }],
};

const member = (id: string, display_name: string, presence: Presence): Member => ({
  user: { id, username: display_name.toLowerCase(), display_name },
  presence,
});

const me = member(user.id, user.display_name, "online");

/** IDs that sort in the same order as their number, as the API sorts members. */
const memberId = (n: number) => `m${String(n).padStart(4, "0")}`;

/** Each server's members, lowest user ID first, as the API keeps them. */
let membersOf: Record<string, Member[]> = {};

/** Answers the member route in pages, as the API does. */
function memberPage(call: Call): Response | undefined {
  const match = /^\/v1\/servers\/([^/]+)\/members$/.exec(call.path);
  if (call.method !== "GET" || !match?.[1]) return undefined;
  const all = [...(membersOf[match[1]] ?? [])].sort((a, b) => a.user.id.localeCompare(b.user.id));
  const after = call.query.get("after");
  const limit = Number(call.query.get("limit") ?? 50);
  const rest = after ? all.filter((m) => m.user.id > after) : all;
  return Response.json({ members: rest.slice(0, limit) });
}

beforeEach(() => {
  // Presence waits for the backend, so it is switched off in the app until then.
  vi.stubEnv("VITE_PRESENCE", "on");
  applyTheme("dark");
  mockIPC((command) => (command === "load_sign_in" ? null : undefined));
  membersOf = {
    s1: [
      me,
      member("u2", "Mara Okonkwo", "online"),
      member("u3", "Priya Nair", "idle"),
      member("u4", "Bea Costa", "offline"),
    ],
    s2: [me],
  };
  fakeApi(memberPage);
  fakeGateway();
});

const memberList = () => within(screen.getByRole("complementary", { name: "Members" }));

/** The names in the member list, in order, with the group headings. */
function shownRows(): string[] {
  return memberList()
    .getAllByRole("listitem")
    .map((row) => row.getAttribute("aria-label") ?? row.textContent);
}

const memberCalls = (serverId: string) =>
  calls.filter((call) => call.path === `/v1/servers/${serverId}/members`);

test("the member list groups the server's members into Online and Offline, with counts", async () => {
  await logInWith([fernwood]);
  await waitFor(() => {
    expect(shownRows()).toEqual([
      "Online, 3",
      "Ada, online",
      "Mara Okonkwo, online",
      "Priya Nair, idle",
      "Offline, 1",
      "Bea Costa, offline",
    ]);
  });
  expect(memberList().getByRole("heading", { name: "Members" })).toBeTruthy();
  expect(memberList().getByText("4")).toBeTruthy();
  expect(screen.queryByText(/Organizers/)).toBeNull();
});

test("the header button hides the member list and shows it again", async () => {
  await logInWith([fernwood]);
  await screen.findByRole("listitem", { name: "Mara Okonkwo, online" });

  fireEvent.click(screen.getByRole("button", { name: "Hide member list" }));
  expect(screen.queryByRole("complementary", { name: "Members" })).toBeNull();

  fireEvent.click(screen.getByRole("button", { name: "Show member list" }));
  expect(memberList().getByRole("listitem", { name: "Mara Okonkwo, online" })).toBeTruthy();
});

test("the member list loads in pages, and each server's list loads when it opens", async () => {
  membersOf.s1 = Array.from({ length: 250 }, (_, n) =>
    member(memberId(n), `Person ${memberId(n)}`, n % 2 ? "online" : "offline"),
  );
  await logInWith([fernwood, tidal]);
  await screen.findByRole("listitem", { name: "Online, 125" });
  expect(memberList().getByText("250")).toBeTruthy();
  expect(
    memberCalls("s1").map((call) => [call.query.get("after"), call.query.get("limit")]),
  ).toEqual([
    [null, "100"],
    [memberId(99), "100"],
    [memberId(199), "100"],
  ]);
  expect(memberCalls("s2")).toHaveLength(0);

  fireEvent.click(screen.getByRole("button", { name: "Tidal Lab" }));
  await screen.findByRole("listitem", { name: "Ada, online" });
  expect(memberCalls("s2")).toHaveLength(1);

  // Going back shows the list already loaded.
  fireEvent.click(screen.getByRole("button", { name: "Fernwood Studio" }));
  expect(memberList().getByText("250")).toBeTruthy();
  expect(memberCalls("s1")).toHaveLength(3);
});

test("a long member list draws only the rows in view", async () => {
  membersOf.s1 = Array.from({ length: 1000 }, (_, n) =>
    member(memberId(n), `Person ${memberId(n)}`, "online"),
  );
  await logInWith([fernwood]);
  await screen.findByRole("listitem", { name: "Online, 1000" });
  expect(memberList().getByText("1000")).toBeTruthy();
  const rows = memberList().getAllByRole("listitem");
  expect(rows.length).toBeLessThan(100);
  expect(rows[1]?.getAttribute("aria-setsize")).toBe("1001");
});

test("presence, joins, leaves and name changes update the list live", async () => {
  await logInWith([fernwood]);
  await screen.findByRole("listitem", { name: "Bea Costa, offline" });

  send({ op: "PRESENCE_UPDATE", d: { user_id: "u4", presence: "online" } });
  send({ op: "PRESENCE_UPDATE", d: { user_id: "u2", presence: "offline" } });
  send({
    op: "MEMBER_JOIN",
    d: { server_id: "s1", member: member("u5", "Callum Reid", "idle") },
  });
  send({ op: "MEMBER_LEAVE", d: { server_id: "s1", user_id: "u3" } });
  send({
    op: "MEMBER_UPDATE",
    d: { server_id: "s1", user: { id: "u4", username: "bea", display_name: "Beatriz Costa" } },
  });
  // Events about another server leave this list alone.
  send({ op: "MEMBER_LEAVE", d: { server_id: "s2", user_id: "u4" } });

  expect(shownRows()).toEqual([
    "Online, 3",
    "Ada, online",
    "Beatriz Costa, online",
    "Callum Reid, idle",
    "Offline, 1",
    "Mara Okonkwo, offline",
  ]);
  expect(memberList().getByText("4")).toBeTruthy();
});

test("changes that arrive while the list loads are kept", async () => {
  let answerFirstPage: () => void = () => {};
  fakeApi((call) => {
    const page = memberPage(call);
    if (!page) return undefined;
    return new Promise((resolve) => {
      answerFirstPage = () => {
        resolve(page);
      };
    });
  });
  await logInWith([fernwood]);
  await waitFor(() => {
    expect(memberCalls("s1")).toHaveLength(1);
  });
  send({ op: "MEMBER_LEAVE", d: { server_id: "s1", user_id: "u2" } });
  send({ op: "PRESENCE_UPDATE", d: { user_id: "u4", presence: "idle" } });
  act(() => {
    answerFirstPage();
  });

  await screen.findByRole("listitem", { name: "Bea Costa, idle" });
  expect(memberList().queryByRole("listitem", { name: /Mara/ })).toBeNull();
});

test("a list that could not load can be loaded again", async () => {
  let failing = true;
  fakeApi((call) =>
    failing && memberPage(call)
      ? Response.json({ code: "internal_error", message: "Oops.", details: {} }, { status: 500 })
      : memberPage(call),
  );
  await logInWith([fernwood]);
  await memberList().findByText("The members could not be loaded.");
  failing = false;
  fireEvent.click(memberList().getByRole("button", { name: "Try again" }));
  await screen.findByRole("listitem", { name: "Mara Okonkwo, online" });
});

test("after the gateway starts a new session, the list loads again", async () => {
  await logInWith([fernwood]);
  await screen.findByRole("listitem", { name: "Bea Costa, offline" });
  vi.spyOn(Math, "random").mockReturnValue(0);
  vi.useFakeTimers();

  // The connection drops, and events are missed while it is down.
  act(() => {
    lastSocket().drop();
  });
  membersOf.s1 = [me, member("u4", "Bea Costa", "online")];
  act(() => {
    vi.advanceTimersByTime(1000);
  });
  vi.useRealTimers();
  act(() => {
    lastSocket().hello();
  });
  ready([fernwood]);

  await screen.findByRole("listitem", { name: "Bea Costa, online" });
  expect(memberList().queryByRole("listitem", { name: /Mara/ })).toBeNull();
  expect(memberCalls("s1")).toHaveLength(2);
});

const presenceSent = () =>
  lastSocket().sent.flatMap((frame) => (frame.op === "PRESENCE_UPDATE" ? [frame.d.presence] : []));

const userBar = () => within(screen.getByRole("region", { name: "You" }));

test("after 10 minutes without input the app reports idle, and online at the next input", async () => {
  // Time moves on by itself too, so that waiting for the screen still works.
  vi.useFakeTimers({ shouldAdvanceTime: true });
  await logInWith([fernwood]);
  await screen.findByRole("listitem", { name: "Ada, online" });
  expect(userBar().getByText("Online")).toBeTruthy();

  act(() => {
    vi.advanceTimersByTime(9 * 60_000);
  });
  fireEvent.pointerMove(document.body);
  act(() => {
    vi.advanceTimersByTime(9 * 60_000);
  });
  expect(presenceSent()).toEqual([]);

  act(() => {
    vi.advanceTimersByTime(60_000);
  });
  expect(presenceSent()).toEqual(["idle"]);
  expect(userBar().getByText("Idle")).toBeTruthy();
  expect(memberList().getByRole("listitem", { name: "Ada, idle" })).toBeTruthy();

  fireEvent.keyDown(document.body, { key: "a" });
  expect(presenceSent()).toEqual(["idle", "online"]);
  expect(userBar().getByText("Online")).toBeTruthy();
});

test("an idle app says so again after it connects again", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  vi.spyOn(Math, "random").mockReturnValue(0);
  await logInWith([fernwood]);
  act(() => {
    vi.advanceTimersByTime(10 * 60_000);
  });
  act(() => {
    lastSocket().drop();
  });
  expect(userBar().getByText("Connecting…")).toBeTruthy();
  act(() => {
    vi.advanceTimersByTime(1000);
  });
  act(() => {
    lastSocket().hello();
  });
  expect(presenceSent()).toEqual([]);
  ready([fernwood]);
  expect(lastSocket().ops()).toEqual(["IDENTIFY", "PRESENCE_UPDATE"]);
  expect(presenceSent()).toEqual(["idle"]);
  expect(userBar().getByText("Idle")).toBeTruthy();
});

test("the user bar shows the presence the gateway reports for the person", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  await logInWith([fernwood]);
  await screen.findByRole("listitem", { name: "Ada, online" });
  act(() => {
    vi.advanceTimersByTime(10 * 60_000);
  });
  expect(userBar().getByText("Idle")).toBeTruthy();
  // The person is active on another computer, so they are online.
  send({ op: "PRESENCE_UPDATE", d: { user_id: user.id, presence: "online" } });
  expect(userBar().getByText("Online")).toBeTruthy();
  expect(memberList().getByRole("listitem", { name: "Ada, online" })).toBeTruthy();
  // The user bar offers no way to set it by hand.
  expect(
    userBar()
      .getAllByRole("button")
      .map((button) => button.getAttribute("aria-label")),
  ).toEqual(["User settings"]);
});

test("input in the app shows the person online, whatever the gateway said before", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  await logInWith([fernwood]);
  await screen.findByRole("listitem", { name: "Ada, online" });
  act(() => {
    vi.advanceTimersByTime(10 * 60_000);
  });
  send({ op: "PRESENCE_UPDATE", d: { user_id: user.id, presence: "idle" } });
  expect(userBar().getByText("Idle")).toBeTruthy();

  // The gateway need not echo the person's own change back to them.
  fireEvent.keyDown(document.body, { key: "a" });
  expect(presenceSent()).toEqual(["idle", "online"]);
  expect(userBar().getByText("Online")).toBeTruthy();
  expect(memberList().getByRole("listitem", { name: "Ada, online" })).toBeTruthy();
});

test("until the backend has presence, the app leaves out the member list and reports nothing", async () => {
  vi.stubEnv("VITE_PRESENCE", undefined);
  vi.useFakeTimers({ shouldAdvanceTime: true });
  await logInWith([fernwood]);
  act(() => {
    vi.advanceTimersByTime(10 * 60_000);
  });
  expect(screen.queryByRole("complementary", { name: "Members" })).toBeNull();
  expect(screen.queryByRole("button", { name: /member list/ })).toBeNull();
  expect(userBar().getByText("Connected")).toBeTruthy();
  expect(presenceSent()).toEqual([]);
  expect(memberCalls("s1")).toHaveLength(0);
});

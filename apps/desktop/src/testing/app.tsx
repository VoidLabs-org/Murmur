import type { GatewayFrame, ServerWithChannels } from "@murmur/protocol";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, vi } from "vitest";

import { App } from "../App";
import { SessionProvider } from "../auth/session";
import { lastSocket, sockets } from "./socket";

export const user = { id: "u1", username: "ada", display_name: "Ada", email: "ada@example.com" };

export interface Call {
  method: string;
  path: string;
  /** The query string, such as `after` and `limit`. */
  query: URLSearchParams;
  authorization: string | null;
  body: unknown;
}

/** Answers a call the test cares about, or `undefined` to let the default answer it. */
export type Route = (call: Call) => Response | Promise<Response> | undefined;

/** Every call the app made to the API, oldest first. */
export let calls: Call[] = [];

/** The access token the fake API handed out last. */
export let accessToken = "access-1";

/**
 * Fakes the API: logging in works, refreshing hands out the next access token, and `route`
 * answers anything else. Calls that nobody answers get an empty 204.
 */
export function fakeApi(route: Route = () => undefined) {
  calls = [];
  accessToken = "access-1";
  let refreshes = 0;
  vi.stubGlobal("fetch", async (url: string, init: RequestInit = {}) => {
    const headers = new Headers(init.headers);
    const parsed = new URL(url);
    const call: Call = {
      method: init.method ?? "GET",
      path: parsed.pathname,
      query: parsed.searchParams,
      authorization: headers.get("Authorization"),
      body: typeof init.body === "string" ? JSON.parse(init.body) : undefined,
    };
    calls.push(call);
    if (call.path === "/v1/auth/login")
      return Response.json({ user, access_token: accessToken, refresh_token: "refresh-1" });
    if (call.path === "/v1/auth/refresh") {
      refreshes += 1;
      accessToken = `access-${refreshes + 1}`;
      return Response.json({
        access_token: accessToken,
        refresh_token: `refresh-${refreshes + 1}`,
      });
    }
    return (await route(call)) ?? new Response(null, { status: 204 });
  });
}

/** An error reply in the API's one JSON shape. */
export const failure = (status: number, code: string, message: string, details = {}) =>
  Response.json({ code, message, details }, { status });

let seq = 0;

/** Sends an event from the gateway, numbered as the gateway numbers them. */
export function send(frame: Omit<GatewayFrame, "seq">) {
  seq += 1;
  act(() => {
    lastSocket().receive({ ...frame, seq } as GatewayFrame);
  });
}

export function ready(servers: ServerWithChannels[]) {
  seq = 0;
  send({ op: "READY", d: { gateway_session_id: "g1", user, servers } });
}

/** Logs in and waits for the app to open its WebSocket. */
export async function logIn() {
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
export async function logInWith(servers: ServerWithChannels[]) {
  await logIn();
  act(() => {
    lastSocket().hello();
  });
  ready(servers);
}

/** Opens the user settings and clicks Log out there. */
export async function logOut() {
  fireEvent.click(await screen.findByRole("button", { name: "User settings" }));
  fireEvent.click(screen.getByRole("button", { name: "Log out" }));
}

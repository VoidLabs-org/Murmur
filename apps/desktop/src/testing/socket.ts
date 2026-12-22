import type { ClientFrame, GatewayFrame } from "@murmur/protocol";
import { vi } from "vitest";

/** Every socket the app opened, oldest first. */
export let sockets: FakeSocket[] = [];

/** Stands in for the browser's WebSocket, so tests play the gateway. */
export class FakeSocket {
  static readonly CONNECTING = 0;
  static readonly OPEN = 1;
  static readonly CLOSING = 2;
  static readonly CLOSED = 3;

  readyState = FakeSocket.CONNECTING;
  /** Frames the app sent, parsed. */
  sent: ClientFrame[] = [];
  onopen: ((event: Event) => void) | null = null;
  onmessage: ((event: MessageEvent<string>) => void) | null = null;
  onclose: ((event: CloseEvent) => void) | null = null;
  onerror: ((event: Event) => void) | null = null;

  constructor(readonly url: string) {
    sockets.push(this);
  }

  send(data: string): void {
    if (this.readyState !== FakeSocket.OPEN) throw new Error("send on a socket that is not open");
    this.sent.push(JSON.parse(data) as ClientFrame);
  }

  close(): void {
    if (this.readyState === FakeSocket.CLOSED) return;
    this.readyState = FakeSocket.CLOSED;
    this.onclose?.(new CloseEvent("close", { code: 1000 }));
  }

  // What the gateway does.

  open(): void {
    this.readyState = FakeSocket.OPEN;
    this.onopen?.(new Event("open"));
  }

  receive(frame: GatewayFrame): void {
    this.onmessage?.(new MessageEvent("message", { data: JSON.stringify(frame) }));
  }

  /** The gateway closes the connection, or it drops. */
  drop(code = 1006): void {
    this.readyState = FakeSocket.CLOSED;
    this.onclose?.(new CloseEvent("close", { code }));
  }

  /** The connection never opens, as when the gateway is down. */
  fail(): void {
    this.onerror?.(new Event("error"));
    this.drop(1006);
  }

  /** Opens and says hello, as the gateway does first. */
  hello(heartbeatMs = 45_000): void {
    this.open();
    this.receive({ op: "HELLO", seq: null, d: { heartbeat_interval_ms: heartbeatMs } });
  }

  /** The kinds of frame the app sent, in order. */
  ops(): string[] {
    return this.sent.map((frame) => frame.op);
  }
}

export function fakeGateway(): void {
  sockets = [];
  vi.stubGlobal("WebSocket", FakeSocket);
}

/** The socket the app opened last. */
export function lastSocket(): FakeSocket {
  const socket = sockets.at(-1);
  if (!socket) throw new Error("the app opened no WebSocket");
  return socket;
}

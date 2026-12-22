import type { ClientOp, GatewayFrame } from "@murmur/protocol";
import { CloseCode } from "@murmur/protocol";

import { currentAccessToken, renewAccessToken } from "../http";

const GATEWAY_URL = import.meta.env.VITE_GATEWAY_URL ?? "ws://127.0.0.1:8081";

/** Seconds to wait before each new try, so that an unreachable gateway is not hammered. */
const RETRY_SECONDS = [1, 2, 4, 8, 16, 30];

const BAD_TOKEN: number = CloseCode.BadToken;

export type GatewayStatus = "connecting" | "ready";

interface Listeners {
  /** Every frame except `HELLO` and `HEARTBEAT_ACK`. */
  onEvent: (frame: GatewayFrame) => void;
  onStatus: (status: GatewayStatus) => void;
}

/**
 * Opens the one WebSocket that serves every server, identifies with the access token and sends
 * heartbeats. When it drops, it connects again, waiting longer after each failure. Returns a
 * function that closes it for good.
 */
export function connectGateway({ onEvent, onStatus }: Listeners): () => void {
  let socket: WebSocket | null = null;
  let heartbeat: ReturnType<typeof setInterval> | undefined;
  let retry: ReturnType<typeof setTimeout> | undefined;
  let failures = 0;
  let lastSeq = 0;
  let closed = false;

  function open() {
    const token = currentAccessToken();
    if (closed || !token) return;
    onStatus("connecting");
    const ws = new WebSocket(`${GATEWAY_URL}/gateway?v=1`);
    socket = ws;

    const send = (op: ClientOp) => {
      if (ws.readyState === WebSocket.OPEN) ws.send(JSON.stringify({ ...op, seq: null }));
    };

    ws.onmessage = (event: MessageEvent<string>) => {
      let frame: GatewayFrame;
      try {
        frame = JSON.parse(event.data) as GatewayFrame;
      } catch {
        return;
      }
      if (frame.seq !== null) lastSeq = frame.seq;
      switch (frame.op) {
        case "HELLO":
          send({ op: "IDENTIFY", d: { token } });
          clearInterval(heartbeat);
          heartbeat = setInterval(() => {
            send({ op: "HEARTBEAT", d: { last_seq: lastSeq } });
          }, frame.d.heartbeat_interval_ms);
          return;
        case "HEARTBEAT_ACK":
          return;
        case "READY":
          failures = 0;
          onEvent(frame);
          onStatus("ready");
          return;
        default:
          onEvent(frame);
      }
    };

    ws.onclose = (event: CloseEvent) => {
      clearInterval(heartbeat);
      if (closed || socket !== ws) return;
      socket = null;
      onStatus("connecting");
      if (event.code === BAD_TOKEN) {
        // The access token expired: get a new one and identify again, at once the first time.
        // If the gateway keeps refusing, the waits grow as for any other failure.
        renewAccessToken(token).then(
          () => {
            if (failures > 0) {
              schedule(nextWait());
              return;
            }
            failures = 1;
            schedule(0);
          },
          () => {
            schedule(nextWait());
          },
        );
        return;
      }
      schedule(nextWait());
    };
  }

  function nextWait(): number {
    const seconds = RETRY_SECONDS[Math.min(failures, RETRY_SECONDS.length - 1)] ?? 30;
    failures += 1;
    // Up to a quarter more, so that many apps coming back online do not all connect at once.
    return seconds * 1000 * (1 + Math.random() / 4);
  }

  function schedule(ms: number) {
    clearTimeout(retry);
    retry = setTimeout(open, ms);
  }

  open();
  return () => {
    closed = true;
    clearTimeout(retry);
    clearInterval(heartbeat);
    socket?.close();
    socket = null;
  };
}

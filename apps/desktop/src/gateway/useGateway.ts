import type { ActivePresence, GatewayFrame, Presence, ServerWithChannels } from "@murmur/protocol";
import { useCallback, useEffect, useReducer, useRef, useState } from "react";

import { useSession } from "../auth/session";
import type { GatewayConnection, GatewayStatus } from "./connection";
import { connectGateway } from "./connection";
import type { Servers } from "./servers";
import { applyServerChange, initialServerState } from "./servers";

type Listener = (frame: GatewayFrame) => void;

/**
 * Connects to the gateway while mounted. Its events keep the server list up to date, and the
 * signed-in user too, so a name changed on another computer shows here at once. `activity` is
 * whether the person is active in this app, which the gateway hears of.
 */
export function useGateway(activity: ActivePresence): {
  servers: Servers;
  status: GatewayStatus;
  /**
   * The person's own presence, or null while not connected. Input in this app makes them online,
   * since any active connection does. While this app is idle, the gateway's word wins, since they
   * may be active on another computer.
   */
  presence: Presence | null;
  /** Shows a server the person just created or joined, before the gateway announces it. */
  addServer: (server: ServerWithChannels) => void;
  /** Calls `listener` with every event from now on. Returns a function that stops it. */
  subscribe: (listener: Listener) => () => void;
} {
  const [{ servers }, dispatch] = useReducer(applyServerChange, initialServerState);
  const [status, setStatus] = useState<GatewayStatus>("connecting");
  const listeners = useRef(new Set<Listener>());
  const connection = useRef<GatewayConnection | null>(null);
  // What the gateway last said about the person's own presence in this gateway session.
  const [reported, setReported] = useState<Presence | null>(null);

  const { user, updateUser } = useSession();
  // Read by the connection's listener, which outlives a render.
  const userId = useRef(user?.id);
  const latestActivity = useRef(activity);
  useEffect(() => {
    userId.current = user?.id;
    latestActivity.current = activity;
  });

  useEffect(() => {
    const opened = connectGateway({
      onEvent: (frame) => {
        if (frame.op === "USER_UPDATE") updateUser(frame.d);
        else if (frame.op === "READY") {
          updateUser(frame.d.user);
          setReported(null);
        } else if (frame.op === "PRESENCE_UPDATE" && frame.d.user_id === userId.current) {
          setReported(frame.d.presence);
        }
        dispatch(frame);
        for (const listener of listeners.current) listener(frame);
      },
      onStatus: setStatus,
    });
    opened.setPresence(latestActivity.current);
    connection.current = opened;
    return () => {
      opened.close();
      connection.current = null;
    };
  }, [updateUser]);

  useEffect(() => {
    connection.current?.setPresence(activity);
  }, [activity]);

  const addServer = useCallback((server: ServerWithChannels) => {
    dispatch({ op: "SERVER_ADDED", d: server });
  }, []);

  const subscribe = useCallback((listener: Listener) => {
    listeners.current.add(listener);
    return () => {
      listeners.current.delete(listener);
    };
  }, []);

  const presence =
    status !== "ready" ? null : activity === "online" ? "online" : (reported ?? "idle");

  return { servers, status, presence, addServer, subscribe };
}

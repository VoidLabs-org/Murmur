import type { ServerWithChannels } from "@murmur/protocol";
import { useCallback, useEffect, useReducer, useState } from "react";

import type { GatewayStatus } from "./connection";
import { connectGateway } from "./connection";
import type { Servers } from "./servers";
import { applyServerChange, initialServerState } from "./servers";

/** Connects to the gateway while mounted, and keeps the server list up to date from its events. */
export function useGateway(): {
  servers: Servers;
  status: GatewayStatus;
  /** Shows a server the person just created or joined, before the gateway announces it. */
  addServer: (server: ServerWithChannels) => void;
} {
  const [{ servers }, dispatch] = useReducer(applyServerChange, initialServerState);
  const [status, setStatus] = useState<GatewayStatus>("connecting");

  useEffect(() => connectGateway({ onEvent: dispatch, onStatus: setStatus }), []);

  const addServer = useCallback((server: ServerWithChannels) => {
    dispatch({ op: "SERVER_ADDED", d: server });
  }, []);

  return { servers, status, addServer };
}

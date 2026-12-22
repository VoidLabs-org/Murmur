import { useEffect, useReducer, useState } from "react";

import type { GatewayStatus } from "./connection";
import { connectGateway } from "./connection";
import type { Servers } from "./servers";
import { applyEvent } from "./servers";

/** Connects to the gateway while mounted, and keeps the server list up to date from its events. */
export function useGateway(): { servers: Servers; status: GatewayStatus } {
  const [servers, dispatch] = useReducer(applyEvent, null);
  const [status, setStatus] = useState<GatewayStatus>("connecting");

  useEffect(() => connectGateway({ onEvent: dispatch, onStatus: setStatus }), []);

  return { servers, status };
}

import type { ServerWithChannels } from "@murmur/protocol";
import { useCallback, useEffect, useReducer, useState } from "react";

import { useSession } from "../auth/session";
import type { GatewayStatus } from "./connection";
import { connectGateway } from "./connection";
import type { Servers } from "./servers";
import { applyServerChange, initialServerState } from "./servers";

/**
 * Connects to the gateway while mounted. Its events keep the server list up to date, and the
 * signed-in user too, so a name changed on another computer shows here at once.
 */
export function useGateway(): {
  servers: Servers;
  status: GatewayStatus;
  /** Shows a server the person just created or joined, before the gateway announces it. */
  addServer: (server: ServerWithChannels) => void;
} {
  const [{ servers }, dispatch] = useReducer(applyServerChange, initialServerState);
  const [status, setStatus] = useState<GatewayStatus>("connecting");

  const { updateUser } = useSession();

  useEffect(
    () =>
      connectGateway({
        onEvent: (frame) => {
          if (frame.op === "USER_UPDATE") updateUser(frame.d);
          else if (frame.op === "READY") updateUser(frame.d.user);
          dispatch(frame);
        },
        onStatus: setStatus,
      }),
    [updateUser],
  );

  const addServer = useCallback((server: ServerWithChannels) => {
    dispatch({ op: "SERVER_ADDED", d: server });
  }, []);

  return { servers, status, addServer };
}

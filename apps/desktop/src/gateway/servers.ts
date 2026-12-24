import type { Channel, GatewayFrame, ServerWithChannels } from "@murmur/protocol";

/** The person's servers and their channels, or `null` until the first `READY`. */
export type Servers = ServerWithChannels[] | null;

export interface ServerState {
  servers: Servers;
  /** Servers added over REST that the gateway has not announced yet, by ID. */
  unconfirmed: ReadonlySet<string>;
  /** Servers the gateway deleted, by ID, so that a late REST reply cannot bring one back. */
  deleted: ReadonlySet<string>;
}

export const initialServerState: ServerState = {
  servers: null,
  unconfirmed: new Set(),
  deleted: new Set(),
};

/**
 * A change to the server list: a gateway event, or `SERVER_ADDED` when the person created or
 * joined a server over REST. That one is not a gateway op: it shows the server before the gateway
 * announces it.
 */
export type ServerAction = GatewayFrame | { op: "SERVER_ADDED"; d: ServerWithChannels };

/**
 * Applies one change to the servers. The gateway decides, except that a server added over REST
 * stays until the gateway announces or deletes it: a `READY` read before it was saved leaves it
 * out, and the gateway announces it after that `READY`.
 */
export function applyServerChange(state: ServerState, action: ServerAction): ServerState {
  const { servers, unconfirmed, deleted } = state;
  switch (action.op) {
    case "SERVER_ADDED": {
      const added = action.d;
      // A reply that comes late must not undo what the gateway said in the meantime.
      if (servers === null || deleted.has(added.id) || servers.some((s) => s.id === added.id))
        return state;
      return {
        ...state,
        servers: [...servers, added],
        unconfirmed: including(unconfirmed, added.id),
      };
    }
    case "READY": {
      const kept = (servers ?? []).filter(
        (server) => unconfirmed.has(server.id) && !action.d.servers.some((s) => s.id === server.id),
      );
      return {
        servers: [...action.d.servers, ...kept],
        unconfirmed: new Set(kept.map((server) => server.id)),
        deleted: new Set(
          [...deleted].filter((id) => !action.d.servers.some((server) => server.id === id)),
        ),
      };
    }
    case "SERVER_CREATE":
      return {
        servers: applyEvent(servers, action),
        unconfirmed: excluding(unconfirmed, action.d.id),
        deleted: excluding(deleted, action.d.id),
      };
    case "SERVER_DELETE":
      return {
        servers: applyEvent(servers, action),
        unconfirmed: excluding(unconfirmed, action.d.server_id),
        deleted: including(deleted, action.d.server_id),
      };
    default: {
      const changed = applyEvent(servers, action);
      return changed === servers ? state : { ...state, servers: changed };
    }
  }
}

function including(ids: ReadonlySet<string>, id: string): ReadonlySet<string> {
  return ids.has(id) ? ids : new Set([...ids, id]);
}

function excluding(ids: ReadonlySet<string>, id: string): ReadonlySet<string> {
  if (!ids.has(id)) return ids;
  const rest = new Set(ids);
  rest.delete(id);
  return rest;
}

/** Applies one gateway event to the server list. Events that do not change it return it as is. */
function applyEvent(servers: Servers, frame: GatewayFrame): Servers {
  if (frame.op === "READY") return frame.d.servers;
  if (servers === null) return servers;

  switch (frame.op) {
    case "SERVER_CREATE":
      return addServer(servers, frame.d);
    case "SERVER_UPDATE": {
      const { id, name, owner_id } = frame.d;
      return updateServer(servers, id, (server) => ({ ...server, name, owner_id }));
    }
    case "SERVER_DELETE":
      return servers.filter((server) => server.id !== frame.d.server_id);
    case "CHANNEL_CREATE": {
      const { channel } = frame.d;
      return updateChannels(servers, frame.d.server_id, (channels) => [
        ...channels.filter((existing) => existing.id !== channel.id),
        channel,
      ]);
    }
    case "CHANNEL_UPDATE": {
      const { channel } = frame.d;
      return updateChannels(servers, frame.d.server_id, (channels) =>
        channels.map((existing) => (existing.id === channel.id ? channel : existing)),
      );
    }
    case "CHANNEL_DELETE": {
      const { channel_id } = frame.d;
      return updateChannels(servers, frame.d.server_id, (channels) =>
        channels.filter((existing) => existing.id !== channel_id),
      );
    }
    default:
      return servers;
  }
}

/** Adds a server at the end, or replaces it where it is if the list has it already. */
function addServer(servers: ServerWithChannels[], added: ServerWithChannels): ServerWithChannels[] {
  return servers.some((server) => server.id === added.id)
    ? updateServer(servers, added.id, () => added)
    : [...servers, added];
}

function updateServer(
  servers: ServerWithChannels[],
  id: string,
  change: (server: ServerWithChannels) => ServerWithChannels,
): ServerWithChannels[] {
  return servers.map((server) => (server.id === id ? change(server) : server));
}

function updateChannels(
  servers: ServerWithChannels[],
  serverId: string,
  change: (channels: Channel[]) => Channel[],
): ServerWithChannels[] {
  return updateServer(servers, serverId, (server) => ({
    ...server,
    channels: change(server.channels),
  }));
}

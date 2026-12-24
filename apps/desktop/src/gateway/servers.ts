import type { Channel, GatewayFrame, ServerWithChannels } from "@murmur/protocol";

/** The person's servers and their channels, or `null` until the first `READY`. */
export type Servers = ServerWithChannels[] | null;

/**
 * A change to the server list: a gateway event, or `SERVER_ADDED` when the person created or
 * joined a server over REST, which shows it before the gateway says so.
 */
export type ServerAction = GatewayFrame | { op: "SERVER_ADDED"; d: ServerWithChannels };

/** Applies one change to the server list. Events that do not change it return it as is. */
export function applyEvent(servers: Servers, frame: ServerAction): Servers {
  if (frame.op === "READY") return frame.d.servers;
  if (servers === null) return servers;

  switch (frame.op) {
    case "SERVER_ADDED":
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

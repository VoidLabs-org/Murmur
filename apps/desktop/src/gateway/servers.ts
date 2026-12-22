import type { Channel, GatewayFrame, ServerWithChannels } from "@murmur/protocol";

/** The person's servers and their channels, or `null` until the first `READY`. */
export type Servers = ServerWithChannels[] | null;

/** Applies one gateway event to the server list. Events that do not change it return it as is. */
export function applyEvent(servers: Servers, frame: GatewayFrame): Servers {
  if (frame.op === "READY") return frame.d.servers;
  if (servers === null) return servers;

  switch (frame.op) {
    case "SERVER_CREATE":
      return [...servers.filter((server) => server.id !== frame.d.id), frame.d];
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

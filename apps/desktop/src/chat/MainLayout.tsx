import { useState } from "react";

import { useGateway } from "../gateway/useGateway";
import { ChannelHeader } from "./ChannelHeader";
import { ChannelSidebar } from "./ChannelSidebar";
import { ChatNotice } from "./ChatNotice";
import { ServerRail } from "./ServerRail";
import { UserBar } from "./UserBar";

/** The signed-in app: server rail, channel sidebar and the open channel, as in `s04-main`. */
export function MainLayout() {
  const { servers, status } = useGateway();
  const [chosenServer, setChosenServer] = useState<string | null>(null);
  // The channel last opened in each server, so switching back returns to it.
  const [chosenChannels, setChosenChannels] = useState<Record<string, string>>({});

  // When the open server or channel is deleted, the first remaining one opens instead.
  const server = servers?.find((s) => s.id === chosenServer) ?? servers?.[0] ?? null;
  const chosenChannel = server ? chosenChannels[server.id] : undefined;
  const channel = server?.channels.find((c) => c.id === chosenChannel) ?? server?.channels[0];

  return (
    <div className="bg-rail flex h-screen gap-2 p-2">
      <ServerRail servers={servers} selectedId={server?.id ?? null} onSelect={setChosenServer} />
      <ChannelSidebar
        server={server}
        loading={servers === null}
        selectedId={channel?.id ?? null}
        onSelect={(id) => {
          if (server) setChosenChannels((chosen) => ({ ...chosen, [server.id]: id }));
        }}
        footer={<UserBar status={status} />}
      />
      <main className="rounded-panel border-border bg-chat flex min-w-0 flex-1 flex-col overflow-hidden border">
        {servers === null ? null : !server ? (
          <ChatNotice
            title="You are not in any server yet"
            body="Servers you create or join will show up here."
          />
        ) : !channel ? (
          <ChatNotice
            title="No channels yet"
            body={`${server.name} has no channels. When one is added, it will show up here.`}
          />
        ) : (
          <ChannelHeader channel={channel} />
        )}
      </main>
    </div>
  );
}

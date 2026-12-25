import { useEffect, useRef, useState } from "react";

import type { ServerWithChannels } from "@murmur/protocol";

import { useSession } from "../auth/session";
import { Button } from "../components/buttons";
import { IconButton } from "../components/IconButton";
import { presenceEnabled } from "../features";
import { useActivity } from "../gateway/useActivity";
import { useGateway } from "../gateway/useGateway";
import { MemberList } from "../members/MemberList";
import { useMembers } from "../members/useMembers";
import type { AddServerChoice } from "../servers/AddServerDialog";
import { AddServerDialog } from "../servers/AddServerDialog";
import { InviteDialog } from "../servers/InviteDialog";
import { UserSettings } from "../settings/UserSettings";
import { ChannelHeader } from "./ChannelHeader";
import { ChannelSidebar } from "./ChannelSidebar";
import { ChatNotice } from "./ChatNotice";
import { ServerRail } from "./ServerRail";
import { UserBar } from "./UserBar";

/** The signed-in app: server rail, channel sidebar and the open channel, as in `s04-main`. */
export function MainLayout() {
  const withPresence = presenceEnabled();
  const { servers, status, presence, addServer, subscribe } = useGateway(useActivity(withPresence));
  const { user } = useSession();
  // Which choice "Add a server" opens with, or null while it is closed.
  const [adding, setAdding] = useState<AddServerChoice | null>(null);
  // The server whose invite dialog is open. It closes if that server goes away.
  const [invitingTo, setInvitingTo] = useState<string | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);
  // What had focus when the settings opened, to give it back when they close.
  const settingsOpener = useRef<HTMLElement | null>(null);
  useEffect(() => {
    // After the commit, so the layout is no longer inert and can take focus.
    if (settingsOpen) return;
    settingsOpener.current?.focus();
    settingsOpener.current = null;
  }, [settingsOpen]);
  const [chosenServer, setChosenServer] = useState<string | null>(null);
  // The channel last opened in each server, so switching back returns to it.
  const [chosenChannels, setChosenChannels] = useState<Record<string, string>>({});

  // When the open server or channel is deleted, the first remaining one opens instead.
  const server = servers?.find((s) => s.id === chosenServer) ?? servers?.[0] ?? null;
  const chosenChannel = server ? chosenChannels[server.id] : undefined;
  const channel = server?.channels.find((c) => c.id === chosenChannel) ?? server?.channels[0];
  // Only the owner can create invites, so only they see the controls.
  const isOwner = server !== null && server.owner_id === user?.id;
  // The member list sits beside an open channel, and loads only while it shows.
  const [membersShown, setMembersShown] = useState(true);
  const showMembers = withPresence && membersShown && server !== null && channel !== undefined;
  const members = useMembers(subscribe, showMembers ? server.id : null);

  function openAdded(added: ServerWithChannels) {
    addServer(added);
    setChosenServer(added.id);
    setAdding(null);
  }

  return (
    <>
      {/* User settings cover the layout, so it stays connected but out of reach. */}
      <div
        className="bg-rail flex h-screen gap-2 p-2"
        inert={settingsOpen}
        aria-hidden={settingsOpen || undefined}
      >
        <ServerRail
          servers={servers}
          selectedId={server?.id ?? null}
          onSelect={setChosenServer}
          onAdd={() => {
            setAdding("create");
          }}
        />
        <ChannelSidebar
          server={server}
          loading={servers === null}
          selectedId={channel?.id ?? null}
          onSelect={(id) => {
            if (server) setChosenChannels((chosen) => ({ ...chosen, [server.id]: id }));
          }}
          headerAction={
            isOwner && (
              <IconButton
                icon="userPlus"
                label="Invite people"
                onClick={() => {
                  setInvitingTo(server.id);
                }}
              />
            )
          }
          footer={
            <UserBar
              connected={status === "ready"}
              presence={withPresence ? presence : undefined}
              onOpenSettings={() => {
                settingsOpener.current =
                  document.activeElement instanceof HTMLElement ? document.activeElement : null;
                setSettingsOpen(true);
              }}
            />
          }
        />
        <main className="rounded-panel border-border bg-chat flex min-w-0 flex-1 flex-col overflow-hidden border">
          {servers === null ? null : !server ? (
            <ChatNotice
              title="You are not in any server yet"
              body="Start a server for your community, or join one with an invite code."
            >
              <Button
                variant="secondary"
                onClick={() => {
                  setAdding("join");
                }}
              >
                Join with a code
              </Button>
              <Button
                variant="primary"
                onClick={() => {
                  setAdding("create");
                }}
              >
                Create a server
              </Button>
            </ChatNotice>
          ) : !channel ? (
            <ChatNotice
              title="No channels yet"
              body={`${server.name} has no channels. When one is added, it will show up here.`}
            />
          ) : (
            <ChannelHeader
              channel={channel}
              membersShown={membersShown}
              onToggleMembers={
                withPresence
                  ? () => {
                      setMembersShown((shown) => !shown);
                    }
                  : undefined
              }
            />
          )}
        </main>
        {showMembers && (
          <MemberList
            // Each server's list starts at its top.
            key={server.id}
            list={members.list}
            ownId={user?.id}
            ownPresence={presence}
            onRetry={members.retry}
          />
        )}
        {isOwner && invitingTo === server.id && (
          <InviteDialog
            server={server}
            onClose={() => {
              setInvitingTo(null);
            }}
          />
        )}
        {adding && (
          <AddServerDialog
            initialChoice={adding}
            onAdded={openAdded}
            onClose={() => {
              setAdding(null);
            }}
          />
        )}
      </div>
      {settingsOpen && (
        <UserSettings
          onClose={() => {
            setSettingsOpen(false);
          }}
        />
      )}
    </>
  );
}

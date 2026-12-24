import type { Channel, ServerWithChannels } from "@murmur/protocol";
import type { ReactNode } from "react";

/**
 * The server's name and its channels, as in `s04-main`. Channels are one flat list under
 * "Channels" until categories exist. `server` is null while loading or without servers.
 */
export function ChannelSidebar({
  server,
  loading,
  selectedId,
  onSelect,
  headerAction,
  footer,
}: {
  server: ServerWithChannels | null;
  loading: boolean;
  selectedId: string | null;
  onSelect: (id: string) => void;
  /** A button beside the server's name, such as "Invite people" for the owner. */
  headerAction?: ReactNode;
  /** The user bar, at the bottom. */
  footer: ReactNode;
}) {
  return (
    <aside className="rounded-panel border-border bg-sidebar flex w-62 flex-none flex-col overflow-hidden border">
      <div className="border-border flex h-14 flex-none items-center gap-2 border-b pr-3 pl-4">
        {server && (
          <h2 className="text-button min-w-0 flex-1 truncate font-semibold">{server.name}</h2>
        )}
        {server && headerAction}
        {loading && <span className="bg-surface-hover rounded-tag h-4 w-32" />}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-2 pt-1 pb-2">
        {server && (
          <nav aria-label="Channels">
            <h3 className="text-label text-muted mt-2 flex h-7 items-center px-2 font-semibold tracking-[.06em] uppercase">
              Channels
            </h3>
            {server.channels.map((channel) => (
              <ChannelButton
                key={channel.id}
                channel={channel}
                selected={channel.id === selectedId}
                onSelect={onSelect}
              />
            ))}
          </nav>
        )}
        {loading && <ChannelSkeletons />}
      </div>
      {footer}
    </aside>
  );
}

function ChannelButton({
  channel,
  selected,
  onSelect,
}: {
  channel: Channel;
  selected: boolean;
  onSelect: (id: string) => void;
}) {
  return (
    <button
      type="button"
      aria-current={selected ? "page" : undefined}
      onClick={() => {
        onSelect(channel.id);
      }}
      className={`rounded-panel flex h-8 w-full cursor-pointer items-center gap-2 px-2 text-left ${
        selected
          ? "bg-surface text-primary ring-border font-semibold ring-1 ring-inset"
          : "text-secondary hover:bg-surface-hover"
      }`}
    >
      <span
        aria-hidden="true"
        className={`text-heading w-4 text-center ${selected ? "text-accent" : "text-muted"}`}
      >
        #
      </span>
      <span className="min-w-0 flex-1 truncate">{channel.name}</span>
    </button>
  );
}

function ChannelSkeletons() {
  return (
    <div aria-hidden="true" className="mt-2 flex flex-col gap-3 px-2 pt-2">
      {["w-24", "w-36", "w-28", "w-32"].map((width) => (
        <span key={width} className={`bg-surface-hover rounded-tag h-3.5 ${width}`} />
      ))}
    </div>
  );
}

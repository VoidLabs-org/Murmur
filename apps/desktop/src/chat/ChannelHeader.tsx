import type { Channel } from "@murmur/protocol";

/** The channel's name and topic above the messages, as in `s04-main`. */
export function ChannelHeader({ channel }: { channel: Channel }) {
  return (
    <header className="border-border flex h-14 flex-none items-center gap-3 border-b px-4">
      <span aria-hidden="true" className="text-heading text-muted">
        #
      </span>
      <h1 className="text-button font-semibold">{channel.name}</h1>
      {channel.topic && (
        <>
          <span aria-hidden="true" className="bg-border h-4 w-px" />
          <p className="text-muted min-w-0 flex-1 truncate" title={channel.topic}>
            {channel.topic}
          </p>
        </>
      )}
    </header>
  );
}

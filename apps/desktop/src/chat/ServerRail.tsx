import type { ServerWithChannels } from "@murmur/protocol";

import { initials } from "../components/Avatar";
import { Icon } from "../components/Icon";
import { Logo } from "../components/Logo";

/** The column of server tiles on the left, as in `s04-main`. `servers` is null while loading. */
export function ServerRail({
  servers,
  selectedId,
  onSelect,
  onAdd,
}: {
  servers: ServerWithChannels[] | null;
  selectedId: string | null;
  onSelect: (id: string) => void;
  /** Opens "Add a server". */
  onAdd: () => void;
}) {
  return (
    <nav aria-label="Servers" className="flex w-16 flex-none flex-col items-center gap-2 pt-1">
      <span className="grid size-11 place-items-center">
        <Logo size={26} />
      </span>
      <span className="bg-border h-0.5 w-7 rounded-full" />
      {servers === null ? (
        <ServerTileSkeletons />
      ) : (
        <>
          {servers.map((server) => (
            <ServerTile
              key={server.id}
              server={server}
              selected={server.id === selectedId}
              onSelect={onSelect}
            />
          ))}
          <button
            type="button"
            aria-label="Add a server"
            title="Add a server"
            onClick={onAdd}
            className="rounded-tile border-muted text-muted hover:bg-surface-hover hover:text-primary grid size-11 flex-none cursor-pointer place-items-center border-[1.5px] border-dashed"
          >
            <Icon name="plus" size={18} />
          </button>
        </>
      )}
    </nav>
  );
}

function ServerTile({
  server,
  selected,
  onSelect,
}: {
  server: ServerWithChannels;
  selected: boolean;
  onSelect: (id: string) => void;
}) {
  return (
    <div className="relative flex w-16 justify-center">
      {selected && <span className="bg-accent absolute top-3 -left-2 h-5 w-1 rounded-r-tag" />}
      <button
        type="button"
        aria-label={server.name}
        aria-current={selected ? "page" : undefined}
        title={server.name}
        onClick={() => {
          onSelect(server.id);
        }}
        className={`grid size-11 cursor-pointer place-items-center border font-semibold ${
          selected
            ? "rounded-panel bg-accent text-accent-ink border-accent"
            : "rounded-tile bg-surface text-secondary border-border hover:bg-surface-hover"
        }`}
      >
        {initials(server.name)}
      </button>
    </div>
  );
}

function ServerTileSkeletons() {
  return (
    <div aria-busy="true" aria-label="Loading your servers" className="flex flex-col gap-2">
      {[0, 1, 2].map((n) => (
        <span key={n} className="rounded-tile bg-surface-hover size-11" />
      ))}
    </div>
  );
}

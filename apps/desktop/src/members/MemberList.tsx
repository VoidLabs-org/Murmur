import type { Member, Presence } from "@murmur/protocol";
import { useMemo } from "react";

import { Avatar } from "../components/Avatar";
import { Button } from "../components/buttons";
import { VirtualList } from "../components/VirtualList";
import type { MemberListState } from "./members";

/** Group headings and members are both this tall, so the list can be virtualized simply. */
const ROW_HEIGHT = 40;

type Row = { kind: "group"; title: string; count: number } | { kind: "member"; member: Member };

/**
 * The open server's members, grouped into Online and Offline as in `s04-main`. Idle members count
 * as online. There is no Organizers group until roles exist.
 */
export function MemberList({
  list,
  ownId,
  ownPresence,
  onRetry,
}: {
  /** Undefined until loading starts. */
  list: MemberListState | undefined;
  ownId: string | undefined;
  /** The person's own presence, as the user bar shows it, so that the two always agree. */
  ownPresence: Presence | null;
  onRetry: () => void;
}) {
  const loaded = list?.kind === "loaded" ? list.members : null;
  const members = useMemo(
    () =>
      loaded && ownPresence
        ? loaded.map((member) =>
            member.user.id === ownId && member.presence !== ownPresence
              ? { ...member, presence: ownPresence }
              : member,
          )
        : loaded,
    [loaded, ownId, ownPresence],
  );
  const rows = useMemo(() => (members ? groupRows(members) : []), [members]);

  return (
    <aside
      aria-label="Members"
      className="rounded-panel border-border bg-sidebar flex w-58 flex-none flex-col overflow-hidden border"
    >
      <div className="border-border flex h-14 flex-none items-center justify-between border-b px-4">
        <h2 className="text-button font-semibold">Members</h2>
        {members && <span className="text-muted text-small">{members.length}</span>}
      </div>
      {members ? (
        <VirtualList
          label="Members"
          items={rows}
          rowHeight={ROW_HEIGHT}
          rowKey={(row) => (row.kind === "group" ? `group:${row.title}` : row.member.user.id)}
          rowLabel={(row) =>
            row.kind === "group"
              ? `${row.title}, ${row.count}`
              : `${row.member.user.display_name}, ${row.member.presence}`
          }
          renderRow={(row) =>
            row.kind === "group" ? (
              <GroupHeading title={row.title} count={row.count} />
            ) : (
              <MemberRow member={row.member} />
            )
          }
          className="min-h-0 flex-1 px-2 pb-2"
        />
      ) : list?.kind === "failed" ? (
        <div className="flex flex-col items-start gap-3 p-4">
          <p className="text-muted">The members could not be loaded.</p>
          <Button variant="secondary" size="sm" onClick={onRetry}>
            Try again
          </Button>
        </div>
      ) : (
        <MemberSkeletons />
      )}
    </aside>
  );
}

/** Online first, then offline; each by name, as people look for one another by name. */
function groupRows(members: Member[]): Row[] {
  const byName = (a: Member, b: Member) =>
    a.user.display_name.localeCompare(b.user.display_name) || a.user.id.localeCompare(b.user.id);
  const online = members.filter((member) => member.presence !== "offline").sort(byName);
  const offline = members.filter((member) => member.presence === "offline").sort(byName);
  const rows: Row[] = [];
  for (const [title, group] of [
    ["Online", online],
    ["Offline", offline],
  ] as const) {
    if (group.length === 0) continue;
    rows.push({ kind: "group", title, count: group.length });
    for (const member of group) rows.push({ kind: "member", member });
  }
  return rows;
}

function GroupHeading({ title, count }: { title: string; count: number }) {
  return (
    <div className="flex h-10 items-end">
      <h3 className="text-label text-muted flex h-7 items-center px-2 font-semibold tracking-[.06em] uppercase">
        {title}, {count}
      </h3>
    </div>
  );
}

function MemberRow({ member }: { member: Member }) {
  const offline = member.presence === "offline";
  return (
    <div
      className={`rounded-panel hover:bg-surface-hover flex h-10 items-center gap-3 px-2 ${
        offline ? "text-muted" : "text-secondary"
      }`}
    >
      <span className={offline ? "opacity-55" : undefined}>
        <Avatar name={member.user.display_name} presence={member.presence} />
      </span>
      <span className="min-w-0 flex-1 truncate">{member.user.display_name}</span>
    </div>
  );
}

function MemberSkeletons() {
  return (
    <div aria-hidden="true" className="flex flex-col px-2 pt-3">
      {["w-24", "w-32", "w-20", "w-28"].map((width) => (
        <div key={width} className="flex h-10 items-center gap-3 px-2">
          <span className="bg-surface-hover size-8 rounded-full" />
          <span className={`bg-surface-hover rounded-tag h-3.5 ${width}`} />
        </div>
      ))}
    </div>
  );
}

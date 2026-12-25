import type { GatewayFrame, Member } from "@murmur/protocol";

/**
 * One server's member list. While it loads, the gateway's events wait in `pending`, so that a
 * page read before an event cannot undo it.
 */
export type MemberListState =
  | { kind: "loading"; load: number; pending: GatewayFrame[] }
  | { kind: "loaded"; members: Member[] }
  | { kind: "failed" };

/** The member lists the app holds, by server ID. A server that is not here is not loaded. */
export type MemberLists = Readonly<Record<string, MemberListState>>;

export type MemberAction =
  | GatewayFrame
  | { op: "LOAD_START"; serverId: string; load: number }
  | { op: "LOAD_DONE"; serverId: string; load: number; members: Member[] }
  | { op: "LOAD_FAILED"; serverId: string; load: number };

/**
 * Applies a gateway event or a step of loading. `READY` drops every list: the events that came
 * before it may be lost, so the lists load again.
 */
export function applyMemberChange(lists: MemberLists, action: MemberAction): MemberLists {
  switch (action.op) {
    case "READY":
      return {};
    case "LOAD_START":
      return { ...lists, [action.serverId]: { kind: "loading", load: action.load, pending: [] } };
    case "LOAD_DONE": {
      const list = lists[action.serverId];
      if (list?.kind !== "loading" || list.load !== action.load) return lists;
      const members = list.pending.reduce(
        (current, frame) => applyEvent(action.serverId, current, frame),
        action.members,
      );
      return { ...lists, [action.serverId]: { kind: "loaded", members } };
    }
    case "LOAD_FAILED": {
      const list = lists[action.serverId];
      if (list?.kind !== "loading" || list.load !== action.load) return lists;
      return { ...lists, [action.serverId]: { kind: "failed" } };
    }
    case "SERVER_DELETE": {
      const { server_id } = action.d;
      if (!(server_id in lists)) return lists;
      return Object.fromEntries(Object.entries(lists).filter(([id]) => id !== server_id));
    }
    default: {
      if (!changesMembers(action)) return lists;
      let changed = false;
      const next: Record<string, MemberListState> = {};
      for (const [serverId, list] of Object.entries(lists)) {
        next[serverId] = list;
        if (list.kind === "loading") {
          next[serverId] = { ...list, pending: [...list.pending, action] };
          changed = true;
        } else if (list.kind === "loaded") {
          const members = applyEvent(serverId, list.members, action);
          if (members !== list.members) {
            next[serverId] = { kind: "loaded", members };
            changed = true;
          }
        }
      }
      return changed ? next : lists;
    }
  }
}

function changesMembers(frame: GatewayFrame): boolean {
  switch (frame.op) {
    case "PRESENCE_UPDATE":
    case "MEMBER_JOIN":
    case "MEMBER_LEAVE":
    case "MEMBER_UPDATE":
    case "USER_UPDATE":
      return true;
    default:
      return false;
  }
}

/** Applies one event to one server's members. Events that do not change them return them as is. */
function applyEvent(serverId: string, members: Member[], frame: GatewayFrame): Member[] {
  switch (frame.op) {
    case "PRESENCE_UPDATE": {
      const { user_id, presence } = frame.d;
      return update(members, user_id, (member) =>
        member.presence === presence ? member : { ...member, presence },
      );
    }
    case "MEMBER_JOIN": {
      if (frame.d.server_id !== serverId) return members;
      const joined = frame.d.member;
      return [...members.filter((member) => member.user.id !== joined.user.id), joined];
    }
    case "MEMBER_LEAVE": {
      if (frame.d.server_id !== serverId) return members;
      const { user_id } = frame.d;
      return members.some((member) => member.user.id === user_id)
        ? members.filter((member) => member.user.id !== user_id)
        : members;
    }
    case "MEMBER_UPDATE": {
      if (frame.d.server_id !== serverId) return members;
      const { user } = frame.d;
      return update(members, user.id, (member) => ({ ...member, user }));
    }
    case "USER_UPDATE": {
      const { id, username, display_name } = frame.d;
      return update(members, id, (member) => ({
        ...member,
        user: { id, username, display_name },
      }));
    }
    default:
      return members;
  }
}

function update(members: Member[], userId: string, change: (member: Member) => Member): Member[] {
  const current = members.find((member) => member.user.id === userId);
  if (!current) return members;
  const updated = change(current);
  return updated === current
    ? members
    : members.map((member) => (member === current ? updated : member));
}

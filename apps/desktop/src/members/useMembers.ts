import type { GatewayFrame, Member, MemberList } from "@murmur/protocol";
import { useCallback, useEffect, useReducer, useRef } from "react";

import { request } from "../http";
import type { MemberListState } from "./members";
import { applyMemberChange } from "./members";

/** The most the member route gives at once. */
const PAGE_SIZE = 100;

/** A server holds at most this many members, so loading stops there whatever the API says. */
const MAX_MEMBERS = 1000;

/**
 * Loads the members of `serverId` in pages, and keeps every list it has loaded up to date with the
 * gateway's events. `null` loads nothing, as while the member list is hidden.
 */
export function useMembers(
  subscribe: (listener: (frame: GatewayFrame) => void) => () => void,
  serverId: string | null,
): { list: MemberListState | undefined; retry: () => void } {
  const [lists, dispatch] = useReducer(applyMemberChange, {});
  const loads = useRef(0);

  useEffect(() => subscribe(dispatch), [subscribe]);

  const start = useCallback((id: string) => {
    loads.current += 1;
    const load = loads.current;
    dispatch({ op: "LOAD_START", serverId: id, load });
    loadAll(id).then(
      (members) => {
        dispatch({ op: "LOAD_DONE", serverId: id, load, members });
      },
      () => {
        dispatch({ op: "LOAD_FAILED", serverId: id, load });
      },
    );
  }, []);

  const list = serverId === null ? undefined : lists[serverId];
  const missing = serverId !== null && list === undefined;
  useEffect(() => {
    if (missing) start(serverId);
  }, [missing, serverId, start]);

  const retry = useCallback(() => {
    if (serverId !== null) start(serverId);
  }, [serverId, start]);

  return { list, retry };
}

async function loadAll(serverId: string): Promise<Member[]> {
  const all: Member[] = [];
  let after: string | undefined;
  for (;;) {
    const query = new URLSearchParams({ limit: String(PAGE_SIZE) });
    if (after) query.set("after", after);
    const { members } = await request<MemberList>(
      "GET",
      `/v1/servers/${serverId}/members?${query.toString()}`,
    );
    all.push(...members);
    const last = members.at(-1);
    if (!last || members.length < PAGE_SIZE || all.length >= MAX_MEMBERS) return all;
    after = last.user.id;
  }
}

import { useSession } from "../auth/session";
import { Avatar } from "../components/Avatar";
import { IconButton } from "../components/IconButton";
import type { Presence } from "@murmur/protocol";

const PRESENCE_TEXT: Record<Presence, string> = {
  online: "Online",
  idle: "Idle",
  offline: "Offline",
};

/**
 * Who is signed in and their presence, at the bottom of the sidebar, as in `s04-main`. Presence is
 * set automatically, so there is no control for it. Without `presence`, while it is switched off,
 * the bar says whether the app is connected instead.
 */
export function UserBar({
  connected,
  presence,
  onOpenSettings,
}: {
  connected: boolean;
  /** Null while not connected. */
  presence?: Presence | null;
  onOpenSettings: () => void;
}) {
  const { user } = useSession();
  if (!user) return null;
  return (
    <section
      aria-label="You"
      className="bg-rail border-border flex h-14 flex-none items-center gap-2 border-t pr-2 pl-3"
    >
      <Avatar
        name={user.display_name}
        presence={presence === undefined ? undefined : (presence ?? "offline")}
        surface="rail"
      />
      <div className="min-w-0 flex-1 leading-4">
        <p className="text-field-label truncate leading-4 font-semibold">{user.display_name}</p>
        <p className="text-muted text-label truncate">
          {!connected ? "Connecting…" : presence ? PRESENCE_TEXT[presence] : "Connected"}
        </p>
      </div>
      <IconButton icon="settings" label="User settings" onClick={onOpenSettings} />
    </section>
  );
}

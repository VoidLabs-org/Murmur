import { useSession } from "../auth/session";
import { Avatar } from "../components/Avatar";
import { IconButton } from "../components/IconButton";
import type { GatewayStatus } from "../gateway/connection";

/** Who is signed in, at the bottom of the sidebar, as in `s04-main`. */
export function UserBar({
  status,
  onOpenSettings,
}: {
  status: GatewayStatus;
  onOpenSettings: () => void;
}) {
  const { user } = useSession();
  if (!user) return null;
  return (
    <section
      aria-label="You"
      className="bg-rail border-border flex h-14 flex-none items-center gap-2 border-t pr-2 pl-3"
    >
      <Avatar name={user.display_name} />
      <div className="min-w-0 flex-1 leading-4">
        <p className="text-field-label truncate leading-4 font-semibold">{user.display_name}</p>
        <p className="text-muted text-label truncate">
          {status === "ready" ? "Connected" : "Connecting…"}
        </p>
      </div>
      <IconButton icon="settings" label="User settings" onClick={onOpenSettings} />
    </section>
  );
}

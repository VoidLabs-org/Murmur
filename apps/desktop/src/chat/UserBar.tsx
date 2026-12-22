import { useState } from "react";

import { describeFailure } from "../auth/errors";
import { useSession } from "../auth/session";
import { Avatar } from "../components/Avatar";
import { FormError } from "../components/FormError";
import { IconButton } from "../components/IconButton";
import { ThemeToggle } from "../components/ThemeToggle";
import type { GatewayStatus } from "../gateway/connection";
import { ApiError } from "../http";

/** Who is signed in, at the bottom of the sidebar, as in `s04-main`. */
export function UserBar({ status }: { status: GatewayStatus }) {
  const { user, logout } = useSession();
  const [failure, setFailure] = useState<string | null>(null);

  async function logOut() {
    setFailure(null);
    try {
      await logout();
    } catch (error) {
      const offline = error instanceof ApiError && error.status === 0;
      const kept = offline
        ? " This computer will not keep you signed in after you close Murmur."
        : "";
      setFailure(`You are still signed in. ${describeFailure(error)}${kept}`);
    }
  }

  if (!user) return null;
  return (
    <div className="flex-none">
      {failure && (
        <div className="px-2 pb-2">
          <FormError message={failure} />
        </div>
      )}
      <div className="bg-rail border-border flex h-14 items-center gap-2 border-t pr-2 pl-3">
        <Avatar name={user.display_name} />
        <div className="min-w-0 flex-1 leading-4">
          <p className="text-field-label truncate leading-4 font-semibold">{user.display_name}</p>
          <p className="text-muted text-label truncate">
            {status === "ready" ? "Connected" : "Connecting…"}
          </p>
        </div>
        <ThemeToggle />
        <IconButton icon="logOut" label="Log out" onClick={() => void logOut()} />
      </div>
    </div>
  );
}

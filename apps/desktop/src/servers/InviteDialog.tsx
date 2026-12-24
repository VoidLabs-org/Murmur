import type {
  CreateInviteRequest,
  Invite,
  InviteExpiry,
  ServerWithChannels,
} from "@murmur/protocol";
import { useState } from "react";

import { describeFailure } from "../auth/errors";
import { Button } from "../components/buttons";
import { Dialog } from "../components/Dialog";
import { Field } from "../components/Field";
import { FormError } from "../components/FormError";
import { Icon } from "../components/Icon";
import { Select } from "../components/Select";
import { ApiError, request } from "../http";

type MaxUses = "1" | "10" | "100" | "unlimited";

// The plan's choices. The first-listed defaults are 7 days and unlimited uses.
const EXPIRIES: { value: InviteExpiry; label: string }[] = [
  { value: "one_day", label: "After 1 day" },
  { value: "seven_days", label: "After 7 days" },
  { value: "never", label: "Never" },
];
const MAX_USES: { value: MaxUses; label: string }[] = [
  { value: "1", label: "1 use" },
  { value: "10", label: "10 uses" },
  { value: "100", label: "100 uses" },
  { value: "unlimited", label: "No limit" },
];

/**
 * Makes invite codes for a server, as the "Invites" card in `s09-srv-roles`. Only for the owner.
 * Each "Create invite" makes a new code; the last one shows, with a button that copies it.
 */
export function InviteDialog({
  server,
  onClose,
}: {
  server: ServerWithChannels;
  onClose: () => void;
}) {
  const [expiry, setExpiry] = useState<InviteExpiry>("seven_days");
  const [maxUses, setMaxUses] = useState<MaxUses>("unlimited");
  const [invite, setInvite] = useState<Invite | null>(null);
  const [copied, setCopied] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function create() {
    setFailure(null);
    setBusy(true);
    try {
      const body: CreateInviteRequest = { expires_in: expiry };
      if (maxUses !== "unlimited") body.max_uses = Number(maxUses);
      const created = await request<Invite>("POST", `/v1/servers/${server.id}/invites`, { body });
      setInvite(created);
      setCopied(false);
    } catch (error) {
      setFailure(
        error instanceof ApiError && error.code === "forbidden"
          ? "Only the owner of the server can create invites."
          : describeFailure(error),
      );
    } finally {
      setBusy(false);
    }
  }

  async function copy(code: string) {
    setFailure(null);
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
    } catch {
      setFailure("Murmur could not copy the code. Select it and copy it yourself.");
    }
  }

  return (
    <Dialog
      title={`Invite people to ${server.name}`}
      description="Share a code. People paste it under Add a server to join."
      onClose={onClose}
    >
      <div className="flex flex-col gap-4">
        {invite && (
          <Field
            label="Invite code"
            readOnly
            value={invite.code}
            hint={<p className="text-muted text-small">{describeInvite(invite)}</p>}
            onFocus={(event) => {
              event.target.select();
            }}
            action={
              <Button variant="primary" size="sm" onClick={() => void copy(invite.code)}>
                <Icon name={copied ? "check" : "copy"} size={14} />
                {copied ? "Copied" : "Copy"}
              </Button>
            }
          />
        )}
        <div className="flex gap-3">
          <Select label="Expires" options={EXPIRIES} value={expiry} onChange={setExpiry} />
          <Select label="Max uses" options={MAX_USES} value={maxUses} onChange={setMaxUses} />
        </div>
        <FormError message={failure} />
        <div className="flex justify-end gap-2">
          <Button variant="ghost" onClick={onClose}>
            Done
          </Button>
          <Button
            variant={invite ? "secondary" : "primary"}
            disabled={busy}
            onClick={() => void create()}
          >
            {invite ? "Create new invite" : "Create invite"}
          </Button>
        </div>
      </div>
    </Dialog>
  );
}

/** For example "Expires 25 Dec 2026, 12:00 · up to 10 uses". */
function describeInvite(invite: Invite): string {
  const expires =
    invite.expires_at_ms === null
      ? "Never expires"
      : `Expires ${new Date(invite.expires_at_ms).toLocaleString(undefined, {
          dateStyle: "medium",
          timeStyle: "short",
        })}`;
  const uses =
    invite.max_uses === null
      ? "no limit on uses"
      : `up to ${invite.max_uses} ${invite.max_uses === 1 ? "use" : "uses"}`;
  return `${expires} · ${uses}`;
}

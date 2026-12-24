import type { ServerWithChannels } from "@murmur/protocol";
import type { SyntheticEvent } from "react";
import { useState } from "react";

import { Button } from "../components/buttons";
import { Field } from "../components/Field";
import { FormError } from "../components/FormError";
import { ApiError, request } from "../http";
import { describeServerFailure } from "./errors";

/**
 * Joins a server with a pasted invite code. `onJoined` gets the server, also when the person was
 * in it already.
 */
export function JoinServerForm({
  onJoined,
  onCancel,
}: {
  onJoined: (server: ServerWithChannels) => void;
  onCancel: () => void;
}) {
  const [code, setCode] = useState("");
  const [codeError, setCodeError] = useState<string | undefined>();
  const [failure, setFailure] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function submit(event: SyntheticEvent) {
    event.preventDefault();
    setFailure(null);
    // A pasted code often brings spaces or a line break with it.
    const trimmed = code.trim();
    if (!trimmed) {
      setCodeError("Enter the invite code you were sent.");
      return;
    }
    setCodeError(undefined);
    setBusy(true);
    try {
      const path = `/v1/invites/${encodeURIComponent(trimmed)}/accept`;
      onJoined(await request<ServerWithChannels>("POST", path));
    } catch (error) {
      setBusy(false);
      const message = describeServerFailure(error, "join");
      if (error instanceof ApiError && error.code === "invalid_invite") setCodeError(message);
      else setFailure(message);
    }
  }

  return (
    <form noValidate onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
      <Field
        label="Invite code"
        icon="key"
        placeholder="Paste the code you were sent"
        autoFocus
        autoComplete="off"
        spellCheck={false}
        value={code}
        error={codeError}
        onChange={(event) => {
          setCode(event.target.value);
        }}
      />
      <FormError message={failure} />
      <div className="flex justify-end gap-2">
        <Button variant="ghost" onClick={onCancel}>
          Cancel
        </Button>
        <Button variant="primary" type="submit" disabled={busy}>
          Join server
        </Button>
      </div>
    </form>
  );
}

import type { CreateServerRequest, ServerWithChannels } from "@murmur/protocol";
import type { SyntheticEvent } from "react";
import { useState } from "react";

import { Button } from "../components/buttons";
import { Field } from "../components/Field";
import { FormError } from "../components/FormError";
import { ApiError, request } from "../http";
import { describeServerFailure } from "./errors";

/** The plan's limit on server names, in characters. */
const MAX_NAME = 100;

/** Names and creates a server. `onCreated` gets it, with its `general` channel. */
export function CreateServerForm({
  onCreated,
  onCancel,
}: {
  onCreated: (server: ServerWithChannels) => void;
  onCancel: () => void;
}) {
  const [name, setName] = useState("");
  const [nameError, setNameError] = useState<string | undefined>();
  const [failure, setFailure] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function submit(event: SyntheticEvent) {
    event.preventDefault();
    setFailure(null);
    const trimmed = name.trim();
    if (!trimmed) {
      setNameError("Enter a name for the server.");
      return;
    }
    // Counted in code points, as the server counts characters, so most emoji count once.
    if (Array.from(trimmed).length > MAX_NAME) {
      setNameError(`Use at most ${MAX_NAME} characters.`);
      return;
    }
    setNameError(undefined);
    setBusy(true);
    try {
      const body: CreateServerRequest = { name: trimmed };
      onCreated(await request<ServerWithChannels>("POST", "/v1/servers", { body }));
    } catch (error) {
      setBusy(false);
      const fieldError = error instanceof ApiError ? error.details.name : undefined;
      if (fieldError) setNameError(fieldError);
      else setFailure(describeServerFailure(error, "create"));
    }
  }

  return (
    <form noValidate onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
      <Field
        label="Server name"
        placeholder="Fernwood Studio"
        autoFocus
        value={name}
        error={nameError}
        onChange={(event) => {
          setName(event.target.value);
        }}
      />
      <FormError message={failure} />
      <div className="flex justify-end gap-2">
        <Button variant="ghost" onClick={onCancel}>
          Cancel
        </Button>
        <Button variant="primary" type="submit" disabled={busy}>
          Create server
        </Button>
      </div>
    </form>
  );
}

import type { ServerWithChannels } from "@murmur/protocol";
import { useState } from "react";

import { Dialog } from "../components/Dialog";
import { SegmentedControl } from "../components/SegmentedControl";
import { CreateServerForm } from "./CreateServerForm";
import { JoinServerForm } from "./JoinServerForm";

export type AddServerChoice = "create" | "join";

const CHOICES: { value: AddServerChoice; label: string }[] = [
  { value: "create", label: "Create a server" },
  { value: "join", label: "Join with a code" },
];

/** "Add a server": create one, or join one with an invite code. `onAdded` gets the server. */
export function AddServerDialog({
  initialChoice,
  onAdded,
  onClose,
}: {
  initialChoice: AddServerChoice;
  onAdded: (server: ServerWithChannels) => void;
  onClose: () => void;
}) {
  const [choice, setChoice] = useState(initialChoice);
  return (
    <Dialog
      title="Add a server"
      description="Start a server for your community, or join one with an invite code."
      onClose={onClose}
    >
      <div className="flex flex-col gap-4">
        <SegmentedControl
          label="How to add a server"
          options={CHOICES}
          value={choice}
          onChange={setChoice}
        />
        {choice === "create" ? (
          <CreateServerForm onCreated={onAdded} onCancel={onClose} />
        ) : (
          <JoinServerForm onJoined={onAdded} onCancel={onClose} />
        )}
      </div>
    </Dialog>
  );
}

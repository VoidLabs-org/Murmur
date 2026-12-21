import { useState } from "react";

import type { FieldProps } from "./Field";
import { Field } from "./Field";
import { Icon } from "./Icon";

/** A password field with a button that shows what was typed. */
export function PasswordField(props: Omit<FieldProps, "icon" | "action" | "type">) {
  const [shown, setShown] = useState(false);
  return (
    <Field
      {...props}
      icon="lock"
      type={shown ? "text" : "password"}
      action={
        <button
          type="button"
          aria-label={shown ? "Hide password" : "Show password"}
          onClick={() => {
            setShown(!shown);
          }}
          className="rounded-panel text-muted hover:bg-surface-hover hover:text-primary -mr-1.5 grid size-7 cursor-pointer place-items-center"
        >
          <Icon name={shown ? "eyeOff" : "eye"} />
        </button>
      }
    />
  );
}

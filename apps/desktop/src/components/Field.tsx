import type { ReactNode } from "react";
import { useId } from "react";

import type { IconName } from "./Icon";
import { Icon } from "./Icon";

export type FieldProps = {
  label: string;
  icon?: IconName;
  error?: string;
  hint?: ReactNode;
  /** A button at the end of the field. */
  action?: ReactNode;
} & React.InputHTMLAttributes<HTMLInputElement>;

export function Field({ label, icon, error, hint, action, ...input }: FieldProps) {
  const id = useId();
  const errorId = `${id}-error`;
  const hintId = `${id}-hint`;
  const describedBy = [error && errorId, hint && hintId].filter(Boolean).join(" ");
  return (
    <div>
      <label htmlFor={id} className="text-secondary text-field-label mb-1.5 block font-semibold">
        {label}
      </label>
      <div
        className={`rounded-panel bg-field focus-within:border-accent focus-within:ring-accent-soft flex h-10 items-center gap-2 border px-3 focus-within:ring-3 ${
          error ? "border-danger" : "border-border"
        }`}
      >
        {icon && (
          <span className="text-muted">
            <Icon name={icon} />
          </span>
        )}
        <input
          id={id}
          aria-invalid={error ? true : undefined}
          aria-describedby={describedBy || undefined}
          className="placeholder:text-muted h-full min-w-0 flex-1 bg-transparent outline-none"
          {...input}
        />
        {action}
      </div>
      {error && (
        <div
          id={errorId}
          role="alert"
          className="text-danger text-small mt-1.5 flex items-center gap-1.5"
        >
          <Icon name="warning" size={14} />
          <span>{error}</span>
        </div>
      )}
      {hint && (
        <div id={hintId} className="mt-2">
          {hint}
        </div>
      )}
    </div>
  );
}

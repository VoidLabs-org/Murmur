import type { ReactNode } from "react";
import { useId, useState } from "react";

import type { IconName } from "../Icon";
import { Icon } from "../Icon";
import { Logo } from "../Logo";

export function AuthLayout({
  title,
  subtitle,
  children,
}: {
  title: string;
  subtitle: string;
  children: ReactNode;
}) {
  return (
    <main className="bg-chat flex h-screen">
      <BrandPanel />
      {/* The form keeps its width in a small window, and the brand panel gives way. */}
      <div className="flex min-w-[464px] flex-1 overflow-y-auto p-8">
        <section className="m-auto w-full max-w-[400px]">
          <h1 className="text-headline font-bold tracking-[-0.01em]">{title}</h1>
          <p className="text-muted mt-1.5">{subtitle}</p>
          {children}
        </section>
      </div>
    </main>
  );
}

function BrandPanel() {
  return (
    <div className="bg-rail border-border flex w-[560px] min-w-0 flex-col justify-between overflow-hidden border-r p-14">
      <div className="flex items-center gap-3">
        <Logo size={32} />
        <span className="text-wordmark font-bold tracking-[-0.01em]">Murmur</span>
      </div>
      <div>
        <h2 className="text-display font-bold tracking-[-0.02em]">
          Conversation,
          <br />
          without the noise.
        </h2>
        <p className="text-secondary text-heading mt-4 max-w-[400px]">
          Servers, direct messages and AI catch-ups in one calm desktop app.
        </p>
      </div>
      <SoundBars />
    </div>
  );
}

// The top and opacity of each bar in the design's 374 by 180 drawing. All end at y = 170.
const BARS = [
  [140, 0.18],
  [108, 0.39],
  [60, 0.25],
  [94, 0.46],
  [20, 0.32],
  [74, 0.18],
  [118, 0.39],
  [42, 0.25],
  [100, 0.46],
  [132, 0.32],
  [152, 0.18],
] as const;

function SoundBars() {
  return (
    <svg
      width="374"
      height="180"
      viewBox="0 0 374 180"
      fill="currentColor"
      aria-hidden="true"
      className="text-accent flex-none"
    >
      {BARS.map(([top, opacity], index) => (
        <rect
          key={index}
          x={index * 34}
          y={top}
          width="18"
          height={170 - top}
          rx="9"
          opacity={opacity}
        />
      ))}
    </svg>
  );
}

type FieldProps = {
  label: string;
  icon: IconName;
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
        <span className="text-muted">
          <Icon name={icon} />
        </span>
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

export function FormError({ message }: { message: string | null }) {
  if (!message) return null;
  return (
    <p role="alert" className="rounded-panel bg-danger-soft text-danger text-small px-3 py-2">
      {message}
    </p>
  );
}

const LARGE_BUTTON =
  "rounded-panel text-button h-11 w-full cursor-pointer px-5 font-semibold disabled:opacity-45";

export function SubmitButton({ busy, children }: { busy: boolean; children: ReactNode }) {
  return (
    <button type="submit" disabled={busy} className={`${LARGE_BUTTON} bg-accent text-accent-ink`}>
      {children}
    </button>
  );
}

export function SecondaryButton({
  onClick,
  children,
}: {
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      className={`${LARGE_BUTTON} bg-surface border-border border`}
    >
      {children}
    </button>
  );
}

export function LinkButton({ onClick, children }: { onClick: () => void; children: ReactNode }) {
  return (
    <button type="button" onClick={onClick} className="text-accent cursor-pointer font-semibold">
      {children}
    </button>
  );
}

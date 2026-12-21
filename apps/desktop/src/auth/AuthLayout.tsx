import type { ReactNode } from "react";
import { useId } from "react";

import { Logo } from "../Logo";
import { ThemeToggle } from "../ThemeToggle";

export function AuthLayout({
  title,
  children,
  footer,
}: {
  title: string;
  children: ReactNode;
  footer: ReactNode;
}) {
  return (
    <main className="bg-chat grid h-screen place-items-center overflow-y-auto">
      <section className="rounded-modal border-border bg-surface flex w-96 flex-col gap-5 border p-8">
        <header className="flex flex-col items-center gap-3">
          <Logo />
          <h1 className="text-title font-bold tracking-tight">{title}</h1>
        </header>
        {children}
        <p className="text-secondary text-small text-center">{footer}</p>
      </section>
      <div className="fixed right-4 bottom-4">
        <ThemeToggle />
      </div>
    </main>
  );
}

export function Field({
  label,
  error,
  hint,
  ...input
}: {
  label: string;
  error?: string;
  hint?: ReactNode;
} & React.InputHTMLAttributes<HTMLInputElement>) {
  const id = useId();
  const messageId = `${id}-message`;
  return (
    <div className="flex flex-col gap-1.5">
      <label htmlFor={id} className="text-secondary text-small font-medium">
        {label}
      </label>
      <input
        id={id}
        aria-invalid={error ? true : undefined}
        aria-describedby={error || hint ? messageId : undefined}
        className={`rounded-panel bg-field text-primary placeholder:text-muted h-10 border px-3 outline-none focus:border-accent ${
          error ? "border-danger" : "border-border"
        }`}
        {...input}
      />
      <div id={messageId}>
        {error ? (
          <p role="alert" className="text-danger text-small">
            {error}
          </p>
        ) : (
          hint
        )}
      </div>
    </div>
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

export function SubmitButton({ busy, children }: { busy: boolean; children: ReactNode }) {
  return (
    <button
      type="submit"
      disabled={busy}
      className="rounded-panel bg-accent text-accent-ink h-10 cursor-pointer font-semibold disabled:opacity-60"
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

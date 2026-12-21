import type { ReactNode } from "react";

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

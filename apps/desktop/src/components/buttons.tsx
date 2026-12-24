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

const BUTTON_VARIANTS = {
  primary: "bg-accent text-accent-ink",
  secondary: "bg-surface border-border border",
  ghost: "text-secondary hover:bg-surface-hover",
} as const;

const BUTTON_SIZES = {
  md: "h-9 px-3.5",
  sm: "text-field-label h-7 px-2.5",
} as const;

/** The design's everyday button, as in `s15-components`: for dialogs, cards and notices. */
export function Button({
  variant,
  size = "md",
  type = "button",
  disabled,
  onClick,
  children,
}: {
  variant: keyof typeof BUTTON_VARIANTS;
  size?: keyof typeof BUTTON_SIZES;
  type?: "button" | "submit";
  disabled?: boolean;
  onClick?: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type={type}
      disabled={disabled}
      onClick={onClick}
      className={`rounded-panel inline-flex flex-none cursor-pointer items-center justify-center gap-2 font-semibold whitespace-nowrap disabled:opacity-45 ${BUTTON_SIZES[size]} ${BUTTON_VARIANTS[variant]}`}
    >
      {children}
    </button>
  );
}

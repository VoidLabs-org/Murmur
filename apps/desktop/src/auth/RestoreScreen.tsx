import { LinkButton } from "../components/buttons";
import { FormError } from "../components/FormError";
import { Logo } from "../components/Logo";

/**
 * Shown while a saved sign-in is used, as in `s03-restore`. It lists only the steps that exist so
 * far: servers and messages join the list once the app loads them.
 */
export function RestoreScreen({
  name,
  problem,
  onSignOut,
}: {
  name: string;
  problem: string | null;
  onSignOut: () => void;
}) {
  return (
    <main className="bg-rail flex h-screen flex-col items-center justify-center">
      <Logo size={56} />
      <h1 className="text-title mt-5 font-bold">Restoring your session</h1>
      <p className="text-muted mt-1.5">Signing in as {name}</p>
      <div
        role="progressbar"
        aria-label="Restoring your session"
        aria-valuemin={0}
        aria-valuemax={2}
        aria-valuenow={1}
        className="bg-surface-hover mt-7 h-1.5 w-80 overflow-hidden rounded-full"
      >
        <div className="bg-accent h-full w-1/2 rounded-full" />
      </div>
      <ol className="mt-7 flex w-80 flex-col gap-3">
        <li className="flex items-center gap-3">
          <Done />
          Checked saved sign-in
        </li>
        <li className="flex items-center gap-3">
          <Working />
          Loading your account
        </li>
      </ol>
      <div className="mt-6 w-80">
        <FormError message={problem} />
      </div>
      <p className="text-muted text-field-label mt-9">
        Not you? <LinkButton onClick={onSignOut}>Sign out</LinkButton>
      </p>
    </main>
  );
}

function Done() {
  return (
    <span className="bg-accent text-accent-ink grid size-5 place-items-center rounded-full">
      <svg
        width="12"
        height="12"
        viewBox="0 0 24 24"
        fill="none"
        stroke="currentColor"
        strokeWidth="3"
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden="true"
      >
        <path d="M5 12.5l4.5 4.5L19 7.5" />
      </svg>
    </span>
  );
}

function Working() {
  return (
    <svg
      width="20"
      height="20"
      viewBox="0 0 24 24"
      fill="none"
      strokeWidth="3"
      strokeLinecap="round"
      aria-hidden="true"
      className="motion-safe:animate-spin"
    >
      <circle cx="12" cy="12" r="9" className="stroke-border" />
      <path d="M12 3a9 9 0 0 1 9 9" className="stroke-accent" />
    </svg>
  );
}

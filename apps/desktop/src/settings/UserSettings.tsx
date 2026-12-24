import { useEffect, useRef, useState } from "react";
import type { SyntheticEvent } from "react";

import { displayNameProblem } from "../auth/displayName";
import { describeFailure } from "../auth/errors";
import { useSession } from "../auth/session";
import { Avatar } from "../components/Avatar";
import { Button } from "../components/buttons";
import { Field } from "../components/Field";
import { FormError } from "../components/FormError";
import { Icon } from "../components/Icon";
import { useEscape } from "../components/useEscape";
import { ApiError } from "../http";
import type { Theme } from "../theme";
import { applyTheme, savedTheme } from "../theme";
import { ThemePicker } from "./ThemePicker";

/**
 * User settings over the whole window, as in `s10-usr-profile`. The theme changes as soon as it
 * is chosen; "Save changes" saves the profile. Escape, the close button and Cancel leave without
 * saving the name.
 */
export function UserSettings({ onClose }: { onClose: () => void }) {
  const { user, saveProfile, logout } = useSession();
  // What the person typed, or null while the field shows the current name. Until they type, a
  // name changed on another computer shows here too, and Save leaves the name alone.
  const [typedName, setTypedName] = useState<string | null>(null);
  const [nameError, setNameError] = useState<string | null>(null);
  const [saveFailure, setSaveFailure] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [theme, setTheme] = useState(savedTheme);
  const [logoutFailure, setLogoutFailure] = useState<string | null>(null);

  const dialog = useRef<HTMLDivElement>(null);

  useEscape(onClose);
  // The layout behind is inert, so focus must come here for the keyboard and screen readers.
  useEffect(() => {
    dialog.current?.focus();
  }, []);

  if (!user) return null;
  const name = typedName ?? user.display_name;

  function chooseTheme(chosen: Theme) {
    applyTheme(chosen);
    setTheme(chosen);
  }

  async function save(event: SyntheticEvent) {
    event.preventDefault();
    setSaveFailure(null);
    const trimmed = name.trim();
    const problem = displayNameProblem(trimmed);
    setNameError(problem);
    if (problem || !user || typedName === null) return;
    if (trimmed === user.display_name) {
      setTypedName(null);
      return;
    }

    setBusy(true);
    try {
      await saveProfile({ display_name: trimmed });
      setTypedName(null);
    } catch (error) {
      const fieldMessage =
        error instanceof ApiError && error.code === "validation_failed"
          ? error.details.display_name
          : undefined;
      if (fieldMessage) setNameError(fieldMessage);
      else setSaveFailure(describeFailure(error));
    } finally {
      setBusy(false);
    }
  }

  async function logOut() {
    setLogoutFailure(null);
    try {
      await logout();
    } catch (error) {
      const offline = error instanceof ApiError && error.status === 0;
      const kept = offline
        ? " This computer will not keep you signed in after you close Murmur."
        : "";
      setLogoutFailure(`You are still signed in. ${describeFailure(error)}${kept}`);
    }
  }

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="User settings"
      ref={dialog}
      tabIndex={-1}
      className="bg-chat fixed inset-0 z-10 flex outline-none"
    >
      <nav
        aria-label="Settings"
        className="bg-sidebar border-border flex w-75 flex-none flex-col border-r px-4 pt-12 pb-4"
      >
        <div className="px-3 pb-4">
          <p className="text-muted text-label font-semibold tracking-[.06em] uppercase">
            Your settings
          </p>
          <p className="text-heading mt-1 truncate font-semibold">{user.display_name}</p>
        </div>
        {/* The only section so far, so it is a marker rather than a button. */}
        <p
          aria-current="page"
          className="rounded-panel bg-surface text-primary ring-border flex h-9 w-full items-center gap-2.5 px-3 font-semibold ring-1 ring-inset"
        >
          <Icon name="user" size={18} />
          Profile and appearance
        </p>
        <div className="bg-border mx-1 my-2 h-px" />
        <button
          type="button"
          onClick={() => void logOut()}
          className="rounded-panel text-danger hover:bg-surface-hover flex h-9 w-full cursor-pointer items-center gap-2.5 px-3"
        >
          <Icon name="logOut" size={18} />
          Log out
        </button>
        {logoutFailure && (
          <div className="mt-2">
            <FormError message={logoutFailure} />
          </div>
        )}
      </nav>
      <div className="relative min-w-0 flex-1 overflow-y-auto">
        <form
          noValidate
          onSubmit={(event) => void save(event)}
          className="mx-auto max-w-190 px-6 pt-12 pb-12"
        >
          <h1 className="text-title font-bold tracking-[-.01em]">Profile and appearance</h1>
          <p className="text-muted mt-1.5 mb-6">
            How you appear to others and how Murmur looks on this computer.
          </p>

          <h2 className="text-heading mb-3 font-semibold">Profile</h2>
          <div className="rounded-panel border-border bg-surface flex gap-6 border p-5">
            <Avatar name={user.display_name} size="lg" />
            <div className="flex-1">
              <Field
                label="Display name"
                autoComplete="nickname"
                value={name}
                error={nameError ?? undefined}
                onChange={(event) => {
                  setTypedName(event.target.value);
                  setNameError(null);
                }}
              />
            </div>
          </div>

          <h2 className="text-heading mt-7 mb-3 font-semibold">Appearance</h2>
          <div className="rounded-panel border-border bg-surface border p-5">
            <p className="text-secondary text-field-label mb-1.5 font-semibold">Theme</p>
            <ThemePicker value={theme} onChange={chooseTheme} />
          </div>

          {saveFailure && (
            <div className="mt-5">
              <FormError message={saveFailure} />
            </div>
          )}
          <div className="mt-5 flex justify-end gap-2">
            <Button variant="ghost" onClick={onClose}>
              Cancel
            </Button>
            <Button variant="primary" type="submit" disabled={busy}>
              Save changes
            </Button>
          </div>
        </form>
        <div className="absolute top-12 right-12 flex flex-col items-center gap-1.5">
          <button
            type="button"
            aria-label="Close settings"
            title="Close settings"
            onClick={onClose}
            className="border-border text-muted hover:bg-surface-hover hover:text-primary grid size-10 cursor-pointer place-items-center rounded-full border-[1.5px]"
          >
            <Icon name="close" size={18} />
          </button>
          <span aria-hidden="true" className="text-muted text-label font-semibold">
            ESC
          </span>
        </div>
      </div>
    </div>
  );
}

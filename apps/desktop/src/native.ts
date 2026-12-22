import { invoke, isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { Secret } from "@murmur/protocol";

/** What "Keep me signed in on this computer" keeps in the OS keychain. Never the access token. */
export interface SavedSignIn {
  refresh_token: Secret;
  /** Shown on the restore screen before the server answers. */
  display_name: string;
}

// These call the Rust core in `src-tauri/src/main.rs`. Outside Tauri, such as in a browser tab,
// they fail, and the app then keeps its sign-in in memory only.

export function loadSignIn(): Promise<SavedSignIn | null> {
  return invoke<SavedSignIn | null>("load_sign_in");
}

export function saveSignIn(signIn: SavedSignIn): Promise<void> {
  return invoke("save_sign_in", { signIn });
}

export function forgetSignIn(): Promise<void> {
  return invoke("forget_sign_in");
}

/** The longest closing the window waits, so that a stuck keychain never keeps the app open. */
const CLOSE_WAIT_MS = 3000;

/**
 * Makes closing the window wait for `pending`, such as keychain writes. The server has already
 * spent the old refresh token, so quitting before the new one is saved would sign the person out.
 */
export function finishBeforeClosing(pending: () => Promise<void>): void {
  if (!isTauri()) return;
  void getCurrentWindow().onCloseRequested(async () => {
    await Promise.race([pending(), new Promise((resolve) => setTimeout(resolve, CLOSE_WAIT_MS))]);
  });
}

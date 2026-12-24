/** What the person chose. `system` follows the operating system's light or dark mode. */
export type Theme = "dark" | "light" | "system";

/** A theme the page can show: `system` resolved to what the OS uses. */
export type ResolvedTheme = Exclude<Theme, "system">;

const STORAGE_KEY = "theme";
const DARK_QUERY = "(prefers-color-scheme: dark)";

// Stops listening to the operating system, after choosing a theme other than `system`.
let stopFollowing: () => void = () => {};

/** The theme chosen on this computer. Dark is the default. */
export function savedTheme(): Theme {
  const value = localStorage.getItem(STORAGE_KEY);
  return value === "light" || value === "system" ? value : "dark";
}

/** Shows `theme` and remembers it on this computer. `system` keeps following the OS as it changes. */
export function applyTheme(theme: Theme): void {
  localStorage.setItem(STORAGE_KEY, theme);
  stopFollowing();
  stopFollowing = () => {};
  if (theme !== "system") {
    show(theme);
    return;
  }
  // Without a way to ask, as in some test environments, the default stands.
  if (typeof window.matchMedia !== "function") {
    show("dark");
    return;
  }
  const query = window.matchMedia(DARK_QUERY);
  const follow = () => {
    show(query.matches ? "dark" : "light");
  };
  follow();
  query.addEventListener("change", follow);
  stopFollowing = () => {
    query.removeEventListener("change", follow);
  };
}

function show(theme: ResolvedTheme): void {
  document.documentElement.dataset.theme = theme;
}

import type { IconName } from "../components/Icon";
import { Icon } from "../components/Icon";
import type { ResolvedTheme, Theme } from "../theme";

const THEMES: { value: Theme; label: string; icon: IconName }[] = [
  { value: "dark", label: "Dark", icon: "moon" },
  { value: "light", label: "Light", icon: "sun" },
  { value: "system", label: "System", icon: "monitor" },
];

/** The three theme cards of `s10-usr-profile`, each with a small picture of the app. */
export function ThemePicker({
  value,
  onChange,
}: {
  value: Theme;
  onChange: (theme: Theme) => void;
}) {
  return (
    <div role="group" aria-label="Theme" className="flex gap-3">
      {THEMES.map((theme) => {
        const on = theme.value === value;
        return (
          <button
            key={theme.value}
            type="button"
            aria-pressed={on}
            onClick={() => {
              onChange(theme.value);
            }}
            className={`rounded-panel bg-surface flex-1 cursor-pointer border p-2.5 text-left ${
              on ? "border-accent ring-accent ring-1" : "border-border"
            }`}
          >
            <span className="relative block h-16 overflow-hidden rounded-tag">
              {theme.value === "system" ? (
                <>
                  <ThemePreview theme="dark" />
                  {/* The right half shows the light theme. */}
                  <span className="absolute inset-0 [clip-path:inset(0_0_0_50%)]">
                    <ThemePreview theme="light" />
                  </span>
                </>
              ) : (
                <ThemePreview theme={theme.value} />
              )}
            </span>
            <span className="mt-2.5 flex items-center gap-2 font-semibold">
              <Icon name={theme.icon} />
              {theme.label}
              <span className="flex-1" />
              {on && (
                <span className="text-accent">
                  <Icon name="check" />
                </span>
              )}
            </span>
          </button>
        );
      })}
    </div>
  );
}

/** A sketch of the app in one theme, drawn with that theme's tokens. */
function ThemePreview({ theme }: { theme: ResolvedTheme }) {
  return (
    <span data-theme={theme} aria-hidden="true" className="bg-sidebar flex h-16 gap-2 p-2">
      <span className="rounded-tag bg-surface border-border w-10 flex-none border" />
      <span className="flex flex-1 flex-col gap-2">
        <span className="rounded-tag bg-surface border-border h-3 border" />
        <span className="rounded-tag bg-border h-2 w-2/3" />
        <span className="rounded-tag bg-accent h-2 w-5/12" />
      </span>
    </span>
  );
}

import { useState } from "react";

import { applyTheme, savedTheme } from "../theme";

export function ThemeToggle() {
  const [theme, setTheme] = useState(savedTheme);
  const nextTheme = theme === "dark" ? "light" : "dark";

  return (
    <button
      type="button"
      onClick={() => {
        applyTheme(nextTheme);
        setTheme(nextTheme);
      }}
      className="rounded-panel border-border bg-surface text-secondary text-small h-8 cursor-pointer border px-3"
    >
      Switch to {nextTheme} theme
    </button>
  );
}

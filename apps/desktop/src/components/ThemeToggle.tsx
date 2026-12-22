import { useState } from "react";

import { applyTheme, savedTheme } from "../theme";
import { IconButton } from "./IconButton";

export function ThemeToggle() {
  const [theme, setTheme] = useState(savedTheme);
  const nextTheme = theme === "dark" ? "light" : "dark";

  return (
    <IconButton
      icon={nextTheme === "light" ? "sun" : "moon"}
      label={`Switch to ${nextTheme} theme`}
      onClick={() => {
        applyTheme(nextTheme);
        setTheme(nextTheme);
      }}
    />
  );
}

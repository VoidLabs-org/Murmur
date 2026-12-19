import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { fetchHealth } from "./api";
import { Logo } from "./Logo";
import { applyTheme, savedTheme } from "./theme";

/** Placeholder that proves the app, tokens and API are wired together. The login screen replaces it. */
export function App() {
  const [theme, setTheme] = useState(savedTheme);
  const nextTheme = theme === "dark" ? "light" : "dark";

  function toggleTheme() {
    applyTheme(nextTheme);
    setTheme(nextTheme);
  }

  return (
    <main className="grid h-screen place-items-center">
      <section className="rounded-panel border-border bg-surface flex w-80 flex-col gap-4 border p-6">
        <header className="flex items-center gap-2">
          <Logo />
          <h1 className="text-title font-bold tracking-tight">Murmur</h1>
        </header>
        <ApiStatus />
        <button
          type="button"
          onClick={toggleTheme}
          className="rounded-panel bg-accent text-accent-ink h-9 cursor-pointer font-semibold"
        >
          Switch to {nextTheme} theme
        </button>
      </section>
    </main>
  );
}

function ApiStatus() {
  const health = useQuery({
    queryKey: ["health"],
    queryFn: fetchHealth,
    refetchInterval: 5000,
    // The API can run on this machine, so it may be reachable without a network.
    networkMode: "always",
  });

  if (health.isPending) return <p className="text-muted">Checking the API…</p>;
  if (health.isError) return <p className="text-danger">API is not reachable</p>;
  return (
    <p className="text-secondary flex items-center gap-2">
      <span className="bg-online size-2 rounded-full" />
      API is running, version {health.data.version}
    </p>
  );
}

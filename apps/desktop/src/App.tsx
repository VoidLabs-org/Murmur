import { useState } from "react";

import { describeFailure } from "./auth/errors";
import { LoginScreen } from "./auth/LoginScreen";
import { RegisterScreen } from "./auth/RegisterScreen";
import { RestoreScreen } from "./auth/RestoreScreen";
import { useSession } from "./auth/session";
import { FormError } from "./components/FormError";
import { Logo } from "./components/Logo";
import { ThemeToggle } from "./components/ThemeToggle";
import { ApiError } from "./http";

export function App() {
  const { status, cancelRestore } = useSession();
  const [screen, setScreen] = useState<"login" | "register">("login");

  switch (status.kind) {
    case "starting":
      // Reading the keychain takes a moment; the restore or login screen follows.
      return <main className="bg-rail h-screen" />;
    case "restoring":
      return (
        <RestoreScreen name={status.name} problem={status.problem} onSignOut={cancelRestore} />
      );
    case "signed-in":
      return <SignedIn />;
    case "signed-out":
      return screen === "login" ? (
        <LoginScreen
          onRegister={() => {
            setScreen("register");
          }}
        />
      ) : (
        <RegisterScreen
          onLogin={() => {
            setScreen("login");
          }}
        />
      );
  }
}

/** Placeholder until the main layout exists. */
function SignedIn() {
  const { user, logout } = useSession();
  const [failure, setFailure] = useState<string | null>(null);

  async function logOut() {
    setFailure(null);
    try {
      await logout();
    } catch (error) {
      const offline = error instanceof ApiError && error.status === 0;
      const kept = offline
        ? " This computer will not keep you signed in after you close Murmur."
        : "";
      setFailure(`You are still signed in. ${describeFailure(error)}${kept}`);
    }
  }
  return (
    <main className="grid h-screen place-items-center">
      <section className="rounded-panel border-border bg-surface flex w-80 flex-col gap-4 border p-6">
        <header className="flex items-center gap-2">
          <Logo />
          <h1 className="text-title font-bold tracking-tight">Murmur</h1>
        </header>
        <p className="text-secondary">Signed in as {user?.display_name}</p>
        <button
          type="button"
          onClick={() => void logOut()}
          className="rounded-panel bg-accent text-accent-ink h-9 cursor-pointer font-semibold"
        >
          Log out
        </button>
        <FormError message={failure} />
        <ThemeToggle />
      </section>
    </main>
  );
}

import { useState } from "react";

import { LoginScreen } from "./auth/LoginScreen";
import { RegisterScreen } from "./auth/RegisterScreen";
import { RestoreScreen } from "./auth/RestoreScreen";
import { useSession } from "./auth/session";
import { MainLayout } from "./chat/MainLayout";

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
      return <MainLayout />;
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

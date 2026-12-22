import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./App";
import { SessionProvider } from "./auth/session";
import { keychainSettled } from "./http";
import { finishBeforeClosing } from "./native";
import "./styles/index.css";
import { applyTheme, savedTheme } from "./theme";

applyTheme(savedTheme());
finishBeforeClosing(keychainSettled);

const root = document.getElementById("root");
if (!root) throw new Error("index.html has no #root element");

const queryClient = new QueryClient();

createRoot(root).render(
  <StrictMode>
    <QueryClientProvider client={queryClient}>
      <SessionProvider>
        <App />
      </SessionProvider>
    </QueryClientProvider>
  </StrictMode>,
);

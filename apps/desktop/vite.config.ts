import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { loadEnv } from "vite";
import { defineConfig } from "vitest/config";

import tauri from "./src-tauri/tauri.conf.json";

// The repo root, where .env lives.
const envDir = "../..";

export default defineConfig(({ command, mode }) => {
  const apiUrl = loadEnv(mode, envDir).VITE_API_URL;
  const allowed = tauri.app.security.csp["connect-src"].split(" ");
  if (command === "build" && apiUrl && !allowed.includes(apiUrl)) {
    throw new Error(`Add ${apiUrl} to connect-src in tauri.conf.json, or the app cannot reach it.`);
  }

  return {
    envDir,
    plugins: [react(), tailwindcss()],
    clearScreen: false,
    server: {
      // Tauri and the API's allowed origins both expect this exact port.
      port: 1420,
      strictPort: true,
      watch: { ignored: ["**/src-tauri/**"] },
    },
    test: { environment: "jsdom" },
  };
});

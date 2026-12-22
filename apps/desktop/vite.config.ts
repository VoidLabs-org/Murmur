import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { loadEnv } from "vite";
import { defineConfig } from "vitest/config";

import tauri from "./src-tauri/tauri.conf.json";

// The repo root, where .env lives.
const envDir = "../..";

export default defineConfig(({ command, mode }) => {
  const env = loadEnv(mode, envDir);
  const allowed = tauri.app.security.csp["connect-src"].split(" ");
  for (const url of [env.VITE_API_URL, env.VITE_GATEWAY_URL]) {
    if (command === "build" && url && !allowed.includes(url)) {
      throw new Error(`Add ${url} to connect-src in tauri.conf.json, or the app cannot reach it.`);
    }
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

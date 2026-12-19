import { onlineManager, QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

import { App } from "./App";
import { applyTheme } from "./theme";

beforeEach(() => {
  applyTheme("dark");
});

afterEach(() => {
  cleanup();
  onlineManager.setOnline(true);
  vi.unstubAllGlobals();
});

function renderApp() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <App />
    </QueryClientProvider>,
  );
}

test("shows the API version when the API answers", async () => {
  const body = { status: "ok", service: "api", version: "1.2.3" };
  vi.stubGlobal("fetch", () => Promise.resolve(Response.json(body)));
  renderApp();
  expect(await screen.findByText(/version 1\.2\.3/)).toBeTruthy();
});

test("checks the API even when the computer is offline", async () => {
  onlineManager.setOnline(false);
  vi.stubGlobal("fetch", () => Promise.reject(new TypeError("refused")));
  renderApp();
  expect(await screen.findByText("API is not reachable")).toBeTruthy();
});

test("says so when the API is down", async () => {
  vi.stubGlobal("fetch", () => Promise.reject(new TypeError("refused")));
  renderApp();
  expect(await screen.findByText("API is not reachable")).toBeTruthy();
});

test("the theme switch changes the page and is remembered", () => {
  vi.stubGlobal("fetch", () => new Promise(() => {}));
  renderApp();
  fireEvent.click(screen.getByRole("button", { name: "Switch to light theme" }));
  expect(document.documentElement.dataset.theme).toBe("light");
  expect(localStorage.getItem("theme")).toBe("light");
});

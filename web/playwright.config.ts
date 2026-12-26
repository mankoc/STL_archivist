// End-to-end smoke suite (`npm run e2e`): the built client (`web/dist`) on a real
// stl-server over a temporary data directory, driven in a browser. Run locally, by hand.
import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "e2e",
  globalSetup: "./e2e/global-setup.ts",
  workers: 1,
  timeout: 60_000,
  expect: { timeout: 15_000 },
  reporter: [["list"]],
  use: {
    baseURL: process.env.E2E_BASE_URL,
    // An installed browser, so nothing needs downloading: Edge on Windows, Chrome elsewhere
    // (E2E_CHANNEL=chromium after `npx playwright install chromium`).
    channel: process.env.E2E_CHANNEL ?? (process.platform === "win32" ? "msedge" : "chrome"),
    trace: "retain-on-failure",
  },
});

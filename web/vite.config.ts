import react from "@vitejs/plugin-react";
import { configDefaults, defineConfig } from "vitest/config";

// `npm run dev` serves the client on :5173 and forwards /api (WebSocket
// included) to a server on :8770, so the session cookie stays same-origin.
export default defineConfig({
  plugins: [react()],
  server: {
    proxy: {
      "/api": { target: "http://127.0.0.1:8770", ws: true },
    },
  },
  test: {
    // Node by default: tests that need browser globals say `@vitest-environment jsdom` at their top.
    environment: "node",
    globals: true,
    css: false,
    // Only for tests that hang: beside a compiler on all processors, one can stand still for over 5 s.
    testTimeout: 30_000,
    // The Playwright suite (`npm run e2e`).
    exclude: [...configDefaults.exclude, "e2e/**"],
  },
});

import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "./tests/e2e",
  timeout: 60_000,
  retries: 0,
  workers: 1,
  use: {
    headless: true,
    baseURL: "http://127.0.0.1:4173",
  },
  projects: ["chromium", "firefox", "webkit"].map((browserName) => ({ name: browserName, use: { browserName } })),
  webServer: {
    command: "node tests/e2e/server.mjs",
    url: "http://127.0.0.1:4173/tests/e2e/harness.html",
    reuseExistingServer: !process.env.CI,
    timeout: 15_000,
  },
});

import { defineConfig } from "@playwright/test";

const url = process.env.WORDLE_TEST_URL || "http://127.0.0.1:18282";
export default defineConfig({
  testDir: ".",
  testMatch: "*.spec.js",
  timeout: 24000,
  retries: 0,
  workers: 2,
  use: { baseURL: url, screenshot: "only-on-failure" },
  projects: ["chromium", "firefox", "webkit"].map(browserName => ({ name: browserName, use: { browserName } })),
  webServer: process.env.WORDLE_TEST_URL ? undefined : {
    command: "node fixture.js", url: url + "/healthz",
    reuseExistingServer: false, gracefulShutdown: { signal: "SIGTERM", timeout: 5000 }
  }
});

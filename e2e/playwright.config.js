import dns from "node:dns";
import { defineConfig, devices } from "@playwright/test";

const systemLookup = dns.promises.lookup;
dns.promises.lookup = (hostname, options) =>
  systemLookup(hostname.endsWith(".localhost") ? "127.0.0.1" : hostname, options);

export default defineConfig({
  testDir: "./tests",
  timeout: 60_000,
  fullyParallel: true,
  workers: 1,
  retries: 0,
  reporter: [["list"]],
  use: {
    baseURL: process.env.TESERACH_URL || "https://teserach.localhost",
    ignoreHTTPSErrors: true,
    trace: "retain-on-failure",
  },
  projects: [
    { name: "desktop", use: { ...devices["Desktop Chrome"] } },
    { name: "mobile", use: { ...devices["Pixel 7"] } },
  ],
});

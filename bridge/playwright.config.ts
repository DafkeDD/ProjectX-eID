import { defineConfig } from "@playwright/test";

// Test de toestellenpagina in het echte programma: `npm run test:toestellen` in de hoofdmap (bouwt het eerst).
export default defineConfig({
  testDir: "e2e",
  outputDir: "../build/toestellen-test",
  reporter: "list",
  timeout: 30_000,
  use: { viewport: { width: 1000, height: 900 }, actionTimeout: 10_000 },
});

import { readFileSync } from "node:fs";
import { defineConfig } from "vitest/config";

const pkg = JSON.parse(readFileSync(new URL("./package.json", import.meta.url), "utf8"));

// Vergelijkt het Rust-programma (bridge/) met het Node-programma: `npm run test:programma` in de hoofdmap.
export default defineConfig({
  define: { __DAFKEDD_EID_VERSION__: JSON.stringify(pkg.version) },
  test: {
    include: ["tests/programma/**/*.vergelijk.ts"],
    environment: "node",
    testTimeout: 30_000,
    hookTimeout: 30_000,
  },
});

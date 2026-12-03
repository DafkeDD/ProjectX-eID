import { readFileSync } from "node:fs";
import { defineConfig } from "vitest/config";

const pkg = JSON.parse(readFileSync(new URL("./package.json", import.meta.url), "utf8"));

// Unit-tests van @dafkedd/eid. Draaien vanuit packages/eid (paden zoals tests/fixtures/pki zijn daar relatief aan).
export default defineConfig({
  define: { __DAFKEDD_EID_VERSION__: JSON.stringify(pkg.version) },
  test: {
    include: ["tests/**/*.test.{ts,tsx}"],
    environment: "node",
    restoreMocks: true,
  },
});

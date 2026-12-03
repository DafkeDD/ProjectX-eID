import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

describe("release-workflow", () => {
  const release = readFileSync(new URL("../.github/workflows/release.yml", import.meta.url), "utf8");
  const ci = readFileSync(new URL("../.github/workflows/ci.yml", import.meta.url), "utf8");
  it("draait alleen op de branch release: tests, QA, ACC en dan release", () => {
    expect(release).toMatch(/push:\n\s+branches: \[release\]/);
    expect(release).toContain("uses: ./.github/workflows/ci.yml");
    expect(release).not.toContain("workflow_dispatch");
    expect(release).toMatch(/qa:[\s\S]*needs: ci[\s\S]*environment: qa/);
    expect(release).toMatch(/acc:[\s\S]*needs: qa[\s\S]*environment: acc/);
    expect(release).toMatch(/release:[\s\S]*needs: acc[\s\S]*environment: production/);
    expect(ci).toContain("workflow_call:");
  });
  it("hangt de Windows-setup uit CI aan de release", () => {
    expect(ci).toMatch(/setup:[\s\S]*runs-on: windows-latest[\s\S]*npm run build:installer/);
    expect(ci).toContain("name: windows-setup");
    expect(ci).toContain("needs: [check, setup]");
    expect(release).toContain("name: windows-setup");
    expect(release).toMatch(/gh release create[^\n]*projectx-eid-setup-\$v\.exe/);
  });
  it("wacht niet met Start-Process -Wait op de setup (de bridge blijft draaien) en heeft tijdslimieten", () => {
    const code = ci.split("\n").filter((line) => !line.trim().startsWith("#"));
    expect(code.filter((line) => /Start-Process.*-Wait\b/.test(line))).toEqual([]);
    expect(ci).toContain("WaitForExit(");
    expect(ci.match(/timeout-minutes:/g)?.length).toBeGreaterThanOrEqual(3);
  });
  it("publiceert @dafkedd/eid naar npmjs.com en GitHub Packages, alleen nieuwe versies", () => {
    expect(release).toContain("packages: write");
    expect(release).toContain("secrets.NPM_TOKEN");
    expect(release).toMatch(/npm publish -w @dafkedd\/eid --access public[^\n]*registry\.npmjs\.org/);
    expect(release).toMatch(/npm publish -w @dafkedd\/eid --registry https:\/\/npm\.pkg\.github\.com/);
    expect(release.match(/npm view "@dafkedd\/eid@\$version"/g)?.length).toBe(2);
  });
  it("bouwt het pakket voor de Windows-setup", () => {
    expect(ci).toMatch(/setup:[\s\S]*npm run build:eid[\s\S]*npm run build:installer/);
  });
  it("maakt geen release als de tag al bestaat", () => {
    expect(release).toContain("steps.version.outputs.exists == 'false'");
  });
});

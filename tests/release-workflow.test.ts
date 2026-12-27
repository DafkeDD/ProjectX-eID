import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

describe("release-workflow", () => {
  const release = readFileSync(new URL("../.github/workflows/release.yml", import.meta.url), "utf8");
  const ci = readFileSync(new URL("../.github/workflows/ci.yml", import.meta.url), "utf8");
  it("draait alleen op de branch release: tests, QA, ACC en dan release", () => {
    expect(release).toMatch(/push:\n\s+branches: \[release\]/);
    expect(release).toContain("uses: ./.github/workflows/ci.yml");
    expect(release).not.toContain("workflow_dispatch");
    expect(release).toMatch(/image:\n[\s\S]*needs: ci\n/);
    expect(release).toMatch(/qa:\n[\s\S]*needs: image\n[\s\S]*name: qa/);
    expect(release).toMatch(/acc:\n[\s\S]*needs: \[image, qa\][\s\S]*name: acc/);
    expect(release).toMatch(/release:\n[\s\S]*needs: \[image, acc\][\s\S]*name: production/);
    expect(ci).toContain("workflow_call:");
  });
  it("hangt de Windows-setup uit CI aan de release", () => {
    expect(ci).toMatch(/setup:[\s\S]*runs-on: windows-latest[\s\S]*npm run build:installer/);
    expect(ci).toContain("name: windows-setup");
    expect(ci).toContain("needs: [check, setup, docker, bridge]");
    expect(release).toContain("name: windows-setup");
    expect(release).toMatch(/gh release create[^\n]*projectx-eid-setup-\$v\.exe/);
  });
  it("wacht niet met Start-Process -Wait op de setup (de bridge blijft draaien) en heeft tijdslimieten", () => {
    const code = ci.split("\n").filter((line) => !line.trim().startsWith("#"));
    expect(code.filter((line) => /Start-Process.*-Wait\b/.test(line))).toEqual([]);
    expect(readFileSync(new URL("../scripts/test-setup.ps1", import.meta.url), "utf8")).toContain("WaitForExit(");
    expect(ci.match(/timeout-minutes:/g)?.length).toBeGreaterThanOrEqual(3);
  });
  it("publiceert @dafkedd/eid naar npmjs.com en GitHub Packages, alleen nieuwe versies", () => {
    expect(release).toContain("packages: write");
    expect(release).toContain("secrets.NPM_TOKEN");
    expect(release).toMatch(/npm publish -w @dafkedd\/eid --access public[^\n]*registry\.npmjs\.org/);
    expect(release).toMatch(/npm publish -w @dafkedd\/eid --registry https:\/\/npm\.pkg\.github\.com/);
    expect(release.match(/npm view "@dafkedd\/eid@\$version"/g)?.length).toBe(2);
  });
  it("werkt in CI de laatste release met het Node-programma bij, met een vaste controlesom", () => {
    expect(ci).toMatch(/setup:[\s\S]*npm run build:installer[\s\S]*releases\/download\/v0\.1\.2\/[\s\S]*Get-FileHash[\s\S]*test-setup\.ps1 -OldSetup/);
    expect(ci).toMatch(/NODE_SETUP_SHA256: [0-9a-f]{64}\n/);
  });
  it("maakt geen release als de tag al bestaat", () => {
    expect(release).toContain("steps.version.outputs.exists == 'false'");
  });
  it("rolt één image uit naar QA, ACC en productie via de deploy-actie", () => {
    expect(release).toContain("docker push");
    expect(release.match(/uses: \.\/\.github\/actions\/deploy/g)?.length).toBe(3);
    for (const env of ["qa", "acc", "production"]) expect(release).toContain(`environment: ${env}\n`);
    expect(release.match(/image: \$\{\{ needs\.image\.outputs\.image \}\}/g)?.length).toBe(3);
    expect(ci).toMatch(/docker:\n[\s\S]*docker build/);
    expect(release.match(/deployments: write/g)?.length).toBe(3);
    expect(release).not.toContain("secrets.DEPLOY_");
  });
});

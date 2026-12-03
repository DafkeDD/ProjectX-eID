import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const read = (name: string) => readFileSync(new URL(`../${name}`, import.meta.url), "utf8");

describe("uitrollen naar de eigen server", () => {
  const setup = read("deploy/setup-server.sh");
  const action = read(".github/actions/deploy/action.yml");
  const installer = JSON.parse(read("installer/eid-installer.json")) as { origins: string[] };

  it("laat de deploy-sleutel alleen het deploy-script starten", () => {
    expect(setup).toContain('restrict,command=\\"$BASE/bin/deploy\\"');
    expect(setup).toMatch(/case "\$environment" in qa\|acc\|production\)/);
    expect(setup).toContain("passwd -l deploy");
  });

  it("controleert de server-sleutel en slaat over zonder DEPLOY_HOST", () => {
    expect(action).toContain("StrictHostKeyChecking=yes");
    expect(action).toContain("::warning::Geen DEPLOY_HOST");
    expect(action).not.toMatch(/StrictHostKeyChecking=no|ssh-keyscan/);
  });

  it("bouwt een zelfstandige Next.js-server voor het image", () => {
    expect(read("next.config.ts")).toContain('output: "standalone"');
    expect(read("Dockerfile")).toMatch(/USER node[\s\S]*CMD \["node", "server.js"\]/);
  });

  it("laat de websites van QA, ACC en productie toe in het eID-programma", () => {
    for (const host of ["qa", "acc", "prod"]) expect(installer.origins).toContain(`https://${host}.dafkedd.be`);
  });
});

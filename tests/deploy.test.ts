import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const read = (name: string) => readFileSync(new URL(`../${name}`, import.meta.url), "utf8");

describe("uitrollen naar de eigen server", () => {
  const setup = read("deploy/setup-server.sh");
  const action = read(".github/actions/deploy/action.yml");
  const installer = JSON.parse(read("installer/eid-installer.json")) as { origins: string[] };

  it("laat de server zelf ophalen: geen inkomende SSH, alleen deployments van de pipeline", () => {
    expect(setup).not.toContain("authorized_keys\n");
    expect(setup).toContain('task=deploy:server');
    expect(setup).toContain('"$creator" != "github-actions[bot]"');
    expect(setup).toMatch(/case "\$environment" in qa\|acc\|production\)/);
    expect(setup).toContain("passwd -l deploy");
    expect(setup).toContain("read -rs TOKEN");
  });

  it("laat de controle vanaf GitHub de uitrol niet tegenhouden (de server controleert zelf)", () => {
    const check = action.slice(action.indexOf("- name: Controleren"));
    expect(check).toContain("::warning::");
    expect(check).not.toMatch(/exit 1/);
  });

  it("kan achter een proxy die HTTPS doet alleen HTTP serveren", () => {
    expect(setup).toContain('--tls-at-proxy) SCHEME="http://"');
    expect(setup.match(/"\$SCHEME" "\$(QA|ACC|PROD)"/g)?.length).toBe(3);
  });

  it("maakt een deployment aan en wacht op het antwoord van de server", () => {
    expect(action).toContain('task: "deploy:server"');
    expect(action).toContain("deployments/$id/statuses");
    expect(action).toContain("::warning::Geen DEPLOY_URL");
    expect(action).not.toMatch(/ssh |StrictHostKeyChecking|ssh-keyscan/);
  });

  it("bouwt een zelfstandige Next.js-server voor het image", () => {
    expect(read("next.config.ts")).toContain('output: "standalone"');
    expect(read("Dockerfile")).toMatch(/USER node[\s\S]*CMD \["node", "server.js"\]/);
  });

  it("laat de websites van QA, ACC en productie toe in het eID-programma", () => {
    for (const host of ["qa", "acc", "prod"]) expect(installer.origins).toContain(`https://${host}.dafkedd.be`);
  });
});

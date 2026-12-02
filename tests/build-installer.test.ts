import { readFileSync } from "node:fs";
import { mkdtempSync, mkdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { installerSteps, readInstallerConfig } from "../scripts/build-installer.mjs";

const base = { origins: ["https://projectx.voorbeeld.be"] };

describe("readInstallerConfig", () => {
  it("leest het bestand in de repo", () => {
    const raw = JSON.parse(readFileSync(new URL("../installer/eid-installer.json", import.meta.url), "utf8"));
    const config = readInstallerConfig(raw);
    expect(config.origins).toContain("http://localhost:3000");
    expect(config.setupName).toBe("projectx-eid-setup");
  });

  it("weigert een token (niet geheim in een setup)", () => {
    expect(() => readInstallerConfig({ ...base, token: "geheim" })).toThrow(/token/);
  });

  it("weigert lege origins", () => {
    expect(() => readInstallerConfig({ origins: [] })).toThrow(/leeg/);
  });

  it("weigert een pad of slash na de origin", () => {
    expect(() => readInstallerConfig({ origins: ["https://x.be/"] })).toThrow(/geen origin/);
    expect(() => readInstallerConfig({ origins: ["https://x.be/app"] })).toThrow(/geen origin/);
  });

  it("weigert http behalve voor localhost", () => {
    expect(() => readInstallerConfig({ origins: ["http://x.be"] })).toThrow(/https/);
    expect(readInstallerConfig({ origins: ["http://127.0.0.1:3000"] }).origins).toEqual(["http://127.0.0.1:3000"]);
  });

  it("weigert jokers voor aanmelden met PIN", () => {
    expect(() => readInstallerConfig({ ...base, authOrigins: ["https://*.x.be"] })).toThrow(/jokers/);
    expect(readInstallerConfig({ origins: ["https://*.x.be"] }).origins).toEqual(["https://*.x.be"]);
  });

  it("weigert een rare setupnaam", () => {
    expect(() => readInstallerConfig({ ...base, setupName: "../evil" })).toThrow(/setupName/);
  });
});

describe("installerSteps", () => {
  const repo = mkdtempSync(join(tmpdir(), "eid-repo-"));
  mkdirSync(join(repo, "packages", "eid"), { recursive: true });
  writeFileSync(join(repo, "packages", "eid", "package.json"), JSON.stringify({ version: "9.8.7" }));

  it("bakt origins in het programma en geeft de setup een eigen naam", () => {
    const config = readInstallerConfig({ origins: ["https://a.be", "https://b.be"], authOrigins: ["https://sso.a.be"], testpage: false });
    const plan = installerSteps(config, { eidRepo: repo, outDir: "/uit", workDir: "/werk", iscc: "iscc", node: "node" });
    expect(plan.version).toBe("9.8.7");
    const [exe, setup] = plan.steps;
    expect(exe!.args).toEqual([
      join(repo, "scripts", "build-exe.mjs"),
      "--origin", "https://a.be",
      "--origin", "https://b.be",
      "--auth-origin", "https://sso.a.be",
      "--no-testpage",
      "--out", "/werk",
    ]);
    expect(setup!.command).toBe("iscc");
    expect(setup!.args).toContain("/DAppVersion=9.8.7");
    expect(setup!.args).toContain("/Fprojectx-eid-setup");
    expect(setup!.args).toContain(`/DSourceExe=${join("/werk", "dafke-eid-windows-x64.exe")}`);
    expect(plan.setup).toBe(join("/uit", "projectx-eid-setup.exe"));
  });

  it("geeft nooit een token door", () => {
    const plan = installerSteps(readInstallerConfig(base), { eidRepo: repo, outDir: "/uit", workDir: "/werk" });
    expect(plan.steps.flatMap((s) => s.args).join(" ")).not.toMatch(/token/i);
  });
});

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { readInstallerConfig, setupCommand } from "../scripts/build-installer.mjs";

const base = { origins: ["https://projectx.voorbeeld.be"] };

describe("readInstallerConfig", () => {
  it("leest het bestand in de repo", () => {
    const raw = JSON.parse(readFileSync(new URL("../installer/eid-installer.json", import.meta.url), "utf8"));
    const config = readInstallerConfig(raw);
    expect(config.origins).toContain("http://localhost:3000");
    expect(config.setupName).toBe("projectx-eid-setup");
  });

  it("laat ProjectX-Pasport lezen en aanmelden met PIN (lokaal, qa, acc en productie)", () => {
    const raw = JSON.parse(readFileSync(new URL("../installer/eid-installer.json", import.meta.url), "utf8"));
    const config = readInstallerConfig(raw);
    for (const origin of [
      "http://localhost:4000",
      "https://pasport-qa.dafkedd.be",
      "https://pasport-acc.dafkedd.be",
      "https://pasport.dafkedd.be",
    ]) {
      expect(config.origins).toContain(origin);
      expect(config.authOrigins).toContain(origin);
    }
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

describe("setupCommand", () => {
  it("geeft versie, programma, uitvoermap en setupnaam door aan Inno Setup", () => {
    const config = readInstallerConfig({ origins: ["https://a.be"] });
    const step = setupCommand(config, { version: "9.8.7", exe: "/werk/dafke-eid-windows-x64.exe", outDir: "/uit", iscc: "iscc" });
    expect(step.command).toBe("iscc");
    expect(step.args).toEqual([
      "/DAppVersion=9.8.7",
      "/DSourceExe=/werk/dafke-eid-windows-x64.exe",
      "/DOutputDir=/uit",
      "/Fprojectx-eid-setup",
      "/Q",
      expect.stringMatching(/installer[\\/]dafke-eid\.iss$/),
    ]);
    expect(step.setup).toBe(join("/uit", "projectx-eid-setup.exe"));
    expect(step.args.join(" ")).not.toMatch(/token/i);
  });
});

describe("eigen Inno Setup-script", () => {
  const iss = readFileSync(new URL("../installer/dafke-eid.iss", import.meta.url));
  const text = iss.toString("utf8");
  it("is UTF-8 met BOM (nodig voor Inno Setup)", () => {
    expect([...iss.subarray(0, 3)]).toEqual([0xef, 0xbb, 0xbf]);
  });
  it("houdt de AppId van DafkeDD_EID (zelfde programma)", () => {
    expect(text).toContain("AppId={{318FA63C-09B5-4C3B-A80A-0A742BE1826B}");
  });
  it("bouwt projectx-eid-setup uit build/installer", () => {
    expect(text).toContain("OutputBaseFilename=projectx-eid-setup");
    expect(text).toContain("build\\installer\\dafke-eid-windows-x64.exe");
  });
});

import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { bridgeFileName } from "../scripts/build-bridge.mjs";
import { exeFileName } from "../scripts/build-exe.mjs";
import { readInstallerConfig, rustConfig, setupCommand } from "../scripts/build-installer.mjs";

const read = (path: string) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8");

describe("het Rust-programma naast het Node-programma", () => {
  it("heeft een eigen bestandsnaam", () => {
    expect(bridgeFileName("win32", "x64")).toBe("dafke-eid-rust-windows-x64.exe");
    expect(bridgeFileName("linux", "x64")).not.toBe(exeFileName("linux", "x64"));
  });
  it("krijgt een aparte testsetup met dezelfde instellingen", () => {
    const config = readInstallerConfig({ origins: ["https://a.be"] });
    expect(rustConfig(config)).toEqual({ ...config, setupName: "projectx-eid-setup-rust" });
    expect(setupCommand(rustConfig(config), { version: "1.0.0", exe: "x", outDir: "/uit" }).args).toContain("/Fprojectx-eid-setup-rust");
  });
  it("zit niet in de gewone setup of in de release", () => {
    expect(JSON.parse(read("package.json")).scripts["build:installer"]).toBe("node scripts/build-installer.mjs");
    expect(read(".github/workflows/release.yml")).not.toMatch(/rust/i);
    const ci = read(".github/workflows/ci.yml");
    expect(ci).toContain("name: windows-setup-rust");
    expect(ci.slice(ci.indexOf("\n  setup:"), ci.indexOf("\n  docker:"))).not.toMatch(/rust/i);
  });
  it("neemt de C-runtime mee op Windows", () => {
    expect(read("bridge/.cargo/config.toml")).toContain("target-feature=+crt-static");
  });
});

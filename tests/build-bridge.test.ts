import { existsSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { embeddedSettings, exeFileName } from "../scripts/build-bridge.mjs";
import { readInstallerConfig } from "../scripts/build-installer.mjs";

const url = (path: string) => new URL(`../${path}`, import.meta.url);
const read = (path: string) => readFileSync(url(path), "utf8");

describe("embeddedSettings", () => {
  it("bakt alleen origins in als de rest standaard is", () => {
    expect(embeddedSettings(readInstallerConfig({ origins: ["https://a.be"] }))).toEqual({ origins: ["https://a.be"] });
  });
  it("neemt authOrigins en testpage mee, nooit een token", () => {
    const settings = embeddedSettings(readInstallerConfig({ origins: ["https://a.be"], authOrigins: ["https://sso.a.be"], testpage: false }));
    expect(settings).toEqual({ origins: ["https://a.be"], authOrigins: ["https://sso.a.be"], testpage: false });
    expect(JSON.stringify(settings)).not.toMatch(/token/i);
  });
});

describe("exeFileName", () => {
  it("volgt de namen van DafkeDD_EID", () => {
    expect(exeFileName("win32", "x64")).toBe("dafke-eid-windows-x64.exe");
    expect(exeFileName("darwin", "arm64")).toBe("dafke-eid-macos-arm64");
    expect(exeFileName("linux", "x64")).toBe("dafke-eid-linux-x64");
  });
});

describe("de setup met het Rust-programma", () => {
  it("is de enige: de Node-bouw en de aparte testsetup zijn weg", () => {
    expect(read("scripts/build-installer.mjs")).toContain('import("./build-bridge.mjs")');
    expect(existsSync(url("scripts/build-exe.mjs"))).toBe(false);
    expect(read("package.json")).not.toMatch(/postject|build:exe/);
    expect(read(".github/workflows/ci.yml")).not.toMatch(/setup-rust/);
  });
  it("neemt de C-runtime mee op Windows", () => {
    expect(read("bridge/.cargo/config.toml")).toContain("target-feature=+crt-static");
  });
});

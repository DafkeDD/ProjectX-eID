import { describe, expect, it } from "vitest";
import { embeddedSettings, exeFileName } from "../scripts/build-exe.mjs";
import { readInstallerConfig } from "../scripts/build-installer.mjs";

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

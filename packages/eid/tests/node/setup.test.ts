/** De Windows-setup (installer/dafke-eid.iss in de root van ProjectX-eID) moet passen bij het programma. */
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { runCli } from "../../src/node/cli";
import { appDir } from "../../src/node/runtime";

const raw = readFileSync("../../installer/dafke-eid.iss");
const iss = raw.toString("utf8");
const setting = (name: string) => iss.match(new RegExp(`^${name}=(.*)$`, "m"))?.[1]?.trim();

describe("Windows-setup (Inno Setup)", () => {
  it("is UTF-8 met BOM (anders leest Inno Setup é en ü verkeerd)", () => {
    expect([...raw.subarray(0, 3)]).toEqual([0xef, 0xbb, 0xbf]);
  });

  it("installeert per gebruiker in dezelfde map als het losse programma", () => {
    expect(setting("PrivilegesRequired")).toBe("lowest");
    expect(setting("DefaultDirName")).toBe("{localappdata}\\DafkeDD\\eid");
    const dir = appDir({ LOCALAPPDATA: "C:\\Users\\x\\AppData\\Local" }, "win32", "C:\\Users\\x");
    expect(dir).toBe("C:\\Users\\x\\AppData\\Local\\DafkeDD\\eid");
    expect(iss).toContain('DestName: "dafke-eid.exe"');
  });

  it("roept alleen opties aan die de CLI kent", async () => {
    expect(iss).toContain("install --from-setup --silent");
    expect(iss).toContain("uninstall --keep-files --silent");
    for (const flag of ["--origin", "--auth-origin", "--token", "--port", "--no-testpage"]) expect(iss).toContain(flag);
    const help = (await runCli(["--help"])).stdout;
    expect(help).toContain("--from-setup");
    expect(help).toContain("--keep-files");
  });

  it("houdt de vaste AppId en bouwt projectx-eid-setup", () => {
    expect(iss).toContain("AppId={{318FA63C-09B5-4C3B-A80A-0A742BE1826B}");
    expect(setting("OutputBaseFilename")).toBe("projectx-eid-setup");
  });

  it("schrijft standaard geen setup-logboek (de opdrachtregel kan /TOKEN bevatten)", () => {
    expect(setting("SetupLogging")).toBe("no");
  });
});

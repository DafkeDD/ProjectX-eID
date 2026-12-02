import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { bumpVersion, nextVersion } from "../scripts/bump-version.mjs";

describe("nextVersion", () => {
  it("verhoogt patch, minor en major", () => {
    expect(nextVersion("0.1.9", "patch")).toBe("0.1.10");
    expect(nextVersion("0.1.9", "minor")).toBe("0.2.0");
    expect(nextVersion("0.1.9", "major")).toBe("1.0.0");
  });
  it("weigert onbekende delen en ongeldige versies", () => {
    expect(() => nextVersion("0.1.0", "groot")).toThrow(/Onbekend/);
    expect(() => nextVersion("0.1", "patch")).toThrow(/Ongeldige/);
    expect(() => nextVersion("1.0.0-beta", "patch")).toThrow(/Ongeldige/);
  });
});

describe("bumpVersion", () => {
  it("past package.json en package-lock.json samen aan", () => {
    const dir = mkdtempSync(join(tmpdir(), "versie-"));
    writeFileSync(join(dir, "package.json"), JSON.stringify({ name: "x", version: "1.2.3" }));
    writeFileSync(join(dir, "package-lock.json"), JSON.stringify({ name: "x", version: "1.2.3", packages: { "": { version: "1.2.3" } } }));
    expect(bumpVersion(dir, "minor")).toBe("1.3.0");
    expect(JSON.parse(readFileSync(join(dir, "package.json"), "utf8")).version).toBe("1.3.0");
    const lock = JSON.parse(readFileSync(join(dir, "package-lock.json"), "utf8"));
    expect([lock.version, lock.packages[""].version]).toEqual(["1.3.0", "1.3.0"]);
  });
  it("werkt ook zonder package-lock.json", () => {
    const dir = mkdtempSync(join(tmpdir(), "versie-"));
    writeFileSync(join(dir, "package.json"), JSON.stringify({ version: "0.0.1" }));
    expect(bumpVersion(dir, "patch")).toBe("0.0.2");
  });
});

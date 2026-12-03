import { describe, expect, it } from "vitest";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { entries } from "../tsup.config";

const pkg = JSON.parse(readFileSync("package.json", "utf8"));

function walk(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? walk(path) : [path];
  });
}

describe("pakketstructuur", () => {
  it("heeft voor elk subpad in exports een tsup-entry en omgekeerd", () => {
    const fromExports = Object.keys(pkg.exports)
      .filter((key) => key !== "./package.json")
      .map((key) => (key === "." ? "index" : key.slice(2)))
      .sort();
    expect(Object.keys(entries).sort()).toEqual(fromExports);
  });

  it("verwijst in exports naar de juiste dist-bestanden", () => {
    for (const [key, value] of Object.entries<any>(pkg.exports)) {
      if (key === "./package.json") continue;
      const name = key === "." ? "index" : key.slice(2);
      expect(value.import).toEqual({ types: `./dist/${name}.d.ts`, default: `./dist/${name}.js` });
      expect(value.require).toEqual({ types: `./dist/${name}.d.cts`, default: `./dist/${name}.cjs` });
    }
  });

  // Oudere TypeScript-instellingen (moduleResolution "node", bv. NestJS 10) lezen `exports` niet.
  it("heeft typesVersions voor elk subpad (moduleResolution node10)", () => {
    const subpaths = Object.keys(pkg.exports).filter((key) => key !== "." && key !== "./package.json");
    const expected = Object.fromEntries(subpaths.map((key) => [key.slice(2), [`./dist/${key.slice(2)}.d.ts`]]));
    expect(pkg.typesVersions).toEqual({ "*": expected });
  });

  it("heeft een bronbestand voor elke entry", () => {
    for (const source of Object.values(entries)) expect(existsSync(source)).toBe(true);
  });

  it("gebruikt geen Node-API's in core, react en mock (die draaien ook in de browser)", () => {
    const browserSafe = ["core", "react", "mock"].flatMap((dir) => walk(join("src", dir)));
    for (const file of browserSafe) {
      // Commentaar telt niet mee ("geen Buffer" in een uitleg is prima).
      const source = readFileSync(file, "utf8").replace(/\/\*[\s\S]*?\*\//g, "").replace(/\/\/.*$/gm, "");
      expect(source, file).not.toMatch(/from\s+["']node:/);
      expect(source, file).not.toMatch(/\bBuffer\b/);
      expect(source, file).not.toMatch(/\bprocess\./);
    }
  });

  it("laat core, react en mock nooit /node importeren", () => {
    const browserSafe = ["core", "react", "mock"].flatMap((dir) => walk(join("src", dir)));
    for (const file of browserSafe) expect(readFileSync(file, "utf8"), file).not.toMatch(/from\s+["']\.\.\/node/);
  });

  it("zet \"use client\" bovenaan de React-build", () => {
    const config = readFileSync("tsup.config.ts", "utf8");
    expect(config).toContain(`banner: { js: '"use client";' }`);
  });

  it("importeert koffi alleen in /node", () => {
    for (const file of walk("src")) {
      if (file.includes(join("src", "node"))) continue;
      expect(readFileSync(file, "utf8"), file).not.toMatch(/["']koffi["']/);
    }
  });

  it("maakt React en NestJS optionele peer-dependencies", () => {
    expect(pkg.peerDependenciesMeta.react.optional).toBe(true);
    expect(pkg.peerDependenciesMeta["@nestjs/common"].optional).toBe(true);
    expect(pkg.dependencies?.react).toBeUndefined();
    expect(pkg.dependencies?.["@nestjs/common"]).toBeUndefined();
  });

  it("gebruikt in de README en de quickstart alleen publieke subpaden", () => {
    const allowed = new Set(Object.keys(pkg.exports).map((key) => (key === "." ? "@dafkedd/eid" : `@dafkedd/eid/${key.slice(2)}`)));
    for (const file of ["README.md", "docs/aan-de-slag.md"]) {
      for (const [, spec] of readFileSync(file, "utf8").matchAll(/from\s+["'](@dafkedd\/eid[^"']*)["']/g)) {
        expect(allowed.has(spec ?? ""), `${file}: ${spec}`).toBe(true);
      }
    }
  });

  it("publiceert alleen dist, de Claude-skill en de postinstall, openbaar, met de repo ProjectX-eID", () => {
    expect(pkg.files).toEqual(["dist", "skill", "scripts/postinstall.mjs"]);
    expect(pkg.publishConfig?.access).toBe("public");
    expect(pkg.repository.url).toContain("DafkeDD/ProjectX-eID");
    expect(pkg.repository.directory).toBe("packages/eid");
  });
});

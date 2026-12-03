import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { runCli } from "../../src/node/cli";
import { installSkill, postinstallSkipReason, projectDirForPostinstall, renderSkill, skillPath } from "../../src/node/skill";

const TEMPLATE = resolve("skill/SKILL.md");
const { version } = JSON.parse(readFileSync("package.json", "utf8")) as { version: string };

let dir: string;
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "eid-skill-"));
  writeFileSync(join(dir, "package.json"), "{}");
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

describe("skill/SKILL.md", () => {
  it("heeft frontmatter met name en description", () => {
    const text = readFileSync(TEMPLATE, "utf8");
    expect(text).toMatch(/^---\nname: dafkedd-eid\ndescription: .{40,1024}\n---\n/);
  });

  it("noemt alleen subpaden die in exports staan", () => {
    const pkg = JSON.parse(readFileSync("package.json", "utf8")) as { exports: Record<string, unknown> };
    const used = new Set(readFileSync(TEMPLATE, "utf8").match(/@dafkedd\/eid\/[a-z]+(?![a-z/.])/g));
    for (const sub of used) expect(Object.keys(pkg.exports), sub).toContain(`./${sub.slice("@dafkedd/eid/".length)}`);
  });

  it("wordt meegepubliceerd", () => {
    const pkg = JSON.parse(readFileSync("package.json", "utf8")) as { files: string[]; scripts: Record<string, string> };
    expect(pkg.files).toEqual(expect.arrayContaining(["dist", "skill", "scripts/postinstall.mjs"]));
    expect(pkg.scripts.postinstall).toBe("node scripts/postinstall.mjs");
  });
});

describe("renderSkill", () => {
  it("zet de markering na de frontmatter", () => {
    const out = renderSkill("---\nname: x\n---\n# Titel\n", "1.2.3");
    expect(out.startsWith("---\nname: x\n---\n<!-- @dafkedd/eid 1.2.3 ")).toBe(true);
    expect(out.endsWith("# Titel\n")).toBe(true);
  });
});

describe("installSkill", () => {
  it("plaatst, laat staan en werkt bij", () => {
    const first = installSkill({ projectDir: dir, template: TEMPLATE, version: "1.0.0" });
    expect(first).toEqual({ action: "created", path: skillPath(dir) });
    expect(readFileSync(skillPath(dir), "utf8")).toContain("<!-- @dafkedd/eid 1.0.0 ");

    expect(installSkill({ projectDir: dir, template: TEMPLATE, version: "1.0.0" }).action).toBe("unchanged");

    const update = installSkill({ projectDir: dir, template: TEMPLATE, version: "1.1.0" });
    expect(update).toMatchObject({ action: "updated", previousVersion: "1.0.0" });
    expect(readFileSync(skillPath(dir), "utf8")).toContain("<!-- @dafkedd/eid 1.1.0 ");
  });

  it("laat een eigen versie (zonder markering) staan, behalve met force", () => {
    mkdirSync(join(dir, ".claude", "skills", "dafkedd-eid"), { recursive: true });
    writeFileSync(skillPath(dir), "mijn eigen uitleg");
    expect(installSkill({ projectDir: dir, template: TEMPLATE }).action).toBe("kept-own");
    expect(readFileSync(skillPath(dir), "utf8")).toBe("mijn eigen uitleg");
    expect(installSkill({ projectDir: dir, template: TEMPLATE, force: true }).action).toBe("updated");
    expect(readFileSync(skillPath(dir), "utf8")).toContain("name: dafkedd-eid");
  });

  it("geeft een duidelijke fout als de bron ontbreekt", () => {
    expect(() => installSkill({ projectDir: dir, template: join(dir, "bestaat-niet.md") })).toThrow(/npx dafke-eid skill/);
  });
});

describe("dafke-eid skill", () => {
  it("plaatst de skill in de huidige map of in --dir", async () => {
    const result = await runCli(["skill"], { createReader: async () => { throw new Error("niet nodig"); }, cwd: () => dir });
    expect(result.code).toBe(0);
    expect(result.stdout).toContain("Claude-skill geplaatst");
    expect(readFileSync(skillPath(dir), "utf8")).toContain(`<!-- @dafkedd/eid ${version} `);

    const again = await runCli(["skill", "--dir", dir]);
    expect(again.stdout).toContain("al up-to-date");
  });

  it("--force overschrijft een eigen versie", async () => {
    mkdirSync(join(dir, ".claude", "skills", "dafkedd-eid"), { recursive: true });
    writeFileSync(skillPath(dir), "eigen");
    expect((await runCli(["skill", "--dir", dir])).stdout).toContain("eigen versie");
    expect((await runCli(["skill", "--dir", dir, "--force"])).stdout).toContain("bijgewerkt");
  });

  it("--dir zonder pad is een fout", async () => {
    expect((await runCli(["skill", "--dir"])).stderr).toContain("--dir verwacht een pad");
  });
});

describe("postinstall", () => {
  it("vindt het project vanuit node_modules of INIT_CWD", () => {
    const pkgDir = join(dir, "node_modules", "@dafkedd", "eid");
    mkdirSync(pkgDir, { recursive: true });
    expect(projectDirForPostinstall(pkgDir, {})).toBe(dir);
    expect(projectDirForPostinstall(pkgDir, { INIT_CWD: join(dir, "bestaat-niet") })).toBe(dir);

    const pnpmDir = join(dir, "node_modules", ".pnpm", "@dafkedd+eid@1.0.0", "node_modules", "@dafkedd", "eid");
    expect(projectDirForPostinstall(pnpmDir, {})).toBe(dir);
  });

  it("doet niets in de eigen monorepo (geen node_modules in het pad)", () => {
    expect(projectDirForPostinstall(resolve("."), { INIT_CWD: dir })).toBeUndefined();
  });

  it("slaat over bij DAFKE_EID_SKILL=0, globale installatie en CI", () => {
    expect(postinstallSkipReason({})).toBeUndefined();
    expect(postinstallSkipReason({ DAFKE_EID_SKILL: "0" })).toBeDefined();
    expect(postinstallSkipReason({ npm_config_global: "true" })).toBeDefined();
    expect(postinstallSkipReason({ CI: "true" })).toBeDefined();
    expect(postinstallSkipReason({ CI: "true", DAFKE_EID_SKILL: "1" })).toBeUndefined();
  });
});

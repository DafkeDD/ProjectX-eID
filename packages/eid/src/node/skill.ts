/**
 * Claude Code-skill meeleveren: `skill/SKILL.md` uit dit pakket naar
 * `<project>/.claude/skills/dafkedd-eid/SKILL.md` kopiëren, zodat Claude in dat project weet hoe
 * @dafkedd/eid werkt.
 *
 * Twee wegen, dezelfde code:
 * - `npx dafke-eid skill` (expliciet, werkt altijd, ook met pnpm/bun/--ignore-scripts);
 * - de postinstall van het pakket (scripts/postinstall.mjs), best effort.
 *
 * Een geplaatste skill draagt een markering met de versie. Alleen een bestand MET markering wordt
 * bijgewerkt; haal je de markering weg, dan is het bestand van jou en blijft het staan.
 */
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { VERSION } from "../version";

export const SKILL_NAME = "dafkedd-eid";
export const SKILL_MARKER = "<!-- @dafkedd/eid";
const MARKER_RE = /<!-- @dafkedd\/eid ([^\s]+) /;

export type SkillAction = "created" | "updated" | "unchanged" | "kept-own";

export interface SkillResult {
  action: SkillAction;
  path: string;
  /** Versie in het bestaande bestand (alleen bij updated/unchanged). */
  previousVersion?: string;
}

export interface InstallSkillOptions {
  /** Projectmap (met package.json). */
  projectDir: string;
  /** Ook een bestand zonder markering (eigen versie) overschrijven. */
  force?: boolean;
  /** Bron, standaard skill/SKILL.md naast dist/. */
  template?: string;
  version?: string;
}

/** skill/SKILL.md in het pakket: naast dist/ (gepubliceerd) of twee mappen hoger (src/node/). */
export function defaultTemplatePath(): string {
  const here = dirname(fileURLToPath(import.meta.url));
  const candidates = [resolve(here, "..", "skill", "SKILL.md"), resolve(here, "..", "..", "skill", "SKILL.md")];
  return candidates.find((path) => existsSync(path)) ?? candidates[0]!;
}

/** Zet de markering met versie net na de frontmatter (die moet bovenaan blijven staan). */
export function renderSkill(template: string, version: string): string {
  const marker = `${SKILL_MARKER} ${version} — automatisch geplaatst door "dafke-eid skill"; haal deze regel weg om het bestand zelf te beheren -->`;
  const match = /^---\r?\n[\s\S]*?\r?\n---\r?\n/.exec(template);
  if (!match) return `${marker}\n\n${template}`;
  return `${match[0]}${marker}\n${template.slice(match[0].length)}`;
}

export function skillPath(projectDir: string): string {
  return join(projectDir, ".claude", "skills", SKILL_NAME, "SKILL.md");
}

export function installSkill(options: InstallSkillOptions): SkillResult {
  const version = options.version ?? VERSION;
  const template = options.template ?? defaultTemplatePath();
  if (!existsSync(template)) throw new Error(`De skill zit niet bij deze versie van het programma (${template} ontbreekt). Gebruik "npx dafke-eid skill" vanuit een project met @dafkedd/eid.`);
  const content = renderSkill(readFileSync(template, "utf8"), version);
  const path = skillPath(options.projectDir);

  if (existsSync(path)) {
    const current = readFileSync(path, "utf8");
    const previousVersion = MARKER_RE.exec(current)?.[1];
    if (previousVersion === undefined && !options.force) return { action: "kept-own", path };
    if (current === content) return { action: "unchanged", path, ...(previousVersion ? { previousVersion } : {}) };
    writeFileSync(path, content);
    return { action: "updated", path, ...(previousVersion ? { previousVersion } : {}) };
  }

  mkdirSync(dirname(path), { recursive: true });
  writeFileSync(path, content);
  return { action: "created", path };
}

/**
 * Projectmap voor de postinstall: INIT_CWD (npm, yarn en pnpm zetten die op de map waar
 * `install` gestart werd), anders alles vóór de eerste node_modules in het pad van het pakket.
 * Geeft undefined als het pakket niet in een node_modules zit (bv. in zijn eigen monorepo).
 */
export function projectDirForPostinstall(packageDir: string, env: Record<string, string | undefined>): string | undefined {
  const marker = `${sep}node_modules${sep}`;
  const index = packageDir.indexOf(marker);
  if (index < 0) return undefined;
  const fromPath = packageDir.slice(0, index);
  const initCwd = env.INIT_CWD;
  const dir = initCwd && existsSync(join(initCwd, "package.json")) ? initCwd : fromPath;
  return existsSync(join(dir, "package.json")) ? dir : undefined;
}

/** Redenen om bij postinstall niets te doen (dan geen enkele uitvoer). */
export function postinstallSkipReason(env: Record<string, string | undefined>): string | undefined {
  const flag = (env.DAFKE_EID_SKILL ?? "").toLowerCase();
  if (flag === "0" || flag === "false" || flag === "off") return "DAFKE_EID_SKILL=0";
  if (env.npm_config_global === "true") return "globale installatie";
  if (env.CI && env.CI !== "0" && env.CI.toLowerCase() !== "false" && flag !== "1") return "CI";
  return undefined;
}

export function describeSkillResult(result: SkillResult, version: string = VERSION): string {
  switch (result.action) {
    case "created":
      return `Claude-skill geplaatst: ${result.path}\n`;
    case "updated":
      return `Claude-skill bijgewerkt${result.previousVersion ? ` van ${result.previousVersion}` : ""} naar ${version}: ${result.path}\n`;
    case "unchanged":
      return `Claude-skill is al up-to-date (${version}): ${result.path}\n`;
    case "kept-own":
      return `Claude-skill niet aangeraakt: ${result.path} is een eigen versie (geen markering). Overschrijven met --force.\n`;
  }
}

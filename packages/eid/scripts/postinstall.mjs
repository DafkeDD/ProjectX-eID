// Postinstall van @dafkedd/eid: zet de Claude Code-skill in het project dat het pakket installeert
// (.claude/skills/dafkedd-eid/SKILL.md). Best effort: faalt nooit en zwijgt als er niets te doen is.
//
// Niet uitgevoerd? (pnpm 10, bun, --ignore-scripts, CI) → `npx dafke-eid skill`.
// Uitzetten: DAFKE_EID_SKILL=0. In CI alleen met DAFKE_EID_SKILL=1.
import { existsSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

try {
  const packageDir = resolve(dirname(fileURLToPath(import.meta.url)), "..");
  const skillModule = resolve(packageDir, "dist", "skill.js");
  // In de eigen monorepo bestaat dist/ pas na het bouwen; dan is er ook geen project om te bedienen.
  if (existsSync(skillModule)) {
    const skill = await import(pathToFileURL(skillModule).href);
    const env = process.env;
    const projectDir = skill.postinstallSkipReason(env) ? undefined : skill.projectDirForPostinstall(packageDir, env);
    if (projectDir) {
      const result = skill.installSkill({ projectDir });
      if (result.action === "created" || result.action === "updated") {
        process.stdout.write(`@dafkedd/eid: ${skill.describeSkillResult(result)}`);
      }
    }
  }
} catch (error) {
  process.stderr.write(`@dafkedd/eid: Claude-skill niet geplaatst (${error instanceof Error ? error.message : String(error)}). Doe het zelf met "npx dafke-eid skill".\n`);
}

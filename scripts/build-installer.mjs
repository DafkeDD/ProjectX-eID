#!/usr/bin/env node
/**
 * Bouwt de Windows-setup van het eID-programma (dafke-eid) met de websites van ProjectX ingebakken.
 * Eindgebruikers dubbelklikken de setup: geen admin nodig, start automatisch bij aanmelden.
 *
 *   npm run build:installer                 → public/downloads/projectx-eid-setup.exe
 *   npm run build:installer -- --dry-run    → toont alleen de stappen
 *
 * Vereist (alleen op Windows):
 *   - een kopie van de DafkeDD_EID-repo met `npm install` gedaan; pad via DAFKE_EID_REPO
 *     of --eid-repo (standaard ../DafkeDD_EID)
 *   - Node 22 of 24
 *   - Inno Setup 6.3+ (winget install JRSoftware.InnoSetup), of het pad naar ISCC.exe in ISCC
 *
 * Instellingen: installer/eid-installer.json. Er wordt bewust GEEN token ingebakken: iedereen die
 * de setup downloadt, kan het eruit halen.
 */
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");

/** Controleert en normaliseert installer/eid-installer.json. Gooit een fout met uitleg. */
export function readInstallerConfig(raw) {
  if (!raw || typeof raw !== "object") throw new Error("eid-installer.json: verwacht een object");
  if ("token" in raw) {
    throw new Error("eid-installer.json: zet geen token in de setup, die is niet geheim. Geef een token per pc mee (/TOKEN=… bij stil installeren).");
  }
  const list = (key) => {
    const value = raw[key] ?? [];
    if (!Array.isArray(value) || !value.every((v) => typeof v === "string")) throw new Error(`eid-installer.json: "${key}" moet een lijst van teksten zijn`);
    return value.map((v) => v.trim()).filter(Boolean);
  };
  const origins = list("origins");
  const authOrigins = list("authOrigins");
  if (origins.length === 0) throw new Error('eid-installer.json: "origins" mag niet leeg zijn');
  for (const origin of [...origins, ...authOrigins]) {
    if (!/^https?:\/\/[^/\s]+$/.test(origin)) throw new Error(`eid-installer.json: "${origin}" is geen origin (bv. https://app.voorbeeld.be, zonder pad of / op het einde)`);
    if (origin.startsWith("http://") && !/^http:\/\/(localhost|127\.0\.0\.1)(:\d+)?$/.test(origin)) {
      throw new Error(`eid-installer.json: "${origin}" gebruikt http; alleen localhost mag zonder https`);
    }
  }
  for (const origin of authOrigins) {
    if (origin.includes("*")) throw new Error(`eid-installer.json: "${origin}": geen jokers in authOrigins (aanmelden met PIN)`);
  }
  const setupName = raw.setupName ?? "projectx-eid-setup";
  if (typeof setupName !== "string" || !/^[\w.-]+$/.test(setupName)) throw new Error('eid-installer.json: "setupName" mag alleen letters, cijfers, - _ . bevatten');
  return { origins, authOrigins, testpage: raw.testpage !== false, setupName };
}

/** De commando's om programma en setup te bouwen (zonder ze uit te voeren). */
export function installerSteps(config, { eidRepo, outDir, workDir, iscc = "ISCC.exe", node = "node" }) {
  const exeArgs = [join(eidRepo, "scripts", "build-exe.mjs")];
  for (const origin of config.origins) exeArgs.push("--origin", origin);
  for (const origin of config.authOrigins) exeArgs.push("--auth-origin", origin);
  if (!config.testpage) exeArgs.push("--no-testpage");
  exeArgs.push("--out", workDir);
  const version = JSON.parse(readFileSync(join(eidRepo, "packages", "eid", "package.json"), "utf8")).version;
  const exe = join(workDir, "dafke-eid-windows-x64.exe");
  return {
    version,
    exe,
    setup: join(outDir, `${config.setupName}.exe`),
    steps: [
      { command: node, args: exeArgs, cwd: eidRepo },
      {
        command: iscc,
        args: [`/DAppVersion=${version}`, `/DSourceExe=${exe}`, `/DOutputDir=${outDir}`, `/F${config.setupName}`, "/Q", join(eidRepo, "installer", "dafke-eid.iss")],
        cwd: eidRepo,
      },
    ],
  };
}

function findIscc() {
  const candidates = [
    process.env.ISCC,
    join(process.env["ProgramFiles(x86)"] ?? "C:\\Program Files (x86)", "Inno Setup 6", "ISCC.exe"),
    join(process.env.ProgramFiles ?? "C:\\Program Files", "Inno Setup 6", "ISCC.exe"),
    join(process.env.LOCALAPPDATA ?? "", "Programs", "Inno Setup 6", "ISCC.exe"),
  ].filter(Boolean);
  return candidates.find((path) => existsSync(path));
}

function main() {
  const { values } = parseArgs({ options: { "eid-repo": { type: "string" }, "dry-run": { type: "boolean" } } });
  const eidRepo = resolve(values["eid-repo"] ?? process.env.DAFKE_EID_REPO ?? join(ROOT, "..", "DafkeDD_EID"));
  if (!existsSync(join(eidRepo, "scripts", "build-exe.mjs"))) {
    console.error(`DafkeDD_EID-repo niet gevonden in ${eidRepo}.\nGeef het pad mee: DAFKE_EID_REPO=<pad> of --eid-repo <pad>.`);
    process.exit(1);
  }
  const config = readInstallerConfig(JSON.parse(readFileSync(join(ROOT, "installer", "eid-installer.json"), "utf8")));
  const dryRun = values["dry-run"] ?? false;
  if (!dryRun && process.platform !== "win32") {
    console.error("De setup kan alleen op Windows gebouwd worden (Inno Setup). Gebruik --dry-run om de stappen te zien.");
    process.exit(1);
  }
  const iscc = dryRun ? "ISCC.exe" : findIscc();
  if (!iscc) {
    console.error("Inno Setup (ISCC.exe) niet gevonden. Installeer het met: winget install JRSoftware.InnoSetup\nof zet het pad in de omgevingsvariabele ISCC.");
    process.exit(1);
  }
  const plan = installerSteps(config, {
    eidRepo,
    outDir: join(ROOT, "public", "downloads"),
    workDir: join(ROOT, "build", "installer"),
    iscc,
    node: process.execPath,
  });
  console.log(`▸ dafke-eid ${plan.version}, toegelaten: ${config.origins.join(", ")}`);
  for (const step of plan.steps) {
    console.log(`▸ ${[step.command, ...step.args].join(" ")}`);
    if (!dryRun) execFileSync(step.command, step.args, { cwd: step.cwd, stdio: "inherit" });
  }
  if (dryRun) return;
  const hash = createHash("sha256").update(readFileSync(plan.setup)).digest("hex");
  writeFileSync(`${plan.setup}.sha256`, `${hash}  ${config.setupName}.exe\n`);
  console.log(`✓ ${plan.setup}\n  sha256 ${hash}`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) main();

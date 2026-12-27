#!/usr/bin/env node
/**
 * Bouwt de Windows-setup van het eID-programma (dafke-eid) met de websites van ProjectX ingebakken.
 * Eindgebruikers dubbelklikken de setup: geen admin nodig, start automatisch bij aanmelden.
 *
 *   npm run build:installer                → public/downloads/projectx-eid-setup.exe (+ .sha256)
 *   npm run build:installer -- --out <map> → setup in een andere map
 *   npm run build:installer -- --rust      → build/installer/projectx-eid-setup-rust.exe: testsetup met het
 *                                            programma uit bridge/ (Rust); de gewone setup blijft Node
 *
 * Alles zit in deze repo: het programma komt uit het pakket @dafkedd/eid (scripts/build-exe.mjs),
 * de setup uit installer/dafke-eid.iss. Vereist (alleen op Windows): Node 22 of 24 en Inno Setup 6.3+
 * (winget install JRSoftware.InnoSetup), of het pad naar ISCC.exe in ISCC.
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

/** Dezelfde instellingen, andere bestandsnaam: de testsetup met het Rust-programma. */
export function rustConfig(config) {
  return { ...config, setupName: `${config.setupName}-rust` };
}

/** Het ISCC-commando dat de setup bouwt rond het programma `exe`. */
export function setupCommand(config, { version, exe, outDir, iscc = "ISCC.exe", script = join(ROOT, "installer", "dafke-eid.iss") }) {
  return {
    command: iscc,
    args: [`/DAppVersion=${version}`, `/DSourceExe=${exe}`, `/DOutputDir=${outDir}`, `/F${config.setupName}`, "/Q", script],
    setup: join(outDir, `${config.setupName}.exe`),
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

async function main() {
  const { values } = parseArgs({ options: { out: { type: "string" }, rust: { type: "boolean", default: false } } });
  // De testsetup komt nooit in public/downloads: die map gaat mee in de website.
  const outDir = resolve(values.out ?? (values.rust ? join(ROOT, "build", "installer") : join(ROOT, "public", "downloads")));
  const settings = readInstallerConfig(JSON.parse(readFileSync(join(ROOT, "installer", "eid-installer.json"), "utf8")));
  const config = values.rust ? rustConfig(settings) : settings;
  if (process.platform !== "win32") {
    console.error("De setup kan alleen op Windows gebouwd worden (Inno Setup). Het programma alleen: node scripts/build-exe.mjs");
    process.exit(1);
  }
  const iscc = findIscc();
  if (!iscc) {
    console.error("Inno Setup (ISCC.exe) niet gevonden. Installeer het met: winget install JRSoftware.InnoSetup\nof zet het pad in de omgevingsvariabele ISCC.");
    process.exit(1);
  }
  const { exe, version } = values.rust
    ? await (await import("./build-bridge.mjs")).buildBridge()
    : await (await import("./build-exe.mjs")).buildExe();
  const step = setupCommand(config, { version, exe, outDir, iscc });
  console.log(`▸ Setup bouwen: ${[step.command, ...step.args].join(" ")}`);
  execFileSync(step.command, step.args, { stdio: "inherit" });
  const hash = createHash("sha256").update(readFileSync(step.setup)).digest("hex");
  writeFileSync(`${step.setup}.sha256`, `${hash}  ${config.setupName}.exe\n`);
  console.log(`✓ ${step.setup}\n  sha256 ${hash}`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  main().catch((error) => {
    console.error(error instanceof Error ? error.message : error);
    process.exit(1);
  });
}

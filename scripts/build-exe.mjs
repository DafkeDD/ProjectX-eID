#!/usr/bin/env node
/**
 * Bouwt het eID-programma (dafke-eid) als zelfstandig programma (Node "single executable
 * application") uit het meegeleverde pakket @dafkedd/eid, met de websites van ProjectX ingebakken.
 * De gebruiker hoeft geen Node te hebben. Gebaseerd op scripts/build-exe.mjs van DafkeDD_EID.
 *
 *   node scripts/build-exe.mjs [--out <map>]   → <map>/dafke-eid-<os>-<arch>[.exe] (standaard build/installer)
 *
 * Instellingen: installer/eid-installer.json (zelfde controles als build-installer.mjs).
 * Gebouwd met de Node die dit script draait: bouw de Windows-.exe op Windows, met Node 22 of 24.
 */
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const SEA_FUSE = "NODE_SEA_FUSE_fce680ab2cc467b6e072b8b5df1996b2";

/** Wat in het programma gebakken wordt. Nooit een token: dat is niet geheim in een download. */
export function embeddedSettings(config) {
  const embedded = { origins: config.origins };
  if (config.authOrigins.length) embedded.authOrigins = config.authOrigins;
  if (!config.testpage) embedded.testpage = false;
  return embedded;
}

/** Naam van het programma voor dit platform, zoals in DafkeDD_EID. */
export function exeFileName(platform = process.platform, arch = process.arch) {
  const os = platform === "win32" ? "windows" : platform === "darwin" ? "macos" : platform;
  return `dafke-eid-${os}-${arch}${platform === "win32" ? ".exe" : ""}`;
}

/** Map van een pakket, ook als het package.json niet exporteert. */
function packageDir(file, name) {
  let dir = dirname(file);
  while (!existsSync(join(dir, "package.json")) || JSON.parse(readFileSync(join(dir, "package.json"), "utf8")).name !== name) {
    const parent = dirname(dir);
    if (parent === dir) throw new Error(`${name} niet gevonden`);
    dir = parent;
  }
  return dir;
}

function tryRun(command, args) {
  try {
    execFileSync(command, args, { stdio: "ignore" });
    return true;
  } catch {
    return false;
  }
}

export async function buildExe({ outDir = join(ROOT, "build", "installer") } = {}) {
  const { readInstallerConfig } = await import("./build-installer.mjs");
  const { build } = await import("esbuild");
  const config = readInstallerConfig(JSON.parse(readFileSync(join(ROOT, "installer", "eid-installer.json"), "utf8")));
  const require = createRequire(join(ROOT, "package.json"));
  const pkgDir = dirname(require.resolve("@dafkedd/eid/package.json"));
  const version = JSON.parse(readFileSync(join(pkgDir, "package.json"), "utf8")).version;
  const koffiDir = packageDir(require.resolve("koffi", { paths: [pkgDir] }), "koffi");
  const koffiRequire = createRequire(join(koffiDir, "package.json"));
  const { platform, arch } = process;
  const addon = join(dirname(koffiRequire.resolve(`@koromix/koffi-${platform}-${arch}/package.json`)), `${platform}_${arch}`, "koffi.node");
  if (!existsSync(addon)) throw new Error(`koffi.node niet gevonden op ${addon}`);

  const work = join(ROOT, "build", "sea", `${platform}-${arch}`);
  const exe = join(outDir, exeFileName());
  rmSync(work, { recursive: true, force: true });
  mkdirSync(work, { recursive: true });
  mkdirSync(outDir, { recursive: true });

  console.log(`▸ Bundelen: dafke-eid ${version} voor ${platform}-${arch}`);
  const bundle = join(work, "dafke-eid.cjs");
  await build({
    entryPoints: [join(pkgDir, "dist", "cli.js")],
    outfile: bundle,
    bundle: true,
    platform: "node",
    format: "cjs",
    target: "node22",
    external: ["@koromix/*"],
    alias: { koffi: join(koffiDir, "index.cjs") },
    define: { __DAFKEDD_EID_EMBEDDED__: JSON.stringify(JSON.stringify(embeddedSettings(config))) },
    legalComments: "none",
    logLevel: "warning",
  });

  console.log("▸ SEA-blob maken");
  const blob = join(work, "sea-prep.blob");
  const seaConfig = join(work, "sea-config.json");
  writeFileSync(
    seaConfig,
    JSON.stringify({ main: bundle, output: blob, disableExperimentalSEAWarning: true, useSnapshot: false, useCodeCache: false, assets: { "koffi.node": addon } }),
  );
  execFileSync(process.execPath, ["--experimental-sea-config", seaConfig], { stdio: "inherit" });

  console.log(`▸ Programma maken: ${exe}`);
  rmSync(exe, { force: true });
  copyFileSync(process.execPath, exe);
  if (platform === "win32") tryRun("signtool", ["remove", "/s", exe]);
  else if (platform === "darwin") tryRun("codesign", ["--remove-signature", exe]);
  const postject = require.resolve("postject/dist/cli.js");
  const args = [postject, exe, "NODE_SEA_BLOB", blob, "--sentinel-fuse", SEA_FUSE];
  if (platform === "darwin") args.push("--macho-segment-name", "NODE_SEA");
  execFileSync(process.execPath, args, { stdio: "inherit" });
  if (platform === "darwin") execFileSync("codesign", ["--sign", "-", "--force", exe], { stdio: "inherit" });

  const reported = execFileSync(exe, ["--version"], { encoding: "utf8" }).trim();
  if (reported !== version) throw new Error(`Programma meldt versie "${reported}", verwacht "${version}"`);
  const hash = createHash("sha256").update(readFileSync(exe)).digest("hex");
  console.log(`✓ ${exe} (${(statSync(exe).size / 1024 / 1024).toFixed(1)} MB), ingebakken: ${config.origins.join(", ")}`);
  return { exe, version, sha256: hash };
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const { values } = parseArgs({ options: { out: { type: "string" } } });
  buildExe(values.out ? { outDir: resolve(values.out) } : {}).catch((error) => {
    console.error(error instanceof Error ? error.message : error);
    process.exit(1);
  });
}

#!/usr/bin/env node
/**
 * Verhoogt de versie in package.json en package-lock.json.
 *
 *   npm run version:patch   0.1.0 → 0.1.1
 *   npm run version:minor   0.1.0 → 0.2.0
 *   npm run version:major   0.1.0 → 1.0.0
 *
 * Maakt geen commit en geen tag: de tag en de release maakt de workflow op de branch `release`.
 */
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");

/** Volgende versie, of een fout bij een onbekend deel of een ongeldige versie. */
export function nextVersion(version, part) {
  const match = /^(\d+)\.(\d+)\.(\d+)$/.exec(version);
  if (!match) throw new Error(`Ongeldige versie "${version}" (verwacht x.y.z)`);
  const [major, minor, patch] = match.slice(1).map(Number);
  if (part === "patch") return `${major}.${minor}.${patch + 1}`;
  if (part === "minor") return `${major}.${minor + 1}.0`;
  if (part === "major") return `${major + 1}.0.0`;
  throw new Error(`Onbekend deel "${part}" (patch, minor of major)`);
}

/** Past de versie aan in package.json en package-lock.json in `dir`. Geeft de nieuwe versie terug. */
export function bumpVersion(dir, part) {
  const pkgPath = join(dir, "package.json");
  const pkg = JSON.parse(readFileSync(pkgPath, "utf8"));
  const version = nextVersion(pkg.version, part);
  pkg.version = version;
  writeFileSync(pkgPath, `${JSON.stringify(pkg, null, 2)}\n`);
  const lockPath = join(dir, "package-lock.json");
  try {
    const lock = JSON.parse(readFileSync(lockPath, "utf8"));
    lock.version = version;
    if (lock.packages?.[""]) lock.packages[""].version = version;
    writeFileSync(lockPath, `${JSON.stringify(lock, null, 2)}\n`);
  } catch (error) {
    if (error.code !== "ENOENT") throw error;
  }
  return version;
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  try {
    console.log(`v${bumpVersion(ROOT, process.argv[2])}`);
  } catch (error) {
    console.error(error.message);
    process.exit(1);
  }
}

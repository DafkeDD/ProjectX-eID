import { readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { SETUP_URL } from "./eid-view";

/** Wat de downloadpagina over de Windows-setup weet. Alleen op de server gebruiken (leest bestanden). */
export interface SetupInfo {
  url: string;
  /** Bestandsnaam bij het opslaan, met versie: projectx-eid-setup-0.1.1.exe. */
  fileName: string;
  /** Grootte in bytes, als de setup in public/ staat (zoals in het Docker-image). */
  size?: number;
  /** SHA-256 uit het .sha256-bestand naast de setup. */
  sha256?: string;
}

/** Zoekt de setup in `publicDir` als SETUP_URL een lokaal pad is; een extern adres wordt gewoon doorgegeven. */
export function setupInfo(version: string, publicDir = join(process.cwd(), "public"), url = SETUP_URL): SetupInfo {
  const info: SetupInfo = { url, fileName: `projectx-eid-setup-${version}.exe` };
  if (!url.startsWith("/")) return info;
  // Alleen bij het bouwen (de pagina is statisch): niet laten meetracen in .next/standalone.
  const file = join(/*turbopackIgnore: true*/ publicDir, ...url.split("/").filter(Boolean));
  try {
    info.size = statSync(file).size;
  } catch {
    return info;
  }
  try {
    const hash = /^[0-9a-f]{64}/i.exec(readFileSync(`${file}.sha256`, "utf8").trim());
    if (hash) info.sha256 = hash[0].toLowerCase();
  } catch {
    // geen .sha256: dan tonen we geen controlesom
  }
  return info;
}

/** 4,2 MB */
export function formatSize(bytes: number, locale = "nl-BE"): string {
  const mb = bytes / (1024 * 1024);
  return `${mb.toLocaleString(locale, { maximumFractionDigits: 1 })} MB`;
}

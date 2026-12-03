import { mkdtempSync, mkdirSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import pkg from "../package.json";
import { formatSize, setupInfo } from "@/lib/download";
import { DOWNLOAD_TEXT, LANGS, formatNoteDate, pickLang } from "@/lib/download-text";
import { RELEASE_NOTES, releaseNote } from "@/lib/releasenotes";

describe("releasenotes", () => {
  it("bevatten de huidige versie uit package.json, in het Nederlands en het Frans", () => {
    const note = releaseNote(pkg.version);
    expect(note, `voeg releasenotes voor ${pkg.version} toe in lib/releasenotes.ts`).toBeDefined();
    expect(note!.nl.length).toBeGreaterThan(0);
    expect(note!.fr.length).toBe(note!.nl.length);
  });

  it("staan nieuwste eerst, met unieke versies en geldige datums", () => {
    const versions = RELEASE_NOTES.map((n) => n.version);
    expect(new Set(versions).size).toBe(versions.length);
    expect(versions[0]).toBe(pkg.version);
    for (const note of RELEASE_NOTES) expect(note.date).toMatch(/^\d{4}-\d{2}-\d{2}$/);
  });
});

describe("teksten", () => {
  it("hebben elke sleutel in beide talen", () => {
    const keys = Object.keys(DOWNLOAD_TEXT.nl).sort();
    for (const lang of LANGS) expect(Object.keys(DOWNLOAD_TEXT[lang]).sort()).toEqual(keys);
  });

  it("kiest de taal uit ?lang=, anders uit de browser", () => {
    expect(pickLang("fr")).toBe("fr");
    expect(pickLang("nl", "fr-BE")).toBe("nl");
    expect(pickLang(null, "fr-BE")).toBe("fr");
    expect(pickLang("de", "en-US")).toBe("nl");
  });

  it("maakt datums op per taal", () => {
    expect(formatNoteDate("2026-12-03", "nl")).toBe("3 december 2026");
    expect(formatNoteDate("2026-12-03", "fr")).toBe("3 décembre 2026");
  });
});

describe("setupInfo", () => {
  it("leest grootte en controlesom van de setup in public/", () => {
    const dir = mkdtempSync(join(tmpdir(), "dl-"));
    mkdirSync(join(dir, "downloads"));
    writeFileSync(join(dir, "downloads", "projectx-eid-setup.exe"), Buffer.alloc(2048));
    const hash = "a".repeat(64);
    writeFileSync(join(dir, "downloads", "projectx-eid-setup.exe.sha256"), `${hash}  projectx-eid-setup.exe\n`);
    expect(setupInfo("1.2.3", dir, "/downloads/projectx-eid-setup.exe")).toEqual({
      url: "/downloads/projectx-eid-setup.exe",
      fileName: "projectx-eid-setup-1.2.3.exe",
      size: 2048,
      sha256: hash,
    });
  });

  it("werkt zonder setup (lokaal) en met een extern adres", () => {
    const dir = mkdtempSync(join(tmpdir(), "dl-"));
    expect(setupInfo("1.2.3", dir, "/downloads/projectx-eid-setup.exe")).toEqual({
      url: "/downloads/projectx-eid-setup.exe",
      fileName: "projectx-eid-setup-1.2.3.exe",
    });
    expect(setupInfo("1.2.3", dir, "https://example.com/setup.exe").size).toBeUndefined();
  });

  it("toont de grootte in MB", () => {
    expect(formatSize(4.25 * 1024 * 1024)).toBe("4,3 MB");
  });
});

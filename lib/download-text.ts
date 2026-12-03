/** Teksten van de downloadpagina in het Nederlands en het Frans. */
export type Lang = "nl" | "fr";

export const LANGS: Lang[] = ["nl", "fr"];

export interface DownloadText {
  title: string;
  tagline: string;
  available: string;
  download: (version: string) => string;
  requirements: string;
  size: string;
  checksum: string;
  notesTitle: string;
  older: string;
  noNotes: string;
  silent: string;
  back: string;
}

export const DOWNLOAD_TEXT: Record<Lang, DownloadText> = {
  nl: {
    title: "eID-programma",
    tagline: "Lees je Belgische eID in ProjectX",
    available: "beschikbare versie",
    download: (v) => `Download ProjectX eID ${v}`,
    requirements: "Windows 10 of 11 · geen beheerdersrechten nodig · start daarna vanzelf",
    size: "Grootte",
    checksum: "SHA-256",
    notesTitle: "Releasenotes",
    older: "Vorige versies",
    noNotes: "Nog geen releasenotes voor deze versie.",
    silent: "Voor IT: stil installeren met",
    back: "Naar ProjectX",
  },
  fr: {
    title: "Programme eID",
    tagline: "Lisez votre carte eID belge dans ProjectX",
    available: "version disponible",
    download: (v) => `Télécharger ProjectX eID ${v}`,
    requirements: "Windows 10 ou 11 · sans droits d'administrateur · démarre ensuite automatiquement",
    size: "Taille",
    checksum: "SHA-256",
    notesTitle: "Notes de version",
    older: "Versions précédentes",
    noNotes: "Pas encore de notes pour cette version.",
    silent: "Pour l'IT : installation silencieuse avec",
    back: "Vers ProjectX",
  },
};

/** Taal uit ?lang= of de browsertaal; standaard Nederlands. */
export function pickLang(param: string | null | undefined, browser?: string): Lang {
  if (param === "nl" || param === "fr") return param;
  return browser?.toLowerCase().startsWith("fr") ? "fr" : "nl";
}

/** 3 december 2026 / 3 décembre 2026 */
export function formatNoteDate(date: string, lang: Lang): string {
  const d = new Date(`${date}T12:00:00Z`);
  return d.toLocaleDateString(lang === "fr" ? "fr-BE" : "nl-BE", { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });
}

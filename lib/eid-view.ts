import type { EidCardData, EidPhase } from "@dafkedd/eid/react";
import { formatAddress, formatDate, formatNationalNumber, fullName, photoDataUrl } from "@dafkedd/eid/react";

/** Waar de Windows-setup van het eID-programma te downloaden is (zie npm run build:installer). */
export const SETUP_URL = process.env.NEXT_PUBLIC_EID_SETUP_URL || "/downloads/projectx-eid-setup.exe";

/** Fases waarin de gebruiker waarschijnlijk het eID-programma moet installeren of bijwerken. */
export function needsInstall(phase: EidPhase): boolean {
  return phase === "no-bridge" || phase === "bridge-outdated";
}

export type Tone = "ok" | "warn" | "err" | "info";

/** Uitleg per fase van useEid(), voor de statusregel. */
export const PHASE_TEXT: Record<EidPhase, { text: string; tone: Tone }> = {
  connecting: { text: "Verbinden met de eID-lezer…", tone: "info" },
  "no-bridge": { text: "Het eID-programma (dafke-eid) draait niet, of deze website is niet toegelaten.", tone: "err" },
  "bridge-outdated": { text: "Het eID-programma moet bijgewerkt worden.", tone: "warn" },
  "no-reader": { text: "Sluit een kaartlezer aan.", tone: "warn" },
  "no-card": { text: "Steek je eID in de lezer.", tone: "info" },
  ready: { text: "Kaart gevonden.", tone: "info" },
  reading: { text: "Bezig met lezen…", tone: "info" },
  done: { text: "Kaart gelezen.", tone: "ok" },
  error: { text: "Lezen mislukt.", tone: "err" },
};

const GENDER: Record<EidCardData["identity"]["gender"], string> = { male: "man", female: "vrouw", unknown: "onbekend" };

export interface EidRow {
  label: string;
  value: string;
  /** Persoonsgegeven dat standaard afgeschermd wordt. */
  sensitive?: boolean;
}

export interface EidView {
  name: string;
  photo?: string;
  rows: EidRow[];
}

/** Rijksregisternummer afschermen: alleen het geboortedeel blijft zichtbaar ("85.03.15-•••.••"). */
export function maskNationalNumber(nationalNumber: string): string {
  const formatted = formatNationalNumber(nationalNumber);
  return formatted.replace(/-.*$/, "-•••.••");
}

/** Zet gelezen kaartgegevens om naar wat de pagina toont. Gevoelige velden alleen met `reveal`. */
export function toEidView(card: EidCardData, reveal = false): EidView {
  const { identity, address } = card;
  const rows: EidRow[] = [
    {
      label: "Rijksregisternummer",
      value: reveal ? formatNationalNumber(identity.nationalNumber) : maskNationalNumber(identity.nationalNumber),
      sensitive: true,
    },
    { label: "Geboren", value: [formatDate(identity.dateOfBirth) || identity.dateOfBirthRaw, identity.placeOfBirth].filter(Boolean).join(", ") },
    { label: "Geslacht", value: GENDER[identity.gender] },
    { label: "Nationaliteit", value: identity.nationality },
    { label: "Adres", value: reveal ? formatAddress(address) : `${address.zipCode} ${address.municipality}`.trim(), sensitive: true },
    { label: "Kaartnummer", value: identity.cardNumber },
    { label: "Geldig", value: `${formatDate(identity.validFrom)} tot ${formatDate(identity.validUntil)}` },
    { label: "Uitgereikt in", value: identity.issuingMunicipality },
  ];
  const photo = photoDataUrl(card.photo);
  return { name: fullName(identity), ...(photo ? { photo } : {}), rows };
}

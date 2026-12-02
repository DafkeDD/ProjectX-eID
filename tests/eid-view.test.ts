import { describe, expect, it } from "vitest";
import { readEid } from "@dafkedd/eid";
import { MockEidClient, createSampleCard } from "@dafkedd/eid/mock";
import { EidClient, formatNationalNumber } from "@dafkedd/eid/react";
import { PHASE_TEXT, SETUP_URL, maskNationalNumber, needsInstall, toEidView } from "@/lib/eid-view";
import { createEidClient } from "@/lib/eid-client";

async function sampleCard() {
  return readEid(await createSampleCard());
}

describe("toEidView (virtuele kaart)", () => {
  it("toont naam, foto en de vaste velden", async () => {
    const view = toEidView(await sampleCard());
    expect(view.name).toBe("Jan Pieter Specimen");
    expect(view.photo).toMatch(/^data:image\/jpeg;base64,/);
    expect(view.rows.map((r) => r.label)).toEqual([
      "Rijksregisternummer",
      "Geboren",
      "Geslacht",
      "Nationaliteit",
      "Adres",
      "Kaartnummer",
      "Geldig",
      "Uitgereikt in",
    ]);
  });

  it("schermt rijksregisternummer en straat standaard af", async () => {
    const card = await sampleCard();
    const view = toEidView(card);
    const all = view.rows.map((r) => r.value).join(" | ");
    expect(all).not.toContain(card.identity.nationalNumber.slice(6));
    expect(all).not.toContain(card.address.streetAndNumber);
    expect(view.rows.find((r) => r.label === "Adres")?.value).toBe("9000 Gent");
  });

  it("toont alles met reveal", async () => {
    const card = await sampleCard();
    const view = toEidView(card, true);
    expect(view.rows.find((r) => r.label === "Rijksregisternummer")?.value).toBe(formatNationalNumber(card.identity.nationalNumber));
    expect(view.rows.find((r) => r.label === "Adres")?.value).toContain(card.address.streetAndNumber);
  });

  it("zonder foto geen photo-veld", async () => {
    const card = await readEid(await createSampleCard(), { photo: false });
    expect(toEidView(card).photo).toBeUndefined();
  });
});

describe("maskNationalNumber", () => {
  it("houdt alleen het geboortedeel", () => {
    expect(maskNationalNumber("85031512369")).toBe("85.03.15-•••.••");
  });
});

describe("PHASE_TEXT", () => {
  it("heeft een tekst voor elke fase", () => {
    for (const phase of ["connecting", "no-bridge", "bridge-outdated", "no-reader", "no-card", "ready", "reading", "done", "error"] as const) {
      expect(PHASE_TEXT[phase].text.length).toBeGreaterThan(0);
    }
  });
});

describe("createEidClient", () => {
  it("?mock=1 geeft de virtuele kaart", () => {
    expect(createEidClient("?mock=1")).toBeInstanceOf(MockEidClient);
  });
  it("anders de echte bridge", () => {
    expect(createEidClient("")).toBeInstanceOf(EidClient);
  });
});

describe("installeren", () => {
  it("toont de download alleen als het programma ontbreekt of verouderd is", () => {
    expect(needsInstall("no-bridge")).toBe(true);
    expect(needsInstall("bridge-outdated")).toBe(true);
    expect(needsInstall("no-card")).toBe(false);
    expect(needsInstall("done")).toBe(false);
  });
  it("wijst standaard naar de setup uit npm run build:installer", () => {
    expect(SETUP_URL).toBe("/downloads/projectx-eid-setup.exe");
  });
});

/**
 * Het Rust-programma (bridge/) gebruikt dezelfde testpagina, hulptekst en voorbeeldkaart als dit
 * pakket, en moet dezelfde uitkomsten geven. Deze test maakt die bestanden uit de TypeScript-code en
 * controleert dat bridge/gedeeld/ er nog mee overeenkomt. Bewust iets gewijzigd? Bijwerken met:
 *
 *   npm run bridge:gedeeld
 */
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import {
  certificatePublicKey,
  checkNationalNumber,
  encodeCardData,
  encodePinBlock,
  EID_FILES,
  fromBase64,
  matchOrigin,
  assertOriginPattern,
  parseAddress,
  parseBirthDate,
  parseCardDate,
  parseIdentity,
  readEid,
  signingSchemeFor,
  toHex,
  trimDer,
  encodeTlv,
  utf8Encode,
  type EidFileName,
} from "../../src/core";
import { createSampleCard, createSampleFiles, sampleCardData, SAMPLE_PIN } from "../../src/mock";
import { TEST_AUTH_CERT_EC, TEST_AUTH_CERT_RSA, TEST_AUTH_KEY_EC_D } from "../../src/mock/test-pki";
import { HELP } from "../../src/node/cli";
import { TESTPAGE_CSP, TESTPAGE_CSS, TESTPAGE_HTML, TESTPAGE_JS } from "../../src/node/testpage";
import { VERSION } from "../../src/version";

const DIR = "../../bridge/gedeeld";
const json = (value: unknown) => JSON.stringify(value, null, 1) + "\n";

/** Uitkomst van een functie, of de foutcode/boodschap. */
function outcome(fn: () => unknown): unknown {
  try {
    return { ok: fn() ?? null };
  } catch (error) {
    return { fout: (error as { code?: string }).code ?? "Error", bericht: (error as Error).message };
  }
}
const cases = <T>(inputs: T[], fn: (input: T) => unknown) => inputs.map((invoer) => ({ invoer, uitkomst: outcome(() => fn(invoer)) }));

async function sampleCardJson() {
  const files = await createSampleFiles();
  return {
    bestanden: Object.fromEntries(Object.entries(files).map(([name, data]) => [toHex(EID_FILES[name as EidFileName]), toHex(data)])),
    kaartgegevens: toHex(sampleCardData()),
    pin: SAMPLE_PIN,
    testsleutelP384: TEST_AUTH_KEY_EC_D,
    verwacht: encodeCardData(await readEid(await createSampleCard({}))),
    verwachtCertificaten: encodeCardData(await readEid(await createSampleCard({}), { certificates: true })).certificates,
  };
}

async function vectors() {
  const text = (tag: number, value: string) => ({ tag, value: utf8Encode(value) });
  const address = (street: string) =>
    toHex(encodeTlv([{ tag: 0, value: Uint8Array.of(0, 2) }, text(1, street), text(2, "1000 "), text(3, "Bruxelles\0\0"), { tag: 0x42, value: Uint8Array.of(1, 255) }]));
  const identity = async (fields: Record<string, string>, extra = false) =>
    toHex((await createSampleFiles({ identity: fields, ...(extra ? { extraIdentityFields: [{ tag: 0x1a, value: Uint8Array.of(0xab, 0xcd) }] } : {}) })).identity);
  const hex = (h: string) => Uint8Array.from(h.match(/../g) ?? [], (b) => parseInt(b, 16));

  const patterns = ["https://app.voorbeeld.be", "http://localhost:*", "https://*.voorbeeld.be", "https://x.be:8443", "http://[::1]:3000", " HTTPS://Groot.BE "];
  const origins = [
    "https://app.voorbeeld.be", "https://app.voorbeeld.be:443", "https://app.voorbeeld.be:444", "http://app.voorbeeld.be", "HTTPS://APP.VOORBEELD.BE",
    "http://localhost", "http://localhost:3000", "http://localhost:80", "https://localhost:3000", "http://localhost.evil.be:3000",
    "https://voorbeeld.be", "https://a.b.voorbeeld.be", "https://evilvoorbeeld.be", "https://voorbeeld.be.evil.com",
    "https://x.be", "https://x.be:8443", "http://[::1]:3000", "http://[::1]", "https://groot.be", "null", "", "*", "https://app.voorbeeld.be/", "https://app.voorbeeld.be/pad",
    "https://user@app.voorbeeld.be", "https://app.voorbeeld.be:123456", "ftp://app.voorbeeld.be",
  ];

  return {
    herkomst: { patronen: patterns, gevallen: cases(origins, (o) => matchOrigin(o, patterns)) },
    patroon: cases([...patterns, "*", "https://*", "https://", "app.voorbeeld.be", "https://a.be/", "https://a.*.be", "https://a.be:", "http://127.0.0.1:*", "https://a_b.be"], (p) => assertOriginPattern(p)),
    geboortedatum: cases(
      ["15 MAAR 1985", "15 MARS 1985", "15.MÄR.1985", "15 MÄRZ 1985", "01 FÉVR 1990", "3 AOÛT 2001", "MAAR 1985", "1985", "00 00 1985", "00 MAAR 1985", "12 00 1985", "31 FEB 1985", "29 FEB 2000", "29 FEB 1900", "15 03 1985", "15-03-1985", "15/03/1985", "15 XYZ 1985", "", "85", "1 2 3 1985", "15 DEZ 1700", "  7  JUIN 1977 ", "007 JAN 1980", "01 okt 1999", "15 MAI 85"],
      parseBirthDate,
    ),
    kaartdatum: cases(["01.06.2024", " 01.06.2024 ", "1.6.2024", "31.04.2024", "29.02.2024", "29.02.2023", "01-06-2024", "", "01.13.2024"], parseCardDate),
    rijksregisternummer: cases(["85031512369", "85.03.15-123.69", "85031512368", "00010100105", "00010100181", "123", "", "abcdefghijk"], checkNationalNumber),
    pinblok: cases(["1234", "123456", "123456789012", "123", "1234567890123", "12a4", ""], (pin) => toHex(encodePinBlock(pin))),
    adres: cases(
      ["Kerkstraat 12 bus 3", "Rue de la Loi 16", "Kerkstraat 12/3", "Avenue Louise 54 bte 2", "Avenue Louise 54 boîte 2B", "Avenue Louise 54 BOÎTE 2B", "Straat 1-3", "Straat 12A", "Plein 1945 7", "Zonder nummer", "12", "Kerkstraat  12   b. 4", "Rue 5 bis 7 box A.1", "Dorp\u00a012", "", "Kerkstraat 12 bus"].map(address),
      (h) => parseAddress(hex(h)),
    ),
    identiteit: cases(
      [
        await identity({}),
        await identity({}, true),
        await identity({ gender: "V", dateOfBirth: "MAAR 1985", lastName: "Müller-Ćosić", thirdNameInitial: "" }),
        await identity({ gender: "w" }),
        await identity({ gender: "X" }),
        await identity({ nationalNumber: "123" }),
        await identity({ nationalNumber: "85.03.15-123.69" }),
        await identity({ validUntil: "31.02.2030" }),
        "0105ab",
        "01ffffffffff00",
        "",
      ],
      (h) => parseIdentity(hex(h)),
    ),
    certificaat: cases([TEST_AUTH_CERT_EC, TEST_AUTH_CERT_RSA, "AAAA", "MAA=", "MIID"], (b64) => {
      const { algorithm, algorithmReference } = signingSchemeFor(certificatePublicKey(trimDer(fromBase64(b64))));
      return { algorithm, algorithmReference };
    }),
  };
}

const files: Record<string, () => string | Promise<string>> = {
  "testpagina-csp.txt": () => TESTPAGE_CSP,
  "testpagina.html": () => TESTPAGE_HTML,
  "testpagina.css": () => TESTPAGE_CSS,
  "testpagina.js": () => TESTPAGE_JS,
  "hulp.txt": () => HELP.replace(`dafke-eid ${VERSION}\n`, "dafke-eid {VERSIE}\n"),
  "voorbeeldkaart.json": async () => json(await sampleCardJson()),
  "vectoren.json": async () => json(await vectors()),
};

describe("bestanden die het Rust-programma deelt met @dafkedd/eid", () => {
  for (const [name, make] of Object.entries(files)) {
    it(`bridge/gedeeld/${name} is up-to-date (anders: npm run bridge:gedeeld)`, async () => {
      const content = await make();
      if (process.env.GEDEELD_BIJWERKEN === "1") {
        mkdirSync(DIR, { recursive: true });
        writeFileSync(`${DIR}/${name}`, content);
      }
      expect(readFileSync(`${DIR}/${name}`, "utf8").replace(/\r\n/g, "\n")).toBe(content);
    });
  }

  it("Cargo.toml heeft dezelfde versie als het pakket", () => {
    expect(/^version = "(.*)"$/m.exec(readFileSync("../../bridge/Cargo.toml", "utf8"))?.[1]).toBe(VERSION);
  });
});

/** De printerpagina, in het echte programma, met virtuele printers. */
import { expect, type Page } from "@playwright/test";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { Programma, test } from "./programma";

const WEBSITE = "https://app.voorbeeld.be";

async function open(page: Page, programma: Programma) {
  await page.goto(`${programma.url}/printers`);
  await expect(page.locator("#connection")).toHaveText("Verbonden met het programma.");
}

const soort = (page: Page, naam: string) => page.locator("#kinds li").filter({ hasText: naam });
const resultaat = (page: Page) => page.locator("#test-result");
/** De tekst van een label bevat ook de keuzes van zijn lijst: vergelijk alleen het begin. */
const veld = (page: Page, naam: string) => page.getByLabel(new RegExp(`^\\s*${naam.replace(/[()]/g, "\\$&")}`));

async function voegToe(page: Page, naam: string, printer: string, type = "Document (PDF)", maten: Record<string, string> = {}) {
  await veld(page, "Naam").fill(naam);
  await veld(page, "Soort").selectOption(type);
  await veld(page, "Printer").selectOption(printer);
  for (const [label, waarde] of Object.entries(maten)) await veld(page, label).fill(waarde);
  await page.getByRole("button", { name: "Toevoegen" }).click();
  await expect(soort(page, naam)).toBeVisible();
}

test("printer, lade, papier en zijden per soort, bewaard na herstarten, met testpagina", async ({ page, programma }) => {
  await open(page, programma);
  await expect(page.getByText("Nog geen soorten documenten.")).toBeVisible();
  await expect(veld(page, "Printer")).toHaveValue("Virtuele kantoorprinter");
  await veld(page, "Naam").fill("Voorschrift");
  await veld(page, "Lade").selectOption("Lade 2");
  await veld(page, "Papier").selectOption("A5");
  await veld(page, "Zijden").selectOption("dubbelzijdig, lange kant");
  await page.getByRole("button", { name: "Toevoegen" }).click();
  const omschrijving = "Document (PDF), Virtuele kantoorprinter, Lade 2, A5, dubbelzijdig, lange kant";
  await expect(soort(page, "Voorschrift")).toContainText(omschrijving);
  await expect(veld(page, "Naam")).toHaveValue("");

  await page.getByRole("button", { name: "Test van Voorschrift afdrukken" }).click();
  await expect(resultaat(page)).toHaveText("Test van Voorschrift naar de printer gestuurd.");

  await programma.stop();
  await programma.start();
  await open(page, programma);
  await expect(soort(page, "Voorschrift")).toContainText(omschrijving);
});

test("etiket en ticket: eigen maten, en een testlabel", async ({ page, programma }) => {
  await open(page, programma);
  await expect(veld(page, "Breedte (mm)")).toBeHidden();
  await voegToe(page, "Montuur", "Virtuele labelprinter", "Etiket", { "Breedte (mm)": "62", "Hoogte (mm)": "29" });
  await expect(soort(page, "Montuur")).toContainText("Etiket van 62 x 29 mm, Virtuele labelprinter");
  await page.getByRole("button", { name: "Test van Montuur afdrukken" }).click();
  await expect(resultaat(page)).toHaveText("Test van Montuur naar de printer gestuurd.");

  await veld(page, "Soort").selectOption("Ticket");
  await expect(page.getByText(/Het papier afsnijden doet het stuurprogramma/)).toBeVisible();
  await expect(veld(page, "Hoogte (mm)")).toBeHidden();
  await expect(veld(page, "Zijden")).toBeHidden();
  await voegToe(page, "Kassa", "Virtuele labelprinter", "Ticket", { "Breedte (mm)": "80" });
  await page.getByRole("button", { name: "Test van Kassa afdrukken" }).click();
  await expect(resultaat(page)).toHaveText("Test van Kassa naar de printer gestuurd.");

  // Te klein voor de testcode: uitleg in plaats van een half etiket.
  await voegToe(page, "Mini", "Virtuele labelprinter", "Etiket", { "Breedte (mm)": "12", "Hoogte (mm)": "10" });
  await page.getByRole("button", { name: "Test van Mini afdrukken" }).click();
  await expect(resultaat(page)).toContainText("past niet leesbaar");
});

test("wijzigen, annuleren, verwijderen en fouten", async ({ page, programma }) => {
  await open(page, programma);
  await voegToe(page, "Brief", "Virtuele kantoorprinter");
  await voegToe(page, "Factuur", "Virtuele printer die uit staat");
  await page.getByRole("button", { name: "Test van Factuur afdrukken" }).click();
  await expect(resultaat(page)).toHaveText("De printer staat uit of is niet verbonden");

  await page.getByRole("button", { name: "Factuur wijzigen" }).click();
  await expect(veld(page, "Printer")).toHaveValue("Virtuele printer die uit staat");
  await page.getByRole("button", { name: "Annuleren" }).click();
  await expect(page.getByRole("heading", { name: "Soort document toevoegen" })).toBeVisible();

  await page.getByRole("button", { name: "Factuur wijzigen" }).click();
  await veld(page, "Naam").fill("brief");
  await page.getByRole("button", { name: "Bewaren" }).click();
  await expect(page.locator("#form-error")).toHaveText("Er is al een soort document met de naam brief");
  await veld(page, "Naam").fill("Rekening");
  await veld(page, "Printer").selectOption("Virtuele labelprinter");
  await expect(veld(page, "Papier").locator("option")).toHaveText(["printerinstelling", "62 x 29 mm"]);
  await expect(veld(page, "Zijden").locator("option:disabled")).toHaveCount(2);
  await page.getByRole("button", { name: "Bewaren" }).click();
  await expect(soort(page, "Rekening")).toContainText("Virtuele labelprinter");

  await page.getByRole("button", { name: "Rekening verwijderen" }).click();
  await page.getByRole("button", { name: "Brief verwijderen" }).click();
  await expect(page.getByText("Nog geen soorten documenten.")).toBeVisible();
});

test("website toelaten en weer weghalen; de inhoud komt niet op schijf", async ({ page, programma }) => {
  await open(page, programma);
  await voegToe(page, "Voorschrift", "Virtuele kantoorprinter");
  const druk = () =>
    fetch(`${programma.url}/v1/print/document?kind=Voorschrift`, {
      method: "POST",
      headers: { Origin: WEBSITE, "Content-Type": "application/pdf" },
      body: "%PDF-1.4 GEHEIM",
    });
  // Deze website mag de eID lezen, maar daarom nog niet afdrukken.
  expect((await druk()).status).toBe(403);

  await page.getByLabel("Adres van de website").fill("geen adres");
  await page.getByRole("button", { name: "Website toelaten" }).click();
  await expect(page.locator("#origin-error")).not.toBeEmpty();
  await page.getByLabel("Adres van de website").fill(WEBSITE);
  await page.getByRole("button", { name: "Website toelaten" }).click();
  await expect(page.locator("#origins")).toContainText(WEBSITE);
  await expect(page.locator("#origin-error")).toBeEmpty();
  expect((await druk()).status).toBe(200);
  expect(readFileSync(join(programma.dir, "printers.json"), "utf8")).not.toContain("GEHEIM");
  const log = await page.evaluate(async () => (await fetch("/v1/test/log")).text());
  expect(log).toContain("Voorschrift");
  expect(log).not.toContain("GEHEIM");

  await page.getByRole("button", { name: `${WEBSITE} verwijderen` }).click();
  await expect(page.getByText("Nog geen websites")).toBeVisible();
  expect((await druk()).status).toBe(403);
});

test("links tussen de pagina's, en een token als het programma dat vraagt", async ({ page }) => {
  const programma = new Programma(mkdtempSync(join(tmpdir(), "dafke-eid-")), ["--token", "geheim"]);
  await programma.start();
  try {
    await page.goto(`${programma.url}/toestellen`);
    await page.getByRole("link", { name: "printers" }).click();
    await expect(page.locator("#connection")).toHaveText("Dit programma vraagt een token.");
    await page.getByLabel("Token van dit programma").fill("fout");
    await page.getByRole("button", { name: "Verbinden" }).click();
    await expect(page.locator("#connection")).toHaveText("Token ontbreekt of klopt niet");
    await page.getByLabel("Token van dit programma").fill("geheim");
    await page.getByRole("button", { name: "Verbinden" }).click();
    await expect(page.locator("#connection")).toHaveText("Verbonden met het programma.");
    await page.getByRole("link", { name: "toestellen" }).click();
    await expect(page.getByRole("heading", { name: "Toestellen testen" })).toBeVisible();
    await page.goBack();
    await page.getByRole("link", { name: "eID-testpagina" }).click();
    await expect(page).toHaveURL(`${programma.url}/`);
  } finally {
    await programma.stop();
    rmSync(programma.dir, { recursive: true, force: true });
  }
});

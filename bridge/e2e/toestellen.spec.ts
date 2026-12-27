/** De toestellenpagina, in het echte programma, met een nagebootste seriële kabel en een echte map. */
import { expect, test as base, type Page } from "@playwright/test";
import { spawn, type ChildProcess } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const EXE = resolve(import.meta.dirname, `../target/release/dafke-eid${process.platform === "win32" ? ".exe" : ""}`);

class Programma {
  url = "";
  private child: ChildProcess | undefined;
  constructor(
    readonly dir: string,
    private readonly extra: string[] = [],
  ) {}

  async start(): Promise<void> {
    if (!existsSync(EXE)) throw new Error(`${EXE} ontbreekt. Draai "npm run test:toestellen" in de hoofdmap.`);
    const args = ["serve", "--mock", "--port", "0", "--origin", "https://app.voorbeeld.be", "--config", join(this.dir, "config.json"), ...this.extra];
    // Een nagebootste `xdg-open` schrijft op wat er geopend wordt.
    const env = { ...process.env };
    if (process.platform === "linux") env["PATH"] = `${join(this.dir, "bin")}:${env["PATH"]}`;
    const child = spawn(EXE, args, { stdio: ["ignore", "pipe", "pipe"], env });
    this.child = child;
    this.url = await new Promise((done, fail) => {
      let text = "";
      child.stdout.on("data", (chunk: Buffer) => {
        text += chunk.toString("utf8");
        const url = /luistert op (\S+)/.exec(text)?.[1];
        if (url) done(url);
      });
      child.on("exit", () => fail(new Error(`Programma stopte: ${text}`)));
    });
  }
  async stop(): Promise<void> {
    const child = this.child;
    if (!child || child.exitCode !== null) return;
    await new Promise((done) => {
      child.on("exit", done);
      child.kill();
    });
  }
}

const test = base.extend<{ programma: Programma }>({
  programma: async ({ page }, use) => {
    const programma = new Programma(mkdtempSync(join(tmpdir(), "toestellen-")));
    await programma.start();
    const fouten: string[] = [];
    page.on("pageerror", (error) => fouten.push(String(error)));
    await use(programma);
    await programma.stop();
    rmSync(programma.dir, { recursive: true, force: true });
    expect(fouten).toEqual([]);
  },
});

async function open(page: Page, programma: Programma) {
  await page.goto(`${programma.url}/toestellen`);
  await expect(page.getByRole("status")).toHaveText("Verbonden met het programma.");
}

async function voegMapToe(page: Page, naam: string, map: string) {
  await page.getByLabel("Naam").fill(naam);
  await page.getByLabel("Verbinding").selectOption("Map met bestanden");
  await page.getByLabel("Volledig pad van de map").fill(map);
  await page.getByRole("button", { name: "Toevoegen", exact: true }).click();
}

const toestel = (page: Page, naam: string) => page.locator("#devices li").filter({ hasText: naam });
const berichten = (page: Page) => page.locator("#messages li");

test("map: nieuwe bestanden verschijnen meteen, en niets wordt bewaard", async ({ page, programma }) => {
  const map = join(programma.dir, "metingen");
  mkdirSync(map);
  writeFileSync(join(map, "oud.xml"), "<oud/>");
  await open(page, programma);
  await expect(page.getByText("Nog geen toestellen.")).toBeVisible();
  await voegMapToe(page, "Tonoref XML", map);
  await expect(toestel(page, "Tonoref XML").locator(".badge")).toHaveClass(/ok/);

  // Zoals het toestel het schrijft: XML in UTF-16. HTML in een meting mag nooit uitgevoerd worden.
  writeFileSync(join(map, "nieuw.xml"), Buffer.from("\ufeff<Data><b>Zoë</b><img src=x onerror=alert(1)></Data>", "utf16le"));
  await expect(berichten(page)).toHaveCount(1);
  await expect(berichten(page).locator(".text")).toHaveText("<Data><b>Zoë</b><img src=x onerror=alert(1)></Data>");
  await expect(berichten(page)).toContainText("nieuw.xml");
  await expect(page.locator("#messages img")).toHaveCount(0);
  await expect(berichten(page).getByText("nagebootst")).toHaveCount(0);
  await berichten(page).getByText("Hex").click();
  await expect(berichten(page).locator(".hex")).toContainText("ff fe 3c 00 44 00");

  await page.reload();
  await expect(toestel(page, "Tonoref XML")).toBeVisible();
  await expect(page.getByText("Nog niets ontvangen.")).toBeVisible();
  await expect(berichten(page)).toHaveCount(0);
});

test("COM-poort: metingen komen binnen met zichtbare stuurtekens", async ({ page, programma }) => {
  test.skip(process.platform !== "linux", "pseudo-terminals bestaan alleen op Linux; met een echt toestel testen blijft handwerk");
  // Een pseudo-terminal speelt het toestel: wat we op stdin zetten, komt uit de "kabel".
  const script = "import os,pty,sys,tty\nm,s=pty.openpty()\ntty.setraw(s)\nprint(os.ttyname(s),flush=True)\nfor l in sys.stdin: os.write(m,bytes.fromhex(l))";
  const nep = spawn("python3", ["-c", script], { stdio: ["pipe", "pipe", "inherit"] });
  try {
    const poort = await new Promise<string>((done) => nep.stdout.once("data", (chunk: Buffer) => done(chunk.toString("utf8").trim())));
    await open(page, programma);
    await page.getByLabel("Naam").fill("Tonoref");
    await page.getByLabel("COM-poort", { exact: true }).fill(poort);
    await page.getByLabel("Snelheid (baud)").selectOption("9600");
    await page.getByLabel("Databits").selectOption("8");
    await page.getByLabel("Pariteit").selectOption("geen");
    await page.getByLabel("Stopbits").selectOption("1");
    await expect(page.getByLabel(/DTR\/RTS/)).toBeChecked();
    await page.getByRole("button", { name: "Toevoegen", exact: true }).click();
    await expect(toestel(page, "Tonoref").locator(".badge")).toHaveText("verbonden");
    await expect(toestel(page, "Tonoref")).toContainText("9600 baud, 8 databits, geen pariteit, 1 stopbit");
    nep.stdin.write(`${Buffer.from("\x01DRM\x02R 1.25\x04").toString("hex")}\n`);
    await expect(berichten(page).locator(".text")).toHaveText("<SOH>DRM<STX>R 1.25<EOT>");
  } finally {
    nep.kill();
  }
});

test("wijzigen, annuleren, verwijderen, en bewaren na herstarten", async ({ page, programma }) => {
  await open(page, programma);
  await voegMapToe(page, "Lezer", join(programma.dir, "bestaat-niet"));
  await expect(toestel(page, "Lezer").locator(".badge")).toHaveText("niet verbonden");
  await expect(toestel(page, "Lezer")).toContainText("bestaat niet");

  await page.getByRole("button", { name: "Lezer wijzigen" }).click();
  await expect(page.getByLabel("Volledig pad van de map")).toHaveValue(join(programma.dir, "bestaat-niet"));
  await page.getByRole("button", { name: "Annuleren" }).click();
  await expect(page.getByRole("heading", { name: "Toestel toevoegen" })).toBeVisible();
  await expect(page.getByLabel("Naam")).toHaveValue("");

  await page.getByRole("button", { name: "Lezer wijzigen" }).click();
  await page.getByLabel("Naam").fill("Andere naam");
  await page.getByLabel("Volledig pad van de map").fill(programma.dir);
  await page.getByLabel("Soort bestanden").fill("txt");
  await page.getByRole("button", { name: "Bewaren" }).click();
  await expect(page.locator("#devices li")).toHaveCount(1);
  await expect(toestel(page, "Andere naam")).toContainText("*.txt");

  await programma.stop();
  await expect(page.getByRole("status")).toContainText("Geen verbinding");
  await programma.start(); // andere poort
  await open(page, programma);
  await expect(toestel(page, "Andere naam").locator(".badge")).toHaveText("verbonden");

  await page.getByRole("button", { name: "Andere naam verwijderen" }).click();
  await expect(page.getByText("Nog geen toestellen.")).toBeVisible();
  expect(JSON.parse(readFileSync(join(programma.dir, "toestellen.json"), "utf8"))).toEqual({ devices: [] });
});

test("foute invoer wordt uitgelegd en niet bewaard", async ({ page, programma }) => {
  await open(page, programma);
  await voegMapToe(page, "Fout", "metingen");
  await expect(page.getByText("Fout: geef het volledige pad van de map")).toBeVisible();
  await expect(page.locator("#devices li")).toHaveCount(0);
  await page.getByLabel("Volledig pad van de map").fill(programma.dir);
  await page.getByRole("button", { name: "Toevoegen", exact: true }).click();
  await expect(page.locator("#devices li")).toHaveCount(1);
  await voegMapToe(page, "fout", programma.dir);
  await expect(page.getByText("Er is al een toestel met de naam fout")).toBeVisible();
});

test("nabootsen werkt zonder toestel en is duidelijk gemerkt; wissen maakt leeg", async ({ page, programma }) => {
  await open(page, programma);
  await expect(page.getByRole("button", { name: "Nabootsen" })).toBeDisabled();
  await voegMapToe(page, "Nep", programma.dir);
  await expect(toestel(page, "Nep")).toBeVisible();
  await page.locator("#simulate-device").selectOption("Nep");
  await page.getByLabel("Bericht").fill("<STX>OD 1.00<CR><EOT> <onbekend>");
  await page.getByRole("button", { name: "Nabootsen" }).click();
  await expect(berichten(page).locator(".badge")).toHaveText("nagebootst");
  await expect(berichten(page).locator(".text")).toContainText("<STX>OD 1.00<CR>");
  await berichten(page).getByText("Hex").click();
  await expect(berichten(page).locator(".hex")).toContainText("02 4f 44 20 31 2e 30 30 0d 04");
  await page.getByRole("button", { name: "Wissen" }).click();
  await expect(berichten(page)).toHaveCount(0);
  await expect(page.getByText("Nog niets ontvangen.")).toBeVisible();
});

test("alleen de eigen pagina mag toestellen zien of instellen", async ({ request, programma }) => {
  const json = { "Content-Type": "application/json" };
  const paden = ["devices", "devices/ports", "devices/events", "devices/browse", "devices/files?device=x", "devices/file?device=x&file=y"].map((p) => `${programma.url}/v1/test/${p}`);
  const anderen: Record<string, string>[] = [{ Origin: "https://app.voorbeeld.be" }, { Origin: "https://evil.be" }, { "Sec-Fetch-Site": "cross-site" }, {}];
  for (const headers of anderen) {
    for (const pad of paden) expect((await request.get(pad, { headers })).status()).toBe(403);
    for (const pad of [paden[0]!, ...["simulate", "fetch", "open"].map((p) => `${paden[0]}/${p}`)]) {
      expect((await request.post(pad, { headers: { ...headers, ...json }, data: "{}" })).status()).toBe(403);
    }
  }
  // Ook met Sec-Fetch-Site alleen lukt wijzigen niet: daar hoort altijd een Origin bij.
  expect((await request.post(paden[0]!, { headers: { ...json, "Sec-Fetch-Site": "same-origin" }, data: "{}" })).status()).toBe(403);
  const eigen = { Origin: programma.url };
  expect((await request.get(paden[0]!, { headers: eigen })).status()).toBe(200);
  expect((await request.post(paden[0]!, { headers: { ...eigen, "Content-Type": "text/plain" }, data: "{}" })).status()).toBe(400);
});

test("een nagebootste meting komt niet in de events van andere websites", async ({ page, programma }) => {
  const stop = new AbortController();
  const response = await fetch(`${programma.url}/v1/events`, { headers: { Origin: "https://app.voorbeeld.be" }, signal: stop.signal });
  let ontvangen = "";
  const lezen = (async () => {
    const reader = response.body!.getReader();
    for (let deel = await reader.read(); !deel.done; deel = await reader.read()) ontvangen += Buffer.from(deel.value).toString("utf8");
  })().catch(() => {});
  await open(page, programma);
  await voegMapToe(page, "Nep", programma.dir);
  await page.getByLabel("Bericht").fill("GEHEIME-METING");
  await page.getByRole("button", { name: "Nabootsen" }).click();
  await expect(berichten(page)).toHaveCount(1);
  stop.abort();
  await lezen;
  expect(ontvangen).toContain("event: status");
  expect(ontvangen).not.toContain("METING");
});

test("met een token vraagt de pagina dat eerst", async ({ page }) => {
  const programma = new Programma(mkdtempSync(join(tmpdir(), "toestellen-")), ["--token", "geheim"]);
  await programma.start();
  try {
    await page.goto(`${programma.url}/toestellen`);
    await expect(page.getByRole("status")).toHaveText("Dit programma vraagt een token.");
    await page.getByLabel("Token van dit programma").fill("fout");
    await page.getByRole("button", { name: "Verbinden" }).click();
    await expect(page.getByRole("status")).toHaveText("Token ontbreekt of klopt niet");
    await page.getByLabel("Token van dit programma").fill("geheim");
    await page.getByRole("button", { name: "Verbinden" }).click();
    await expect(page.getByRole("status")).toHaveText("Verbonden met het programma.");
    await expect(page.getByLabel("Token van dit programma")).toBeHidden();
  } finally {
    await programma.stop();
    rmSync(programma.dir, { recursive: true, force: true });
  }
});

test("link naar de eID-testpagina, en bruikbaar op een smal scherm", async ({ page, programma }) => {
  await page.setViewportSize({ width: 360, height: 740 });
  await open(page, programma);
  await voegMapToe(page, "Toestel met een heel lange naam", join(programma.dir, "een/heel/lang/pad/naar/de/metingen/van/het/toestel"));
  await expect(page.locator("#devices li")).toHaveCount(1);
  expect(await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)).toBeLessThanOrEqual(0);
  await page.getByRole("link", { name: "eID-testpagina" }).click();
  await expect(page.getByRole("heading", { name: "DafkeDD eID" })).toBeVisible();
});

test("Tonoref: waarden per oog, en een foute meting wordt geweigerd", async ({ page, programma }) => {
  await open(page, programma);
  await page.getByLabel("Naam").fill("Tonoref");
  await expect(page.getByText("I/F MODE")).toBeHidden();
  await page.getByLabel("Soort toestel").selectOption("Nidek Tonoref II of III");
  await expect(page.getByText("I/F MODE")).toBeVisible();
  await page.getByLabel("COM-poort", { exact: true }).fill("COM99");
  await page.getByRole("button", { name: "Toevoegen", exact: true }).click();
  await expect(toestel(page, "Tonoref")).toContainText("Nidek Tonoref, COM99");
  await page.getByRole("button", { name: "Tonoref wijzigen" }).click();
  await expect(page.getByLabel("Soort toestel")).toHaveValue("tonoref");
  await page.getByRole("button", { name: "Annuleren" }).click();

  await page.getByRole("button", { name: "Voorbeeld van een Tonoref invullen" }).click();
  await page.getByRole("button", { name: "Nabootsen" }).click();
  const rij = (naam: string) => berichten(page).first().locator("tr").filter({ hasText: naam }).locator("td");
  await expect(rij("Refractie")).toHaveText(["+1.00 -0.50 × 177°", "-5.25 -0.75 × 109°"]);
  await expect(rij("Keratometrie R1")).toHaveText(["8.01 mm / 42.13 D × 5°", "7.95 mm / 42.45 D × 176°"]);
  await expect(rij("Keratometrie R2")).toHaveText(["7.85 mm / 43.00 D × 95°", "7.71 mm / 43.77 D × 86°"]);
  await expect(rij("Oogdruk")).toHaveText(["16.0 mmHg", "14.0 mmHg"]);
  await expect(rij("Pupilafstand")).toHaveText("ver 64 mm, dichtbij 62 mm");

  const bericht = page.getByLabel("Bericht");
  await bericht.fill((await bericht.inputValue()).replace("-05.25", "-05.75"));
  await page.getByRole("button", { name: "Nabootsen" }).click();
  await expect(berichten(page).first()).toContainText("Geweigerd: het controlegetal klopt niet.");
  await expect(berichten(page).first().locator("table")).toHaveCount(0);
});

test("websites toelaten, weigeren en weer verwijderen", async ({ page, request, programma }) => {
  const app = { Origin: "https://app.voorbeeld.be" }; // mag de eID lezen
  const status = async () => (await request.get(`${programma.url}/v1/devices`, { headers: app })).status();
  await open(page, programma);
  await expect(page.getByText("Nog geen websites")).toBeVisible();
  expect(await status()).toBe(403);

  const adres = page.getByLabel("Adres van de website");
  await adres.fill("*");
  await page.getByRole("button", { name: "Website toelaten" }).click();
  await expect(page.getByText('Geen geldige website: "*"')).toBeVisible();
  await adres.fill("https://App.voorbeeld.be/");
  await page.getByRole("button", { name: "Website toelaten" }).click();
  await expect(page.locator("#origins li")).toHaveCount(1);
  await expect(adres).toHaveValue("");
  expect(await status()).toBe(200);

  // Een toestel bewaren raakt de websites niet, en omgekeerd.
  await voegMapToe(page, "Map", programma.dir);
  await expect(toestel(page, "Map")).toBeVisible();
  await expect(page.locator("#origins li")).toContainText("https://app.voorbeeld.be");
  await page.getByRole("button", { name: "https://app.voorbeeld.be verwijderen" }).click();
  await expect(page.getByText("Nog geen websites")).toBeVisible();
  await expect(toestel(page, "Map")).toBeVisible();
  expect(await status()).toBe(403);
});

test("verkenner: een map kiezen zonder een pad te typen", async ({ page, programma }) => {
  mkdirSync(join(programma.dir, "praktijk", "metingen"), { recursive: true });
  await open(page, programma);
  await page.getByLabel("Naam").fill("Tonoref XML");
  await page.getByLabel("Verbinding").selectOption("Map met bestanden");
  await page.getByRole("button", { name: "Bladeren…" }).click();
  const verkenner = page.getByRole("dialog", { name: "Kies een map" });
  const mappen = verkenner.getByRole("list", { name: "Mappen" });

  // Zonder pad: de schijven. Daar valt nog niets te kiezen.
  await expect(verkenner.getByRole("button", { name: "Deze map kiezen" })).toBeDisabled();
  await expect(verkenner.getByRole("button", { name: "Map hoger" })).toBeDisabled();
  await expect(mappen.getByRole("button").first()).toBeVisible();
  // De tijdelijke map van deze test ligt diep; er rechtstreeks heen kan ook (bv. een netwerkmap).
  await verkenner.getByLabel("Pad").fill(join(programma.dir, "bestaat-niet"));
  await verkenner.getByRole("button", { name: "Ga" }).click();
  await expect(verkenner.getByRole("alert")).toContainText("bestaat niet");
  await verkenner.getByLabel("Pad").fill(programma.dir);
  await verkenner.getByRole("button", { name: "Ga" }).click();
  await mappen.getByRole("button", { name: "praktijk" }).click();
  await mappen.getByRole("button", { name: "metingen" }).click();
  await expect(verkenner).toContainText("Geen mappen hierin.");
  await verkenner.getByRole("button", { name: "Map hoger" }).click();
  await expect(verkenner.getByLabel("Pad")).toHaveValue(join(programma.dir, "praktijk"));
  await verkenner.getByRole("button", { name: "Annuleren" }).click();
  await expect(verkenner).toBeHidden();
  await expect(page.getByLabel("Volledig pad van de map")).toHaveValue("");

  await page.getByLabel("Volledig pad van de map").fill(join(programma.dir, "praktijk"));
  await page.getByRole("button", { name: "Bladeren…" }).click();
  await mappen.getByRole("button", { name: "metingen" }).click();
  await expect(verkenner.getByLabel("Pad")).toHaveValue(join(programma.dir, "praktijk", "metingen"));
  await verkenner.getByRole("button", { name: "Deze map kiezen" }).click();
  await page.getByRole("button", { name: "Toevoegen", exact: true }).click();
  await expect(toestel(page, "Tonoref XML").locator(".badge")).toHaveText("verbonden");
  await expect(toestel(page, "Tonoref XML")).toContainText(join("praktijk", "metingen"));
});

test("map: de XML van een Tonoref komt als waarden per oog, ook bij een toegelaten website", async ({ page, programma }) => {
  const bron = readFileSync(resolve(import.meta.dirname, "../src/devices/nidek_xml.rs"), "utf8");
  const voorbeeld = /SAMPLE: &str = r#"([^]*?)"#;/.exec(bron)![1]!;
  await open(page, programma);
  await page.getByLabel("Soort toestel").selectOption("Nidek Tonoref II of III");
  await voegMapToe(page, "Tonoref XML", programma.dir);
  await expect(toestel(page, "Tonoref XML")).toContainText("Nidek Tonoref, ");
  await expect(toestel(page, "Tonoref XML").locator(".badge")).toHaveText("verbonden");
  await page.getByLabel("Adres van de website").fill("https://app.voorbeeld.be");
  await page.getByRole("button", { name: "Website toelaten" }).click();
  await expect(page.locator("#origins li")).toHaveCount(1);

  const stop = new AbortController();
  const response = await fetch(`${programma.url}/v1/devices/events`, { headers: { Origin: "https://app.voorbeeld.be" }, signal: stop.signal });
  writeFileSync(join(programma.dir, "meting.xml"), Buffer.from(`\ufeff${voorbeeld}`, "utf16le"));
  await expect(berichten(page).locator("tr").filter({ hasText: "Refractie" }).locator("td")).toHaveText(["+1.00 -0.50 × 177°", "-5.25 -0.75 × 109°"]);
  let tekst = "";
  const reader = response.body!.getReader();
  while (!tekst.includes('"pupilSize":6.0')) {
    const deel = await reader.read();
    if (deel.done) break;
    tekst += Buffer.from(deel.value).toString("utf8");
  }
  stop.abort();
  expect(tekst).toContain("event: measurement");
  expect(tekst).not.toContain(programma.dir);
});

test("bestanden in een map bekijken, filteren en alsnog ophalen", async ({ page, request, programma }) => {
  const map = join(programma.dir, "metingen");
  mkdirSync(map);
  mkdirSync(join(programma.dir, "bin"));
  writeFileSync(join(programma.dir, "bin", "xdg-open"), `#!/bin/sh\nprintf %s "$1" > "${programma.dir}/geopend"\n`, { mode: 0o755 });
  const zet = (naam: string, inhoud: string | Buffer, minuten: number) => {
    writeFileSync(join(map, naam), inhoud);
    utimesSync(join(map, naam), new Date(), new Date(Date.UTC(2026, 11, 27, 10, minuten)));
  };
  zet("Janssens.xml", Buffer.from("\ufeff<Data>Zoë</Data>", "utf16le"), 1);
  zet("Peeters.xml", "<Data>nieuwste</Data>", 3);
  zet("nota.txt", "tekst", 2);
  const voor = readdirSync(map);

  await open(page, programma);
  await voegMapToe(page, "Lezer", map);
  await page.getByRole("button", { name: "Bestanden van Lezer" }).click();
  const namen = page.locator("#files strong");
  await expect(namen).toHaveText(["Peeters.xml", "Janssens.xml"]); // de soort van de map, nieuwste eerst
  await expect(page.locator("#files li").first()).toContainText("21 bytes");
  await expect(page.locator("#files li").first()).toContainText("27/12/2026");
  await page.getByLabel("Toon").selectOption("alle bestanden");
  await expect(namen).toHaveText(["Peeters.xml", "nota.txt", "Janssens.xml"]);
  await page.getByLabel("Toon").selectOption("*.txt");
  await expect(namen).toHaveText(["nota.txt"]);
  await page.getByLabel("Toon").selectOption("*.xml");

  const bekijken = page.getByRole("button", { name: "Janssens.xml bekijken" });
  await bekijken.click();
  await expect(page.locator("#files .text")).toHaveText("<Data>Zoë</Data>");
  await expect(berichten(page)).toHaveCount(0);
  await bekijken.click();
  await expect(page.locator("#files .text")).toHaveCount(0);

  await page.getByRole("button", { name: "Janssens.xml ophalen als meting" }).click();
  await expect(berichten(page)).toHaveCount(1);
  await expect(berichten(page).locator(".text")).toHaveText("<Data>Zoë</Data>");

  zet("later.xml", "<Data/>", 5);
  await page.getByRole("button", { name: "Vernieuwen" }).click();
  await expect(namen).toHaveText(["later.xml", "Peeters.xml", "Janssens.xml"]);

  if (process.platform === "linux") {
    await page.getByRole("button", { name: "Openen in Verkenner" }).click();
    await expect.poll(() => existsSync(join(programma.dir, "geopend")) && readFileSync(join(programma.dir, "geopend"), "utf8")).toBe(map);
  }

  // Niets gewijzigd in de map, en geen namen of inhoud in het logboek.
  expect(readdirSync(map).sort()).toEqual([...voor, "later.xml"].sort());
  const log = await (await request.get(`${programma.url}/v1/test/log`, { headers: { Origin: programma.url } })).text();
  expect(log).toContain("/v1/test/devices/file ");
  for (const geheim of ["Janssens", "Peeters", "Zoë", "nota"]) expect(log).not.toContain(geheim);

  // De map valt weg (bv. een netwerkschijf): een duidelijke melding.
  rmSync(map, { recursive: true });
  await page.getByRole("button", { name: "Vernieuwen" }).click();
  await expect(page.locator("#files-error")).toContainText("bestaat niet");
  await expect(namen).toHaveCount(0);
  await page.getByRole("button", { name: "Sluiten" }).click();
  await expect(page.locator("#files-panel")).toBeHidden();
});

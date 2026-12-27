# dafke-eid in Rust

Het eID-programma op de pc (de bridge) in Rust. Het doet hetzelfde als `dafke-eid` uit
[`packages/eid`](../packages/eid): zelfde HTTP-protocol op `127.0.0.1:47820`, zelfde commando's, zelfde
instellingen en installatiemap. Websites en het npm-pakket `@dafkedd/eid` merken geen verschil.

De Windows-setup en de releases bevatten dit programma. `npx dafke-eid` uit het pakket is de TypeScript-versie
voor ontwikkelaars; tests houden beide gelijk. Elke CI-run heeft de setup als artifact `windows-setup`.

## Bouwen en testen

Vereist [Rust](https://rustup.rs) (de versie staat in `rust-toolchain.toml`) en Node 22 of 24. Op Linux
ook het pakket `libpcsclite-dev`, op Windows de C++ Build Tools van Visual Studio.

```bash
npm run test:bridge       # opmaak, clippy en unit-tests
npm run test:programma    # bouwt beide versies en vergelijkt hun antwoorden en uitvoer
npm run test:toestellen   # de toestellen- en printerpagina in een browser (eenmalig: npx playwright install chromium)
npm run build:bridge      # build/installer/dafke-eid-<os>-<arch>, met de websites ingebakken
npm run build:installer   # Windows: public/downloads/projectx-eid-setup.exe
```

## Structuur

| Pad | Wat |
| --- | --- |
| `src/eid/` | Alles over de kaart: PC/SC (`pcsc.rs`), kaartcommando's en PIN (`card.rs`), gegevens ontleden (`parse.rs`), lezers volgen (`reader.rs`), diagnose, virtuele lezer (`mock.rs`) |
| `src/devices/` | Toestellen die metingen sturen via een COM-poort (`serial.rs`) of als bestand in een map (`folder.rs`), mappen bekijken (`explorer.rs`), de waarden van een Tonoref (`tonoref.rs`, `nidek_xml.rs`, `measurement.rs`), en hun testpagina (`page/`) |
| `src/printers/` | Afdrukken zonder venster: soorten documenten (`mod.rs`), etiketten en tickets opmaken (`label.rs`), het stuurprogramma van Windows (`windows.rs`), virtuele printers (`virtual_printers.rs`), en de printerpagina (`page/`) |
| `src/page/` | Opmaak en code die beide pagina's delen |
| `src/bridge.rs` | De HTTP-server en haar controles (Host, Origin, token) |
| `src/origin.rs`, `src/config.rs`, `src/logbook.rs` | Toegelaten websites, instellingen, logboek |
| `src/tray.rs` | Icoontje naast de klok (Windows, alleen als het programma geïnstalleerd is) |
| `src/install.rs`, `src/cli.rs`, `src/main.rs` | Installeren en autostart, commando's, opstarten |
| `gedeeld/` | Testpagina, hulptekst, voorbeeldkaart en testgevallen, gemaakt uit de TypeScript-code |

`gedeeld/` nooit met de hand aanpassen: wijzig de TypeScript-code en draai `npm run bridge:gedeeld`.
`npm test` faalt als de bestanden niet meer overeenkomen, of als de versie in `Cargo.toml` afwijkt van
`packages/eid/package.json`.

## Toestellen testen

Op `http://127.0.0.1:47820/toestellen` stel je een toestel in (COM-poort of map) en zie je live wat het stuurt, als tekst en
als hex. Zonder toestel kan je een meting nabootsen. De instellingen staan in `toestellen.json` naast `config.json`.

- Metingen zijn medische gegevens: ze worden nooit bewaard of gelogd, ook de bestandsnaam niet.
- Alleen deze pagina kan toestellen instellen, door mappen bladeren en bestanden bekijken. Metingen gaan ook naar de websites
  die je er toelaat.
- Een bericht van een COM-poort is af na 300 ms stilte. Een bestand komt door als het een halve seconde niet meer
  verandert; wat al in de map stond, telt niet mee. Via **Bestanden** bekijk je die en haal je ze alsnog op als meting.
- Het programma wijzigt, verwijdert of start niets in een map. Snelkoppelingen naar bestanden slaat het over.

## Metingen in een website

Een website krijgt metingen als haar adres op `/toestellen` bij "Websites die metingen krijgen" staat. Dat staat los van
de websites die de eID mogen lezen: wie het ene mag, mag het andere niet vanzelf.

```js
const stroom = new EventSource("http://127.0.0.1:47820/v1/devices/events"); // met een token: ?token=…
stroom.addEventListener("devices", (e) => JSON.parse(e.data).devices); // [{ name, type, connected }], bij elke wijziging
stroom.addEventListener("measurement", (e) => JSON.parse(e.data)); // { device, receivedAt, file, text, data, measurement? }
stroom.addEventListener("rejected", (e) => JSON.parse(e.data)); // { device, receivedAt, problem }: vraag om opnieuw te verzenden
```

`GET /v1/devices` geeft dezelfde lijst één keer. `text` is de ruwe tekst, `data` de bytes in base64. Een meting gaat enkel naar
wie op dat moment luistert en wordt nooit bewaard. De COM-poort, het pad van een map en foutmeldingen van een toestel krijgt een website niet te zien; bij een bestand
krijgt ze wel de bestandsnaam (`file`).

`POST /v1/devices/open` met `{ "device": "Tonoref XML" }` opent de map van dat toestel in de verkenner van de pc. Een website kan
enkel een naam meegeven die op de pc is ingesteld, nooit een pad of een bestand.

Bij een **Nidek Tonoref II of III** bevat `measurement` de waarden, met `null` voor wat niet gemeten is:

```json
{
  "model": "TONOREF3", "vertexDistance": 12.0, "pupilDistance": { "far": 64.0, "near": null },
  "right": {
    "refraction": { "sphere": 1.0, "cylinder": -0.5, "axis": 177.0 },
    "keratometry": {
      "r1": { "mm": 8.01, "diopter": 42.13, "axis": 5.0 }, "r2": { "mm": 7.85, "diopter": 43.0, "axis": 95.0 },
      "average": { "mm": 7.93, "diopter": 42.57 }, "cylinder": { "diopter": -0.87, "axis": 5.0 }
    },
    "pressure": { "mmHg": 16.0, "kPa": 2.13 }, "pupilSize": 5.5
  },
  "left": { "refraction": null, "keratometry": null, "pressure": null, "pupilSize": null }
}
```

- Via de kabel en via XML-bestanden (type `folder`, UTF-16) komt dezelfde vorm aan. Een onvolledig XML-bestand wordt geweigerd.
- Zet I/F MODE op het toestel op `NCP10` voor de COM-poort. Een meting met een fout of ontbrekend controlegetal, een afgebroken meting en een
  onmogelijke waarde worden volledig geweigerd.
- Van elke soort telt de eerste waarde: de mediaan, of de laatste meting als er geen mediaan is. Bij de oogdruk is dat het
  gemiddelde; stuurt het toestel geen gemiddelde, dan blijft de oogdruk leeg.
- De as van R2 staat niet in het bericht en is berekend: loodrecht op R1. Pachymetrie wordt nog niet gelezen, ze staat wel in `text`.
- Nog niet nagekeken met een echt toestel of een echt XML-bestand.

## Afdrukken zonder venster

Op `http://127.0.0.1:47820/printers` kies je per soort document (bv. "Voorschrift" of "Etiket") een printer, lade, papier en
enkel- of dubbelzijdig, en druk je een test af. Elk merk werkt, want het gaat via het stuurprogramma van Windows; op Linux en macOS kan
het nog niet. De instellingen staan in `printers.json` naast `config.json`. Een website mag afdrukken als haar adres op die pagina
staat, los van de eID en de toestellen.

```js
const adres = "http://127.0.0.1:47820/v1/print";
await fetch(adres); // { kinds: [{ name, type }] }: document, label of ticket; nooit de printers zelf
await fetch(`${adres}/document?kind=Voorschrift&copies=2`, { method: "POST", headers: { "Content-Type": "application/pdf" }, body: pdf });
await fetch(`${adres}/label`, {
  method: "POST",
  headers: { "Content-Type": "application/json" },
  body: JSON.stringify({ kind: "Etiket", lines: ["Montuur 123", "€ 199,00"], code: { type: "code128", value: "123" }, copies: 1 }),
});
```

Lukt het niet, dan zegt `error.code` waarom, en kan de website het gewone afdrukvenster van de browser tonen:

| Code | Status | Wat |
| --- | --- | --- |
| `print-unknown-kind` | 404 | Dit soort document is op de pc niet ingesteld |
| `printer-missing` | 409 | De ingestelde printer bestaat niet meer |
| `printer-offline` | 409 | De printer staat uit, op pauze, zonder papier of meldt een fout |
| `print-failed` | 502 | De printer weigert de opdracht |
| `bad-request` | 400 | Geen (leesbare) PDF, meer dan 20 MB of 50 exemplaren, of een etiket waar de tekst of code niet leesbaar op past |

- Een PDF komt op ware grootte uit de printer, en alleen kleiner als het papier kleiner is. Hij wordt als beeld van hoogstens 400 punten per duim afgedrukt.
- `code.type` is `qr` of `code128`. Een ticket is zo lang als nodig; het papier afsnijden doet het stuurprogramma.
- De inhoud komt nooit in het logboek en het programma zet niets op schijf. Windows houdt een opdracht zelf even bij in zijn wachtrij, met de
  naam "Dafke eID".
- "Gelukt" betekent dat Windows de opdracht aannam. Valt de printer pas daarna uit, dan ziet de website dat niet.
- Nog niet nagekeken op een echte printer; de tests op Windows gebruiken "Microsoft Print to PDF".

## Hoe we weten dat het hetzelfde doet

- `packages/eid/tests/programma/programma.vergelijk.ts` stelt beide programma's dezelfde vragen en
  vergelijkt status, headers, inhoud, logboek, uitvoer en exitcodes.
- `packages/eid/tests/programma/kaartlezer.vergelijk.ts` (Linux) laat beide via PC/SC een nagebootste kaart lezen
  en vergelijkt ook elk commando dat de kaart krijgt, inclusief kaart eruit en erin en een foute PIN.
- `scripts/test-setup.ps1` (CI, Windows) werkt een oude release met het Node-programma bij, gaat terug, en
  verwijdert alles.

Bewust verschil: `skill` bestaat alleen in `npx dafke-eid`; het icoontje naast de klok, de toestellen en de printers alleen hier.

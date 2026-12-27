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
npm run test:toestellen   # de toestellenpagina in een browser (eenmalig: npx playwright install chromium)
npm run build:bridge      # build/installer/dafke-eid-<os>-<arch>, met de websites ingebakken
npm run build:installer   # Windows: public/downloads/projectx-eid-setup.exe
```

## Structuur

| Pad | Wat |
| --- | --- |
| `src/eid/` | Alles over de kaart: PC/SC (`pcsc.rs`), kaartcommando's en PIN (`card.rs`), gegevens ontleden (`parse.rs`), lezers volgen (`reader.rs`), diagnose, virtuele lezer (`mock.rs`) |
| `src/devices/` | Toestellen die metingen sturen via een COM-poort (`serial.rs`) of als bestand in een map (`folder.rs`), de waarden van een Tonoref (`tonoref.rs`, `measurement.rs`), en hun testpagina (`page/`) |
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
- Alleen deze pagina kan toestellen instellen. Metingen van een COM-poort gaan ook naar de websites die je er toelaat;
  bestanden uit een map nog niet (#33).
- Een bericht van een COM-poort is af na 300 ms stilte. Een bestand komt door als het een halve seconde niet meer
  verandert; wat al in de map stond, telt niet mee.

## Metingen in een website

Een website krijgt metingen als haar adres op `/toestellen` bij "Websites die metingen krijgen" staat. Dat staat los van
de websites die de eID mogen lezen: wie het ene mag, mag het andere niet vanzelf.

```js
const stroom = new EventSource("http://127.0.0.1:47820/v1/devices/events"); // met een token: ?token=…
stroom.addEventListener("devices", (e) => JSON.parse(e.data).devices); // [{ name, connected }], bij elke wijziging
stroom.addEventListener("measurement", (e) => JSON.parse(e.data)); // { device, receivedAt, text, data, measurement? }
stroom.addEventListener("rejected", (e) => JSON.parse(e.data)); // { device, receivedAt, problem }: vraag om opnieuw te verzenden
```

`GET /v1/devices` geeft dezelfde lijst één keer. `text` is de ruwe tekst, `data` de bytes in base64. Een meting gaat enkel naar
wie op dat moment luistert en wordt nooit bewaard. De COM-poort en foutmeldingen van een toestel krijgt een website niet te zien.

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

- Zet I/F MODE op het toestel op `NCP10`. Een meting met een fout of ontbrekend controlegetal, een afgebroken meting en een
  onmogelijke waarde worden volledig geweigerd.
- Van elke soort telt de eerste waarde: de mediaan, of de laatste meting als er geen mediaan is. Bij de oogdruk is dat het
  gemiddelde; stuurt het toestel geen gemiddelde, dan blijft de oogdruk leeg.
- De as van R2 staat niet in het bericht en is berekend: loodrecht op R1. Pachymetrie wordt nog niet gelezen, ze staat wel in `text`.
- Nog niet nagekeken met een echt toestel.

## Hoe we weten dat het hetzelfde doet

- `packages/eid/tests/programma/programma.vergelijk.ts` stelt beide programma's dezelfde vragen en
  vergelijkt status, headers, inhoud, logboek, uitvoer en exitcodes.
- `packages/eid/tests/programma/kaartlezer.vergelijk.ts` (Linux) laat beide via PC/SC een nagebootste kaart lezen
  en vergelijkt ook elk commando dat de kaart krijgt, inclusief kaart eruit en erin en een foute PIN.
- `scripts/test-setup.ps1` (CI, Windows) werkt een oude release met het Node-programma bij, gaat terug, en
  verwijdert alles.

Bewust verschil: `skill` bestaat alleen in `npx dafke-eid`; het icoontje naast de klok en de toestellen alleen hier.

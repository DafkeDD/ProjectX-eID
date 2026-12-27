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
| `src/devices/` | Toestellen die metingen sturen via een COM-poort (`serial.rs`) of als bestand in een map (`folder.rs`), en hun testpagina (`page/`) |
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
- Alleen deze pagina kan toestellen instellen en metingen zien. Metingen aan andere websites geven volgt in #32 en #33.
- Een bericht van een COM-poort is af na 300 ms stilte. Een bestand komt door als het een halve seconde niet meer
  verandert; wat al in de map stond, telt niet mee.

## Hoe we weten dat het hetzelfde doet

- `packages/eid/tests/programma/programma.vergelijk.ts` stelt beide programma's dezelfde vragen en
  vergelijkt status, headers, inhoud, logboek, uitvoer en exitcodes.
- `packages/eid/tests/programma/kaartlezer.vergelijk.ts` (Linux) laat beide via PC/SC een nagebootste kaart lezen
  en vergelijkt ook elk commando dat de kaart krijgt, inclusief kaart eruit en erin en een foute PIN.
- `scripts/test-setup.ps1` (CI, Windows) werkt een oude release met het Node-programma bij, gaat terug, en
  verwijdert alles.

Bewust verschil: `skill` bestaat alleen in `npx dafke-eid`; het icoontje naast de klok en de toestellen alleen hier.

# ProjectX eID

Een kleine Next.js-app die een Belgische eID inleest, in de browser én via de opdrachtregel.
Gebouwd op [`@dafkedd/eid`](https://github.com/DafkeDD/DafkeDD_EID). English: [README.md](README.md).

## Hoe het werkt

Een browser kan niet zelf met een kaartlezer praten. Daarom draait er op de pc een klein programma,
`dafke-eid` (de bridge), dat de kaartlezer via PC/SC aanspreekt en de kaart doorgeeft aan toegelaten
websites op `127.0.0.1:47820`. Deze app toont wat de bridge leest.

## Aan de slag

Vereist Node 20 of nieuwer en een kaartlezer met een eID (of de virtuele kaart).

```bash
npm install
npm run eid:bridge      # start de bridge en laat http://localhost:3000 toe
npm run dev             # in een tweede terminal: http://localhost:3000
```

Geen kaartlezer bij de hand? Open http://localhost:3000/?mock=1 (virtuele kaart, geen bridge nodig),
of start `npm run eid:bridge:mock` voor een virtuele lezer via de echte bridge.

## Lezen via de opdrachtregel

| Commando | Wat |
| --- | --- |
| `npm run eid:readers` | Kaartlezers tonen |
| `npm run eid:read` | Kaart lezen (persoonsgegevens afgeschermd) |
| `npm run eid:read -- --full` | Alles tonen |
| `npm run eid:read:json` | Alles als JSON (foto in base64) |
| `npm run eid:read:mock` | Virtuele kaart |
| `npm run eid:diag` | Diagnose voor support |

## Structuur

| Pad | Wat |
| --- | --- |
| `app/page.tsx` | De pagina |
| `components/eid-section.tsx` | Laadt de lezer alleen in de browser |
| `components/eid-provider.tsx` | `ProjectEidProvider` rond `EidProvider` |
| `components/eid-reader.tsx` | Status en kaartgegevens (`useEid()`) |
| `lib/eid-client.ts` | Kiest echte bridge of virtuele kaart (`?mock=1`) |
| `lib/eid-view.ts` | Zet kaartgegevens om naar wat de pagina toont, met afscherming |
| `tests/` | Vitest-tests met de virtuele kaart |
| `vendor/` | Het pakket `@dafkedd/eid` als `.tgz`, tot het gepubliceerd is |

## In een andere repo gebruiken

1. Kopieer `vendor/dafkedd-eid-*.tgz` en installeer het: `npm install ./vendor/dafkedd-eid-0.2.0.tgz`.
   Zodra het pakket gepubliceerd is, wordt dat gewoon `npm install @dafkedd/eid`.
2. Kopieer `components/` en `lib/` (of alleen wat je nodig hebt) en zet `<EidSection />` op een pagina.
3. Laat je website toe in de bridge: `npx dafke-eid serve --origin https://jouw-site.be`.
   Eindgebruikers installeren het programma `dafke-eid` (zie de docs van `@dafkedd/eid`).

Aanmelden met PIN en het token op de server controleren kan ook: zie `docs/aan-de-slag.md` in DafkeDD_EID.

## Instellingen

| Variabele | Standaard | Wat |
| --- | --- | --- |
| `NEXT_PUBLIC_EID_BRIDGE_URL` | `http://127.0.0.1:47820` | Adres van de bridge |

## Ontwikkelen

```bash
npm run typecheck
npm test
npm run build
npm run check          # alle drie
```

## Privacy

Persoonsgegevens blijven in de browser: de app stuurt niets naar een server en bewaart niets.
Rijksregisternummer en straat zijn standaard afgeschermd ("Toon alles" om ze te zien).

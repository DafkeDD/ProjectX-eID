# ProjectX eID

[English](README.md) · **Nederlands**

Een kleine Next.js-app die een Belgische eID inleest, in de browser én via de opdrachtregel.
Gebouwd op [`@dafkedd/eid`](packages/eid), dat ook in deze repo staat.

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

De install-scripts van `esbuild` en `koffi` staan in `allowScripts` in `package.json`, dus nieuwere npm-
versies blokkeren ze niet meer. Eerder al geïnstalleerd met de waarschuwing? Doe één keer `npm rebuild esbuild koffi`.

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
| `app/download/page.tsx` | Downloadpagina voor de Windows-setup (`/download`) |
| `lib/releasenotes.ts` | Releasenotes per versie, in het Nederlands en het Frans |
| `installer/eid-installer.json` | Websites die in de setup worden ingebakken |
| `scripts/build-bridge.mjs` | Bouwt het eID-programma (`npm run build:bridge`) |
| `scripts/build-installer.mjs` | Bouwt de Windows-setup (`npm run build:installer`) |
| `installer/dafke-eid.iss` | Inno Setup-script voor het eID-programma |
| `tests/` | Vitest-tests met de virtuele kaart |
| `packages/eid/` | Het pakket `@dafkedd/eid`: broncode, tests en docs (npm-workspace) |
| `bridge/` | Het eID-programma voor eindgebruikers, in Rust ([uitleg](bridge/README.md)) |

## Installer voor eindgebruikers (Windows)

Eindgebruikers hebben het eID-programma nodig. Met één commando bouw je een setup waarin de websites
van ProjectX al ingebakken zitten: dubbelklikken volstaat, zonder beheerdersrechten, en het programma
start daarna automatisch bij het aanmelden in Windows.

1. De websites van ProjectX (lokaal, QA, ACC, productie) staan in `installer/eid-installer.json` (`origins`, en
   `authOrigins` als je aanmelden met PIN gebruikt).
2. Eenmalig: `winget install JRSoftware.InnoSetup`, [Rust](https://rustup.rs) en de C++ Build Tools van Visual Studio.
3. Bouwen (op Windows, Node 22 of 24):

   ```powershell
   npm run build:installer
   ```

Alles zit in deze repo: het programma wordt gebouwd uit `bridge/` (Rust,
`npm run build:bridge`, werkt op elk platform) en de setup uit `installer/dafke-eid.iss`.
Je hoeft de setup meestal niet zelf te bouwen: CI bouwt en test hem op Windows bij elke PR, en
elke release op GitHub bevat `projectx-eid-setup-<versie>.exe`.

Resultaat: `public/downloads/projectx-eid-setup.exe` (+ `.sha256`). De app toont automatisch de knop
"eID-programma installeren" als het programma niet draait, en die wijst naar dit bestand (ander adres:
`NEXT_PUBLIC_EID_SETUP_URL`).

**Downloadpagina.** Op `/download` (bv. https://prod.dafkedd.be/download) staat de setup met versie,
grootte, SHA-256 en de releasenotes, met een taalwissel NL/FR (ook via `?lang=fr`). Versie en setup
komen uit hetzelfde image, dus QA, ACC en productie tonen elk hun eigen versie. De releasenotes staan
in `lib/releasenotes.ts`; een test faalt als de versie uit `package.json` er niet in beide talen in staat.

IT kan de setup stil uitrollen: `projectx-eid-setup.exe /VERYSILENT /SUPPRESSMSGBOXES`
(zie `packages/eid/docs/uitrollen.md` voor Intune en extra parameters).

**Geen token in de setup.** Alles wat in een programma zit dat mensen downloaden, kan eruit gehaald
worden, dus een ingebakken token is niet geheim. `build:installer` weigert daarom een `token` in
`eid-installer.json`. Wil je toch een token, geef het dan per pc mee bij het stil installeren
(`/TOKEN=…`) en lever het aan de webapp via een veilig kanaal. Voor gewoon lezen volstaat de lijst
met toegelaten websites.

**Ondertekenen.** De setup is niet ondertekend, dus Windows SmartScreen toont een waarschuwing
("Meer informatie" → "Toch uitvoeren"). Voor eindgebruikers is een code-signing-certificaat aan te raden.

## In een andere repo gebruiken

1. Installeer het pakket uit zijn GitHub-release (zonder login, de repo is publiek):
   `npm install https://github.com/DafkeDD/ProjectX-eID/releases/download/eid-v0.2.0/dafkedd-eid-0.2.0.tgz`.
   De workflow `eID-pakket` maakt die release als `packages/eid` verandert op `main`; voor een nieuwe release
   verhoog je eerst de versie in `packages/eid/package.json`.
2. Kopieer `components/` en `lib/` (of alleen wat je nodig hebt) en zet `<EidSection />` op een pagina.
3. Laat je website toe in de bridge: `npx dafke-eid serve --origin https://jouw-site.be`.
   Eindgebruikers installeren het programma `dafke-eid` (zie de docs van `@dafkedd/eid`).
4. Claude Code: `npm install` zet een skill in `.claude/skills/dafkedd-eid/` die Claude het hele
   pakket uitlegt. Niet gebeurd (pnpm, bun, `--ignore-scripts`)? Doe `npx dafke-eid skill`.
   Zie [packages/eid/docs/claude-skill.md](packages/eid/docs/claude-skill.md).
   Zegt npm dat install-scripts geblokkeerd zijn (`allowScripts`)? Doe
   `npm install-scripts approve @dafkedd/eid koffi --no-allow-scripts-pin` en daarna
   `npm rebuild @dafkedd/eid koffi`. Zie [npm blokkeert install-scripts](packages/eid/docs/claude-skill.md#npm-blokkeert-install-scripts-allowscripts).

Aanmelden met PIN en het token op de server controleren kan ook: zie `packages/eid/docs/aan-de-slag.md`.

## Instellingen

| Variabele | Standaard | Wat |
| --- | --- | --- |
| `NEXT_PUBLIC_EID_BRIDGE_URL` | `http://127.0.0.1:47820` | Adres van de bridge |

### Toegelaten websites op een geïnstalleerde pc

`dafke-eid config` toont welke websites het geïnstalleerde programma toelaat. Eén toevoegen zonder
opnieuw te installeren kan met bv. `dafke-eid config --add-auth-origin http://localhost:4000`
(aanmelden met PIN) of `--add-origin` (alleen lezen); het programma herstart vanzelf. Een update
voegt de websites uit de nieuwe setup toe en laat de bestaande staan. Zie `packages/eid/docs/bridge.md`.

## Ontwikkelen

```bash
npm run typecheck
npm test
npm run build
npm run check          # alle drie
```

## Releasen (QA → ACC → Release)

Branches: `developer` (werk) → `main` (via PR) → `release` (via PR). Op `developer`, `main` en elke PR
draaien alleen de tests (`ci.yml`). Alleen een push naar `release` start de releasestraat
(`release.yml`), zoals in Azure DevOps:

| Stap | Environment | Wat |
| --- | --- | --- |
| CI | — | Typecheck, tests en build op Linux en Windows; Windows-setup bouwen en testen; Docker-image bouwen |
| Image | — | Docker-image (met de Windows-setup erin) naar `ghcr.io` |
| QA | `qa` | Dat image uitrollen naar https://qa.dafkedd.be |
| ACC | `acc` | Hetzelfde image naar https://acc.dafkedd.be |
| Release | `production` | Hetzelfde image naar https://prod.dafkedd.be, dan tag `v<versie>` + GitHub-release met de Windows-setup, zip en sha256 |

Onze eigen Debian-server met Docker en Caddy haalt elke nieuwe versie zelf op (geen inkomende SSH nodig). Instellen:
[deploy/README.nl.md](deploy/README.nl.md).

Een release maken:

```bash
npm run version:patch   # of version:minor / version:major, op developer
```

Vul daarna de releasenotes voor de nieuwe versie aan in `lib/releasenotes.ts` (Nederlands en Frans).

Commit, PR `developer → main`, daarna PR `main → release`. Na de merge loopt de straat. Bestaat de tag
al, dan wordt er geen release gemaakt.

Het pakket `@dafkedd/eid` heeft een eigen versie (`packages/eid/package.json`). De stap Release
publiceert het naar **npmjs.com** en **GitHub Packages** als die versie daar nog niet staat; verhogen
met `npm version patch -w @dafkedd/eid`.

**npmjs.com (eenmalig instellen).** Maak op npmjs.com de gratis organisatie **dafkedd**, maak een token
via **Access Tokens → Generate New Token → Granular** (pakketscope `@dafkedd`, Read and write) en zet het
in deze repo onder **Settings → Secrets and variables → Actions** als `NPM_TOKEN`. Zonder dat secret
slaat de straat npmjs.com over met een waarschuwing. GitHub Packages heeft niets extra nodig.

**Knoppen om goed te keuren (eenmalig instellen).** Ga naar **Settings → Environments** en open `acc`
en `production` (ze verschijnen na de eerste run, of maak ze met **New environment**). Vink
**Required reviewers** aan, voeg jezelf toe en klik op **Save protection rules**. Daarna wacht die stap
in het tabblad **Actions** op een knop **Review deployments → Approve and deploy**. Zet bij
**Deployment branches and tags** eventueel **Selected branches: release**, zodat alleen `release` er mag
uitrollen.

## Privacy

Persoonsgegevens blijven in de browser: de app stuurt niets naar een server en bewaart niets.
Rijksregisternummer en straat zijn standaard afgeschermd ("Toon alles" om ze te zien).

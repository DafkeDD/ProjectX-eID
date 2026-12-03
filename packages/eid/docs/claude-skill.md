# Claude Code-skill

Het pakket bevat een [Claude Code-skill](https://code.claude.com/docs/en/skills) die uitlegt hoe
`@dafkedd/eid` werkt: de kaart lezen met `EidProvider`/`useEid`, aanmelden met PIN en het token
controleren op de server, de bridge en het commando `dafke-eid`, welke websites toegelaten zijn,
de installer voor eindgebruikers en de beveiligingsregels. Claude gebruikt hem vanzelf zodra je in
dat project iets met de eID vraagt.

De skill komt in je project terecht als `.claude/skills/dafkedd-eid/SKILL.md`. Commit dat bestand
mee, dan heeft iedereen in het team hem.

## Hoe komt hij in je project?

**Automatisch bij `npm install @dafkedd/eid`.** De postinstall van het pakket zet de skill in de map
waar je `npm install` startte. Er verschijnt niets als hij er al stond.

**Of expliciet:**

```bash
npx dafke-eid skill                 # in de map van je project
npx dafke-eid skill --dir ../app    # een andere map
npx dafke-eid skill --force         # ook een eigen versie overschrijven
```

Gebruik het commando als de postinstall niet draait:

| Situatie | Waarom geen postinstall |
| --- | --- |
| npm met `allowScripts` (nieuwere npm-versies) | Scripts van pakketten zijn geblokkeerd tot je ze goedkeurt, zie hieronder |
| pnpm 10+, bun | Voeren scripts van pakketten standaard niet uit |
| `npm install --ignore-scripts`, `ignore-scripts=true` in `.npmrc` | Scripts staan uit |
| CI (`CI=true`) | Bewust overgeslagen: CI hoort je repo niet te wijzigen. Toch wel: `DAFKE_EID_SKILL=1` |
| Globale installatie (`npm i -g`) | Er is geen project |

Nooit automatisch: zet de omgevingsvariabele `DAFKE_EID_SKILL=0`.

## npm blokkeert install-scripts (`allowScripts`)

Nieuwere npm-versies voeren install-scripts van afhankelijkheden niet meer uit, tenzij ze in het veld
`allowScripts` van je `package.json` staan. Na `npm install @dafkedd/eid` zie je dan:

```text
npm warn install-scripts 2 packages had install scripts blocked because they are not covered by allowScripts:
npm warn install-scripts   @dafkedd/eid@0.2.0 (postinstall: node scripts/postinstall.mjs)
npm warn install-scripts   koffi@3.4.0 (install: node ./cnoke.cjs -P . -D src/koffi --prebuild --release)
```

Wat elk script doet en wat er gebeurt als het niet draait:

| Pakket | Script | Geblokkeerd? |
| --- | --- | --- |
| `@dafkedd/eid` | Zet de Claude-skill in je project (dit document) | Geen skill. Werkt verder gewoon; `npx dafke-eid skill` doet hetzelfde |
| `koffi` (PC/SC voor de kaartlezer) | Zoekt de kant-en-klare binary en bouwt hem zelf als die er niet is | Op Windows, macOS, Linux en BSD komt de binary uit een apart pakket (`@koromix/koffi-<platform>`) en werkt de kaartlezer ook zonder script. Alleen op een ongewoon platform zonder binary heb je het script nodig |

Toestaan (schrijft `allowScripts` in je `package.json`, commit dat mee):

```bash
npm install-scripts approve @dafkedd/eid koffi --no-allow-scripts-pin
npm rebuild @dafkedd/eid koffi   # de scripts nu alsnog uitvoeren
```

Of zet het zelf in `package.json`:

```json
"allowScripts": {
  "@dafkedd/eid": true,
  "koffi": true
}
```

Zonder `--no-allow-scripts-pin` schrijft npm `pakket@versie`, en dan blokkeert elke update opnieuw.
Wil je de skill niet, zet dan `"@dafkedd/eid": false` (of `npm install-scripts deny @dafkedd/eid`):
npm slaat het script dan stil over.

In deze repo zelf hoeft dat niet: `@dafkedd/eid` is hier een workspace en die mag altijd. De root-
`package.json` laat `esbuild` en `koffi` toe.

## Waarom zowel postinstall als een commando?

Een postinstall is het enige dat echt "vanzelf" gaat, maar hij is niet betrouwbaar: steeds meer
pakketbeheerders en bedrijven zetten scripts van afhankelijkheden uit, omdat ze een bekend
aanvalspad zijn. Daarom doet de postinstall alleen het veilige minimum (één bestand in `.claude/`
schrijven, nooit falen, niets downloaden) en is `npx dafke-eid skill` de weg die altijd werkt.

## Bijwerken en eigen aanpassingen

Na de frontmatter staat een regel `<!-- @dafkedd/eid 0.2.0 — automatisch geplaatst … -->`.

- **Met** die regel: het bestand hoort bij het pakket. Een nieuwe versie van `@dafkedd/eid` werkt
  het bij (postinstall of `npx dafke-eid skill`).
- **Zonder** die regel: het is jouw versie en wordt nooit overschreven, behalve met `--force`.

Wil je iets toevoegen voor je eigen project, zet het dan liever in een aparte skill of in
`CLAUDE.md`, zodat de pakketversie gewoon kan bijwerken.

## Waar de skill vandaan komt

De bron staat in [`packages/eid/skill/SKILL.md`](../skill/SKILL.md) en wordt mee gepubliceerd naar
npmjs.com en GitHub Packages. Pas je de werking van het pakket aan, werk dan ook dat bestand bij.

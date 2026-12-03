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
| pnpm 10+, bun | Voeren scripts van pakketten standaard niet uit |
| `npm install --ignore-scripts`, `ignore-scripts=true` in `.npmrc` | Scripts staan uit |
| CI (`CI=true`) | Bewust overgeslagen: CI hoort je repo niet te wijzigen. Toch wel: `DAFKE_EID_SKILL=1` |
| Globale installatie (`npm i -g`) | Er is geen project |

Nooit automatisch: zet de omgevingsvariabele `DAFKE_EID_SKILL=0`.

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

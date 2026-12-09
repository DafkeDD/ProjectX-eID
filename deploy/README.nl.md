# Uitrollen naar de eigen server (QA, ACC, productie)

[English](README.md) · **Nederlands**

ProjectX draait op één Debian-server, in Docker, met [Caddy](https://caddyserver.com) ervoor voor HTTPS:

| Omgeving | Adres | Container |
| --- | --- | --- |
| QA | https://qa.dafkedd.be | `projectx-qa` |
| ACC | https://acc.dafkedd.be | `projectx-acc` |
| Productie | https://prod.dafkedd.be | `projectx-production` |

## Hoe het werkt

De server **haalt zelf op**: GitHub hoeft niet bij de server te kunnen, dus de SSH-poort mag dicht blijven
of beperkt zijn tot een paar IP-adressen.

1. Bij een push naar `release` bouwt de pipeline (`.github/workflows/release.yml`) één Docker-image en zet
   het op `ghcr.io` (publiek, het image bevat geen geheimen).
2. De stappen QA, ACC en Release maken elk een GitHub-deployment aan (task `deploy:server`) met dat image,
   en wachten.
3. De dienst `projectx-agent` op de server kijkt elke 20 seconden of er een nieuwe deployment is, haalt het
   image op, start het en meldt `success` of `failure` terug. Wordt de nieuwe versie niet gezond, dan
   zet de server de vorige terug.
4. De pipeline ziet het antwoord en probeert daarna het adres van de omgeving. Kan GitHub er niet bij (bv.
   een GeoIP-firewall vóór de server), dan is dat alleen een waarschuwing: de gezondheidscheck van de server beslist.

De agent gebruikt een GitHub-token dat alleen deployments van deze repo mag lezen en bijwerken, en voert
alleen deployments uit die de pipeline zelf (`github-actions[bot]`) aanmaakte.

## Eenmalig instellen

### 1. DNS

Maak bij de beheerder van `dafkedd.be` drie A-records die naar de server wijzen. Laat bestaande records
(zoals MX voor mail) staan.

| Naam | Type | Waarde |
| --- | --- | --- |
| `qa` | A | `51.75.77.10` |
| `acc` | A | `51.75.77.10` |
| `prod` | A | `51.75.77.10` |

Controleren (mag een tijdje duren):

```bash
nslookup qa.dafkedd.be
```

Poort 80 en 443 moeten van buitenaf tot bij de server geraken (voor Let's Encrypt en de websites).

### 2. GitHub-token voor de server

Ga naar [Fine-grained tokens → Generate new token](https://github.com/settings/personal-access-tokens/new):

- **Token name**: `projectx-server`
- **Expiration**: bv. 1 jaar (zet een herinnering om het te vernieuwen)
- **Repository access**: *Only select repositories* → `DafkeDD/ProjectX-eID`
- **Permissions → Repository permissions → Deployments**: *Read and write*

Klik op **Generate token** en kopieer het (begint met `github_pat_`). Plak het nergens anders dan in stap 3.

### 3. De server klaarzetten

Log in op de server en voer het script uit als root (of met `sudo`). Het installeert Docker, zet Caddy en
de agent op, en vraagt op het einde het token. Je mag het later opnieuw uitvoeren.

```bash
curl -fsSL https://raw.githubusercontent.com/DafkeDD/ProjectX-eID/developer/deploy/setup-server.sh -o setup-server.sh
bash setup-server.sh --qa qa.dafkedd.be --acc acc.dafkedd.be --prod prod.dafkedd.be --email jij@dafkedd.be
```

Het e-mailadres gebruikt Let's Encrypt alleen om te waarschuwen als een certificaat dreigt te vervallen.

**Achter een andere reverse proxy?** Staat er vóór je server een proxy die zelf HTTPS doet en gewoon HTTP
naar poort 80 doorstuurt (bv. Traefik of Nginx bij je VPS-beheerder), voeg dan `--tls-at-proxy` toe. Caddy
doet dan alleen HTTP en vraagt geen certificaten aan; het certificaat staat op die proxy.

### 4. Adres per omgeving

Ga naar **Settings → Environments**, open `qa`, `acc` en `production` (of maak ze met
**New environment**) en voeg onder **Environment variables** telkens `DEPLOY_URL` toe:

| Environment | `DEPLOY_URL` |
| --- | --- |
| `qa` | `https://qa.dafkedd.be` |
| `acc` | `https://acc.dafkedd.be` |
| `production` | `https://prod.dafkedd.be` |

Zonder `DEPLOY_URL` slaat de pipeline die omgeving over met een waarschuwing. Zet ook **Required
reviewers** op `acc` en `production`, dan wacht de pipeline op jouw goedkeuring voor die stappen.

## Uitrollen

Gewoon releasen zoals in de hoofd-README: PR `main → release`. In het tabblad **Actions** zie je
**Image → QA → ACC → Release**, en in de stap "Uitrollen" wat de server terugmeldt.

**Terug naar een vorige versie:** open in **Actions** de run van die versie en kies **Re-run jobs** op de
stap van de omgeving. Die maakt een nieuwe deployment met het image van toen.

## Op de server kijken

```bash
journalctl -u projectx-agent -f
docker ps
docker logs --tail 100 projectx-production
docker logs --tail 100 caddy
cat /opt/projectx/production/.env
```

| Pad | Wat |
| --- | --- |
| `/opt/projectx/bin/agent` | De dienst `projectx-agent`: deployments ophalen en uitrollen |
| `/opt/projectx/bin/deploy` | Eén omgeving uitrollen: `deploy <qa\|acc\|production> <image>` |
| `/opt/projectx/agent.env` | Het GitHub-token (alleen leesbaar voor `deploy`) |
| `/opt/projectx/<omgeving>/` | `compose.yml` en `.env` (welk image draait) |
| `/opt/projectx/caddy/` | `Caddyfile` en `compose.yml` van Caddy |

**Token vernieuwen:** maak een nieuw token (stap 2), en dan op de server:

```bash
rm /opt/projectx/agent.env
bash setup-server.sh --qa qa.dafkedd.be --acc acc.dafkedd.be --prod prod.dafkedd.be --email jij@dafkedd.be
```

Een domein wijzigen: voer `setup-server.sh` opnieuw uit met de nieuwe namen, en pas
`installer/eid-installer.json` aan (de websites die het eID-programma toelaat).

# Uitrollen naar de eigen server (QA, ACC, productie)

[English](README.md) · **Nederlands**

ProjectX draait op één Debian-server, in Docker, met [Caddy](https://caddyserver.com) ervoor voor HTTPS:

| Omgeving | Adres | Container |
| --- | --- | --- |
| QA | https://qa.dafkedd.be | `projectx-qa` |
| ACC | https://acc.dafkedd.be | `projectx-acc` |
| Productie | https://prod.dafkedd.be | `projectx-production` |

De release-pipeline (`.github/workflows/release.yml`) bouwt bij een push naar `release` één Docker-image,
zet het op `ghcr.io` en rolt **hetzelfde** image na elkaar uit naar QA, ACC en productie. GitHub logt via
SSH in als de gebruiker `deploy`. Die sleutel mag op de server niets anders dan `/opt/projectx/bin/deploy`
starten: geen shell, geen bestanden lezen. Wordt een nieuwe versie niet gezond, dan zet de server de
vorige versie terug.

## Eenmalig instellen

### 1. DNS

Maak bij de beheerder van `dafkedd.be` drie A-records die naar de server wijzen:

| Naam | Type | Waarde |
| --- | --- | --- |
| `qa` | A | `51.75.77.10` |
| `acc` | A | `51.75.77.10` |
| `prod` | A | `51.75.77.10` |

Controleren (mag een tijdje duren):

```bash
nslookup qa.dafkedd.be
```

### 2. De server klaarzetten

Log in (bij OVH als `debian`, root mag meestal niet rechtstreeks) en voer het script uit met `sudo`. Het installeert Docker, maakt de gebruiker `deploy`, zet Caddy
op en toont op het einde de waarden voor GitHub. Je mag het later opnieuw uitvoeren.

```bash
ssh -p 22822 debian@51.75.77.10
```

```bash
curl -fsSL https://raw.githubusercontent.com/DafkeDD/ProjectX-eID/developer/deploy/setup-server.sh -o setup-server.sh
sudo bash setup-server.sh --host 51.75.77.10 --ssh-port 22822 --qa qa.dafkedd.be --acc acc.dafkedd.be --prod prod.dafkedd.be --email jij@dafkedd.be
```

Het e-mailadres gebruikt Let's Encrypt alleen om te waarschuwen als een certificaat dreigt te vervallen.
Heeft je hostingprovider een firewall, zet dan poort 80 en 443 open (en laat 22822 open).

### 3. Secrets in GitHub

Ga naar **Settings → Secrets and variables → Actions → Secrets → New repository secret** en maak
deze vijf aan, met de waarden die het script toonde:

| Secret | Waarde |
| --- | --- |
| `DEPLOY_HOST` | `51.75.77.10` |
| `DEPLOY_PORT` | `22822` |
| `DEPLOY_USER` | `deploy` |
| `DEPLOY_KNOWN_HOSTS` | de regels die beginnen met `[51.75.77.10]:22822` |
| `DEPLOY_SSH_KEY` | de privésleutel, inclusief `-----BEGIN …` en `-----END …` |

Gooi daarna de kopie van de sleutel op de server weg:

```bash
rm /opt/projectx/github-deploy-key
```

### 4. Adres per omgeving

Ga naar **Settings → Environments**, open `qa`, `acc` en `production` (of maak ze met
**New environment**) en voeg onder **Environment variables** telkens `DEPLOY_URL` toe:

| Environment | `DEPLOY_URL` |
| --- | --- |
| `qa` | `https://qa.dafkedd.be` |
| `acc` | `https://acc.dafkedd.be` |
| `production` | `https://prod.dafkedd.be` |

Na het uitrollen controleert de pipeline dat adres. Zet ook **Required reviewers** op `acc` en
`production`, dan wacht de pipeline op jouw goedkeuring voor die stappen.

## Uitrollen

Gewoon releasen zoals in de hoofd-README: PR `main → release`. In het tabblad **Actions** zie je
**Image → QA → ACC → Release**. Zolang `DEPLOY_HOST` niet ingesteld is, slaan QA, ACC en productie
het uitrollen over met een waarschuwing.

**Terug naar een vorige versie:** open in **Actions** de run van die versie en kies
**Re-run jobs** op de stap van de omgeving. Die zet precies het image van toen terug.

## Op de server kijken

```bash
docker ps
docker logs --tail 100 projectx-production
docker logs --tail 100 caddy
cat /opt/projectx/production/.env
```

| Map | Wat |
| --- | --- |
| `/opt/projectx/bin/deploy` | Script dat GitHub via SSH aanroept |
| `/opt/projectx/<omgeving>/` | `compose.yml` en `.env` (welk image draait) |
| `/opt/projectx/caddy/` | `Caddyfile` en `compose.yml` van Caddy |

Een domein wijzigen: voer `setup-server.sh` opnieuw uit met de nieuwe namen, en pas
`installer/eid-installer.json` aan (de websites die het eID-programma toelaat).

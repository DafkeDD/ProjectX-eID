# Deploying to your own server (QA, ACC, production)

**English** · [Nederlands](README.nl.md)

ProjectX runs on one Debian server, in Docker, with [Caddy](https://caddyserver.com) in front for HTTPS:

| Environment | Address | Container |
| --- | --- | --- |
| QA | https://qa.dafkedd.be | `projectx-qa` |
| ACC | https://acc.dafkedd.be | `projectx-acc` |
| Production | https://prod.dafkedd.be | `projectx-production` |

On a push to `release`, the release pipeline (`.github/workflows/release.yml`) builds one Docker image,
pushes it to `ghcr.io` and deploys **the same** image to QA, ACC and production in turn. GitHub logs in
over SSH as the user `deploy`. On the server that key can do nothing but start `/opt/projectx/bin/deploy`:
no shell, no reading files. If a new version does not become healthy, the server puts the previous
version back.

## One-time setup

### 1. DNS

At the registrar of `dafkedd.be`, create three A records pointing to the server:

| Name | Type | Value |
| --- | --- | --- |
| `qa` | A | `51.75.77.10` |
| `acc` | A | `51.75.77.10` |
| `prod` | A | `51.75.77.10` |

Check (may take a while):

```bash
nslookup qa.dafkedd.be
```

### 2. Prepare the server

Log in (on OVH as `debian`; root usually may not log in directly) and run the script with `sudo`. It installs Docker, creates the user `deploy`, sets up Caddy and
prints the values for GitHub at the end. You can run it again later.

```bash
ssh -p 22822 debian@51.75.77.10
```

```bash
curl -fsSL https://raw.githubusercontent.com/DafkeDD/ProjectX-eID/developer/deploy/setup-server.sh -o setup-server.sh
sudo bash setup-server.sh --host 51.75.77.10 --ssh-port 22822 --qa qa.dafkedd.be --acc acc.dafkedd.be --prod prod.dafkedd.be --email jij@dafkedd.be
```

Let's Encrypt only uses the email address to warn you when a certificate is about to expire.
If your hosting provider has a firewall, open ports 80 and 443 (and keep 22822 open).

### 3. Secrets in GitHub

Go to **Settings → Secrets and variables → Actions → Secrets → New repository secret** and create
these five, with the values the script printed:

| Secret | Value |
| --- | --- |
| `DEPLOY_HOST` | `51.75.77.10` |
| `DEPLOY_PORT` | `22822` |
| `DEPLOY_USER` | `deploy` |
| `DEPLOY_KNOWN_HOSTS` | the lines starting with `[51.75.77.10]:22822` |
| `DEPLOY_SSH_KEY` | the private key, including `-----BEGIN …` and `-----END …` |

Then delete the copy of the key on the server:

```bash
rm /opt/projectx/github-deploy-key
```

### 4. Address per environment

Go to **Settings → Environments**, open `qa`, `acc` and `production` (or create them with
**New environment**) and add `DEPLOY_URL` under **Environment variables** for each:

| Environment | `DEPLOY_URL` |
| --- | --- |
| `qa` | `https://qa.dafkedd.be` |
| `acc` | `https://acc.dafkedd.be` |
| `production` | `https://prod.dafkedd.be` |

After deploying, the pipeline checks that address. Also set **Required reviewers** on `acc` and
`production`, so the pipeline waits for your approval before those steps.

## Deploying

Release as described in the main README: PR `main → release`. The **Actions** tab shows
**Image → QA → ACC → Release**. As long as `DEPLOY_HOST` is not set, QA, ACC and production skip the
deployment with a warning.

**Back to a previous version:** in **Actions**, open the run of that version and choose
**Re-run jobs** on the step of the environment. That puts exactly that run's image back.

## Looking around on the server

```bash
docker ps
docker logs --tail 100 projectx-production
docker logs --tail 100 caddy
cat /opt/projectx/production/.env
```

| Path | What |
| --- | --- |
| `/opt/projectx/bin/deploy` | Script GitHub calls over SSH |
| `/opt/projectx/<environment>/` | `compose.yml` and `.env` (which image runs) |
| `/opt/projectx/caddy/` | Caddy's `Caddyfile` and `compose.yml` |

To change a domain: run `setup-server.sh` again with the new names, and update
`installer/eid-installer.json` (the websites the eID program allows).

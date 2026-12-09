# Deploying to your own server (QA, ACC, production)

**English** · [Nederlands](README.nl.md)

ProjectX runs on one Debian server, in Docker, with [Caddy](https://caddyserver.com) in front for HTTPS:

| Environment | Address | Container |
| --- | --- | --- |
| QA | https://qa.dafkedd.be | `projectx-qa` |
| ACC | https://acc.dafkedd.be | `projectx-acc` |
| Production | https://prod.dafkedd.be | `projectx-production` |

## How it works

The server **pulls**: GitHub never needs to reach the server, so the SSH port can stay closed or limited
to a few IP addresses.

1. On a push to `release`, the pipeline (`.github/workflows/release.yml`) builds one Docker image and
   pushes it to `ghcr.io` (public; the image contains no secrets).
2. The QA, ACC and Release steps each create a GitHub deployment (task `deploy:server`) with that image,
   and wait.
3. The `projectx-agent` service on the server checks for a new deployment every 20 seconds, pulls the
   image, starts it and reports `success` or `failure` back. If the new version does not become healthy,
   the server puts the previous one back.
4. The pipeline sees the answer and then tries the environment's address. If GitHub cannot reach it (for
   example a GeoIP firewall in front of the server), that is only a warning: the server's own health check decides.

The agent uses a GitHub token that can only read and update this repo's deployments, and it only runs
deployments created by the pipeline itself (`github-actions[bot]`).

## One-time setup

### 1. DNS

At the registrar of `dafkedd.be`, create three A records pointing to the server. Leave existing records
(such as MX for mail) alone.

| Name | Type | Value |
| --- | --- | --- |
| `qa` | A | `51.75.77.10` |
| `acc` | A | `51.75.77.10` |
| `prod` | A | `51.75.77.10` |

Check (may take a while):

```bash
nslookup qa.dafkedd.be
```

Ports 80 and 443 must reach the server from outside (for Let's Encrypt and the websites).

### 2. GitHub token for the server

Go to [Fine-grained tokens → Generate new token](https://github.com/settings/personal-access-tokens/new):

- **Token name**: `projectx-server`
- **Expiration**: e.g. 1 year (set a reminder to renew it)
- **Repository access**: *Only select repositories* → `DafkeDD/ProjectX-eID`
- **Permissions → Repository permissions → Deployments**: *Read and write*

Click **Generate token** and copy it (it starts with `github_pat_`). Paste it nowhere except in step 3.

### 3. Prepare the server

Log in to the server and run the script as root (or with `sudo`). It installs Docker, sets up Caddy and
the agent, and asks for the token at the end. You can run it again later.

```bash
curl -fsSL https://raw.githubusercontent.com/DafkeDD/ProjectX-eID/developer/deploy/setup-server.sh -o setup-server.sh
bash setup-server.sh --qa qa.dafkedd.be --acc acc.dafkedd.be --prod prod.dafkedd.be --email jij@dafkedd.be
```

Let's Encrypt only uses the email address to warn you when a certificate is about to expire.

**Behind another reverse proxy?** If a proxy in front of your server handles HTTPS itself and forwards plain
HTTP to port 80 (for example Traefik or Nginx at your VPS provider), add `--tls-at-proxy`. Caddy then only
serves HTTP and requests no certificates; the certificate lives on that proxy.

### 4. Address per environment

Go to **Settings → Environments**, open `qa`, `acc` and `production` (or create them with
**New environment**) and add `DEPLOY_URL` under **Environment variables** for each:

| Environment | `DEPLOY_URL` |
| --- | --- |
| `qa` | `https://qa.dafkedd.be` |
| `acc` | `https://acc.dafkedd.be` |
| `production` | `https://prod.dafkedd.be` |

Without `DEPLOY_URL` the pipeline skips that environment with a warning. Also set **Required reviewers**
on `acc` and `production`, so the pipeline waits for your approval before those steps.

## Deploying

Release as described in the main README: PR `main → release`. The **Actions** tab shows
**Image → QA → ACC → Release**, and the "Uitrollen" step shows what the server reports back.

**Back to a previous version:** in **Actions**, open the run of that version and choose **Re-run jobs**
on the step of the environment. That creates a new deployment with that run's image.

## Looking around on the server

```bash
journalctl -u projectx-agent -f
docker ps
docker logs --tail 100 projectx-production
docker logs --tail 100 caddy
cat /opt/projectx/production/.env
```

| Path | What |
| --- | --- |
| `/opt/projectx/bin/agent` | The `projectx-agent` service: fetch deployments and roll them out |
| `/opt/projectx/bin/deploy` | Deploy one environment: `deploy <qa\|acc\|production> <image>` |
| `/opt/projectx/agent.env` | The GitHub token (readable only by `deploy`) |
| `/opt/projectx/<environment>/` | `compose.yml` and `.env` (which image runs) |
| `/opt/projectx/caddy/` | Caddy's `Caddyfile` and `compose.yml` |

**Renewing the token:** create a new token (step 2), then on the server:

```bash
rm /opt/projectx/agent.env
bash setup-server.sh --qa qa.dafkedd.be --acc acc.dafkedd.be --prod prod.dafkedd.be --email jij@dafkedd.be
```

To change a domain: run `setup-server.sh` again with the new names, and update
`installer/eid-installer.json` (the websites the eID program allows).

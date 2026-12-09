#!/usr/bin/env bash
# ProjectX: Debian-server eenmalig klaarzetten voor QA, ACC en productie (Docker + Caddy).
# Uitvoeren als root (of met sudo). Mag je opnieuw uitvoeren: uitgerolde versies en het token blijven staan.
#
#   bash setup-server.sh --qa qa.dafkedd.be --acc acc.dafkedd.be --prod prod.dafkedd.be [--email jij@voorbeeld.be] [--tls-at-proxy]
#
# --tls-at-proxy: er staat een reverse proxy vóór deze server die HTTPS (en het certificaat) zelf doet en
# gewoon HTTP naar poort 80 doorstuurt. Caddy doet dan alleen HTTP en vraagt geen certificaten aan.
#
# Hoe uitrollen werkt: de server haalt zelf op (pull). GitHub hoeft niet bij de server te kunnen, dus geen
# open SSH-poort nodig. De release-pipeline maakt per omgeving een "deployment" aan op GitHub; de dienst
# projectx-agent op de server ziet die, haalt het image van ghcr.io, start het en meldt het resultaat terug.
#
# Wat het script doet:
#   1. Docker Engine + Compose, curl en jq installeren
#   2. gebruiker "deploy" (geen wachtwoord, geen SSH) die de containers beheert
#   3. /opt/projectx/{caddy,qa,acc,production} met een compose-bestand per omgeving
#   4. Caddy starten: HTTPS-certificaten van Let's Encrypt, één subdomein per omgeving
#   5. de dienst projectx-agent, met een GitHub-token dat alleen deployments mag lezen en bijwerken
set -euo pipefail

REPO="DafkeDD/ProjectX-eID" QA="" ACC="" PROD="" EMAIL="" SCHEME=""
while [ $# -gt 0 ]; do
  case "$1" in
    --repo) REPO="$2"; shift 2 ;;
    --qa) QA="$2"; shift 2 ;;
    --acc) ACC="$2"; shift 2 ;;
    --prod) PROD="$2"; shift 2 ;;
    --email) EMAIL="$2"; shift 2 ;;
    --tls-at-proxy) SCHEME="http://"; shift ;; # een proxy vóór de server doet HTTPS en stuurt HTTP naar poort 80
    --host|--ssh-port) shift 2 ;; # van de vorige versie (uitrollen via SSH), niet meer nodig
    *) echo "Onbekende optie: $1" >&2; exit 2 ;;
  esac
done
[ "$(id -u)" = 0 ] || { echo "Voer dit uit als root of met sudo." >&2; exit 1; }
[ -n "$QA" ] && [ -n "$ACC" ] && [ -n "$PROD" ] || {
  echo "Gebruik: bash setup-server.sh --qa <domein> --acc <domein> --prod <domein> [--email <adres>]" >&2
  exit 2
}
for d in "$QA" "$ACC" "$PROD"; do
  [[ "$d" =~ ^[a-z0-9.-]+$ ]] || { echo "Ongeldig domein: $d" >&2; exit 2; }
done
[[ "$REPO" =~ ^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$ ]] || { echo "Ongeldige repo: $REPO" >&2; exit 2; }
. /etc/os-release
[ "${ID:-}" = debian ] || { echo "Dit script is voor Debian (gevonden: ${ID:-onbekend})." >&2; exit 1; }

say() { printf '\n\033[1m==> %s\033[0m\n' "$*"; }
BASE=/opt/projectx

say "1/5 Docker, curl en jq installeren"
apt-get update -q
apt-get install -y -q ca-certificates curl jq
if ! command -v docker >/dev/null || ! docker compose version >/dev/null 2>&1; then
  install -m 0755 -d /etc/apt/keyrings
  curl -fsSL https://download.docker.com/linux/debian/gpg -o /etc/apt/keyrings/docker.asc
  chmod a+r /etc/apt/keyrings/docker.asc
  echo "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/docker.asc] https://download.docker.com/linux/debian ${VERSION_CODENAME} stable" \
    > /etc/apt/sources.list.d/docker.list
  apt-get update -q
  apt-get install -y -q docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin
fi
systemctl enable --now docker >/dev/null
docker --version

say "2/5 Gebruiker deploy"
id deploy >/dev/null 2>&1 || useradd --create-home --shell /usr/sbin/nologin deploy
passwd -l deploy >/dev/null
usermod -aG docker deploy
# Opruimen van de vorige versie (uitrollen via SSH): deploy hoeft niet meer in te loggen.
rm -f /home/deploy/.ssh/authorized_keys "$BASE/github-deploy-key" "$BASE/github-deploy-key.pub"
install -d -m 755 "$BASE" "$BASE/bin"

cat > "$BASE/bin/deploy" <<'DEPLOY'
#!/usr/bin/env bash
# deploy <qa|acc|production> <image>: image ophalen, starten, wachten tot het gezond is, anders terug.
set -euo pipefail
environment="${1:-}" image="${2:-}"
case "$environment" in qa|acc|production) ;; *) echo "Gebruik: deploy <qa|acc|production> <image>" >&2; exit 2 ;; esac
[[ "$image" =~ ^ghcr\.io/[a-z0-9._/-]+(:[A-Za-z0-9._-]+)?(@sha256:[a-f0-9]{64})?$ ]] || { echo "Ongeldig image: $image" >&2; exit 2; }

cd "/opt/projectx/$environment"
previous=$(sed -n 's/^IMAGE=//p' .env 2>/dev/null || true)
docker pull -q "$image" >/dev/null

up() { printf 'IMAGE=%s\nENVIRONMENT=%s\n' "$1" "$environment" > .env; docker compose -p "projectx-$environment" up -d --remove-orphans --quiet-pull 2>&1; }
healthy() {
  for _ in $(seq 1 45); do
    [ "$(docker inspect -f '{{.State.Health.Status}}' "projectx-$environment" 2>/dev/null)" = healthy ] && return 0
    sleep 2
  done
  return 1
}

echo "Uitrollen naar $environment: $image"
up "$image"
if healthy; then
  echo "OK: $environment draait $image"
  docker image prune -af --filter "until=336h" >/dev/null 2>&1 || true
  exit 0
fi
docker logs --tail 30 "projectx-$environment" 2>&1 || true
if [ -n "$previous" ] && [ "$previous" != "$image" ]; then
  echo "Niet gezond: terug naar de vorige versie"
  up "$previous" || true
fi
echo "Mislukt: $environment werd niet gezond"
exit 1
DEPLOY

cat > "$BASE/bin/agent" <<'AGENT'
#!/usr/bin/env bash
# projectx-agent: kijkt elke 20 seconden of GitHub een nieuwe deployment heeft voor qa, acc of production
# (task "deploy:server", aangemaakt door de release-pipeline), rolt die uit en meldt het resultaat terug.
set -uo pipefail
. "${AGENT_ENV:-/opt/projectx/agent.env}" # GITHUB_TOKEN en REPO
API="${GITHUB_API:-https://api.github.com}/repos/$REPO"
api() {
  curl -fsS --max-time 30 -H "Authorization: Bearer $GITHUB_TOKEN" -H "Accept: application/vnd.github+json" \
    -H "X-GitHub-Api-Version: 2022-11-28" "$@"
}
status() { # id state beschrijving url
  api -X POST "$API/deployments/$1/statuses" \
    -d "$(jq -nc --arg s "$2" --arg d "${3:0:140}" --arg u "$4" '{state: $s, description: $d, environment_url: $u}')" >/dev/null
}
check() {
  local env=$1 list id creator image url statuses out
  list=$(api "$API/deployments?environment=$env&task=deploy:server&per_page=1") || return 0
  id=$(jq -r '.[0].id // empty' <<<"$list")
  [ -n "$id" ] || return 0
  statuses=$(api "$API/deployments/$id/statuses?per_page=1") || return 0
  [ "$(jq length <<<"$statuses")" = 0 ] || return 0 # al behandeld
  creator=$(jq -r '.[0].creator.login' <<<"$list")
  image=$(jq -r '.[0].payload.image // empty' <<<"$list")
  url=$(jq -r '.[0].payload.url // empty' <<<"$list")
  if [ "$creator" != "github-actions[bot]" ]; then
    status "$id" failure "Geweigerd: niet aangemaakt door de release-pipeline" "$url"
    return 0
  fi
  echo "[$env] deployment $id: $image"
  status "$id" in_progress "Server haalt de nieuwe versie op" "$url"
  if out=$("${DEPLOY_BIN:-/opt/projectx/bin/deploy}" "$env" "$image" 2>&1); then
    echo "$out"; status "$id" success "Draait op de server" "$url"
  else
    echo "$out"; status "$id" failure "$(tail -n 1 <<<"$out")" "$url"
  fi
}
echo "projectx-agent gestart voor $REPO"
while true; do
  for env in qa acc production; do check "$env"; done
  sleep 20
done
AGENT
chmod 755 "$BASE/bin/deploy" "$BASE/bin/agent"

say "3/5 Omgevingen qa, acc, production"
docker network inspect web >/dev/null 2>&1 || docker network create web >/dev/null
for env in qa acc production; do
  install -d -m 755 -o deploy -g deploy "$BASE/$env"
  cat > "$BASE/$env/compose.yml" <<'COMPOSE'
# Beheerd door setup-server.sh. De versie (IMAGE) staat in .env en wordt gezet door /opt/projectx/bin/deploy.
services:
  app:
    image: ${IMAGE:?geen IMAGE in .env}
    container_name: projectx-${ENVIRONMENT}
    restart: unless-stopped
    networks: [web]
    security_opt: ["no-new-privileges:true"]
    cap_drop: [ALL]
    mem_limit: 512m
    logging:
      driver: json-file
      options: { max-size: "10m", max-file: "3" }
networks:
  web:
    external: true
COMPOSE
  chown deploy:deploy "$BASE/$env/compose.yml"
  [ ! -f "$BASE/$env/.env" ] || chown deploy:deploy "$BASE/$env/.env"
done

say "4/5 Caddy (HTTPS)"
install -d -m 755 "$BASE/caddy"
{
  echo "# Beheerd door setup-server.sh: opnieuw uitvoeren overschrijft dit bestand."
  if [ -n "$EMAIL" ]; then printf '{\n\temail %s\n}\n\n' "$EMAIL"; fi
  printf '(common) {\n\tencode zstd gzip\n\theader {\n\t\tStrict-Transport-Security "max-age=31536000"\n\t\tX-Content-Type-Options nosniff\n\t\tReferrer-Policy strict-origin-when-cross-origin\n\t\t-Server\n\t}\n}\n\n'
  printf '%s%s {\n\timport common\n\theader X-Robots-Tag "noindex, nofollow"\n\treverse_proxy projectx-qa:3000\n}\n\n' "$SCHEME" "$QA"
  printf '%s%s {\n\timport common\n\theader X-Robots-Tag "noindex, nofollow"\n\treverse_proxy projectx-acc:3000\n}\n\n' "$SCHEME" "$ACC"
  printf '%s%s {\n\timport common\n\treverse_proxy projectx-production:3000\n}\n' "$SCHEME" "$PROD"
} > "$BASE/caddy/Caddyfile"
cat > "$BASE/caddy/compose.yml" <<'COMPOSE'
services:
  caddy:
    image: caddy:2
    container_name: caddy
    restart: unless-stopped
    ports: ["80:80", "443:443", "443:443/udp"]
    volumes:
      - ./Caddyfile:/etc/caddy/Caddyfile:ro
      - data:/data
      - config:/config
    networks: [web]
networks:
  web:
    external: true
volumes:
  data:
  config:
COMPOSE
docker compose -f "$BASE/caddy/compose.yml" -p caddy up -d
docker exec caddy caddy reload --config /etc/caddy/Caddyfile >/dev/null 2>&1 || true

say "5/5 Dienst projectx-agent"
ENVFILE="$BASE/agent.env"
if [ ! -s "$ENVFILE" ]; then
  echo "Plak het GitHub-token (fine-grained, alleen $REPO, Deployments: Read and write)."
  echo "Je ziet niets terwijl je plakt; druk daarna op Enter."
  read -rs TOKEN </dev/tty
  echo
  [ -n "$TOKEN" ] || { echo "Geen token ingevoerd." >&2; exit 1; }
  code=$(curl -s -o /dev/null -w '%{http_code}' -H "Authorization: Bearer $TOKEN" "https://api.github.com/repos/$REPO/deployments?per_page=1")
  [ "$code" = 200 ] || { echo "GitHub weigert dit token voor $REPO (HTTP $code)." >&2; exit 1; }
  ( umask 077; printf 'GITHUB_TOKEN=%s\nREPO=%s\n' "$TOKEN" "$REPO" > "$ENVFILE" )
  unset TOKEN
else
  sed -i "s#^REPO=.*#REPO=$REPO#" "$ENVFILE"
fi
chown deploy:deploy "$ENVFILE"
chmod 600 "$ENVFILE"
cat > /etc/systemd/system/projectx-agent.service <<UNIT
[Unit]
Description=ProjectX: nieuwe versies van GitHub ophalen en uitrollen
After=docker.service network-online.target
Wants=network-online.target
Requires=docker.service

[Service]
User=deploy
Group=docker
Environment=HOME=/tmp DOCKER_CONFIG=/tmp/docker
ExecStart=$BASE/bin/agent
Restart=always
RestartSec=10
NoNewPrivileges=true
ProtectSystem=strict
ReadWritePaths=$BASE/qa $BASE/acc $BASE/production
ProtectHome=true
PrivateTmp=true

[Install]
WantedBy=multi-user.target
UNIT
systemctl daemon-reload
systemctl enable projectx-agent >/dev/null
systemctl restart projectx-agent
sleep 2
systemctl --no-pager --lines=3 status projectx-agent || true

say "Klaar"
echo "Caddy en projectx-agent draaien. Een release op GitHub rolt nu vanzelf uit naar $QA, $ACC en $PROD."
echo "Meekijken: journalctl -u projectx-agent -f"

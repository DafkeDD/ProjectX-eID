#!/usr/bin/env bash
# ProjectX: Debian-server eenmalig klaarzetten voor QA, ACC en productie (Docker + Caddy).
# Uitvoeren als root (of met sudo). Mag je opnieuw uitvoeren: bestaande sleutels en uitgerolde versies blijven staan.
#
#   sudo bash setup-server.sh --host 51.75.77.10 --ssh-port 22822 \
#     --qa qa.dafkedd.be --acc acc.dafkedd.be --prod prod.dafkedd.be [--email jij@voorbeeld.be]
#
# Wat het doet:
#   1. Docker Engine + Compose installeren (officiële Docker-repository voor Debian)
#   2. gebruiker "deploy" aanmaken: GitHub Actions logt hiermee in en mag alléén /opt/projectx/bin/deploy uitvoeren
#   3. /opt/projectx/{caddy,qa,acc,production} met een compose-bestand per omgeving
#   4. Caddy starten: HTTPS-certificaten van Let's Encrypt, één subdomein per omgeving
#   5. de waarden tonen die je in GitHub zet (sleutel, known_hosts)
set -euo pipefail

HOST="" SSH_PORT="22" QA="" ACC="" PROD="" EMAIL=""
while [ $# -gt 0 ]; do
  case "$1" in
    --host) HOST="$2"; shift 2 ;;
    --ssh-port) SSH_PORT="$2"; shift 2 ;;
    --qa) QA="$2"; shift 2 ;;
    --acc) ACC="$2"; shift 2 ;;
    --prod) PROD="$2"; shift 2 ;;
    --email) EMAIL="$2"; shift 2 ;;
    *) echo "Onbekende optie: $1" >&2; exit 2 ;;
  esac
done
[ "$(id -u)" = 0 ] || { echo "Voer dit uit als root of met sudo." >&2; exit 1; }
[ -n "$HOST" ] && [ -n "$QA" ] && [ -n "$ACC" ] && [ -n "$PROD" ] || {
  echo "Gebruik: bash setup-server.sh --host <ip> --ssh-port <poort> --qa <domein> --acc <domein> --prod <domein> [--email <adres>]" >&2
  exit 2
}
for d in "$QA" "$ACC" "$PROD"; do
  [[ "$d" =~ ^[a-z0-9.-]+$ ]] || { echo "Ongeldig domein: $d" >&2; exit 2; }
done
[[ "$SSH_PORT" =~ ^[0-9]+$ ]] || { echo "Ongeldige poort: $SSH_PORT" >&2; exit 2; }
. /etc/os-release
[ "${ID:-}" = debian ] || { echo "Dit script is voor Debian (gevonden: ${ID:-onbekend})." >&2; exit 1; }

say() { printf '\n\033[1m==> %s\033[0m\n' "$*"; }
BASE=/opt/projectx

say "1/5 Docker installeren"
if ! command -v docker >/dev/null || ! docker compose version >/dev/null 2>&1; then
  apt-get update -q
  apt-get install -y -q ca-certificates curl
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
id deploy >/dev/null 2>&1 || useradd --create-home --shell /bin/bash deploy
passwd -l deploy >/dev/null # geen wachtwoord: alleen met de sleutel
usermod -aG docker deploy
install -d -m 700 -o deploy -g deploy /home/deploy/.ssh
KEY="$BASE/github-deploy-key"
AUTH=/home/deploy/.ssh/authorized_keys
install -d -m 755 "$BASE" "$BASE/bin"
# Eén sleutel voor GitHub Actions. Bestaat hij al, dan blijft hij (anders klopt het secret in GitHub niet meer).
# Nieuwe sleutel nodig? rm /home/deploy/.ssh/authorized_keys en voer dit script opnieuw uit.
if [ ! -s "$AUTH" ]; then
  rm -f "$KEY" "$KEY.pub"
  ssh-keygen -q -t ed25519 -N "" -C "github-actions@projectx" -f "$KEY"
  # De sleutel mag niets anders dan het deploy-script starten: geen shell, geen tunnels.
  echo "restrict,command=\"$BASE/bin/deploy\" $(cat "$KEY.pub")" > "$AUTH"
  chown deploy:deploy "$AUTH"
  chmod 600 "$AUTH" "$KEY"
fi

cat > "$BASE/bin/deploy" <<'DEPLOY'
#!/usr/bin/env bash
# Aangeroepen door GitHub Actions via SSH: "deploy <omgeving> <image>", registry-token op stdin.
set -euo pipefail
read -r cmd environment image extra <<<"${SSH_ORIGINAL_COMMAND:-}" || true
[ "${cmd:-}" = deploy ] && [ -z "${extra:-}" ] || { echo "Alleen: deploy <qa|acc|production> <image>" >&2; exit 2; }
case "$environment" in qa|acc|production) ;; *) echo "Onbekende omgeving: $environment" >&2; exit 2 ;; esac
[[ "$image" =~ ^ghcr\.io/[a-z0-9._/-]+(:[A-Za-z0-9._-]+)?(@sha256:[a-f0-9]{64})?$ ]] || { echo "Ongeldig image: $image" >&2; exit 2; }

dir=/opt/projectx/$environment
cd "$dir"
previous=$(sed -n 's/^IMAGE=//p' .env 2>/dev/null || true)

# Inloggen bij ghcr.io met het kortlevende GitHub-token, in een tijdelijke map: niets blijft bewaard.
export DOCKER_CONFIG; DOCKER_CONFIG=$(mktemp -d)
trap 'rm -rf "$DOCKER_CONFIG"' EXIT
token=$(head -c 4096)
if [ -n "$token" ]; then
  printf '%s' "$token" | docker login ghcr.io -u github-actions --password-stdin >/dev/null
fi
docker pull -q "$image"

up() { printf 'IMAGE=%s\nENVIRONMENT=%s\n' "$1" "$environment" > .env; docker compose -p "projectx-$environment" up -d --remove-orphans; }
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
  docker image prune -af --filter "until=336h" >/dev/null || true
  exit 0
fi
docker logs --tail 50 "projectx-$environment" >&2 || true
if [ -n "$previous" ] && [ "$previous" != "$image" ]; then
  echo "Niet gezond: terug naar $previous" >&2
  up "$previous" || true
fi
exit 1
DEPLOY
chmod 755 "$BASE/bin/deploy"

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
done

say "4/5 Caddy (HTTPS)"
install -d -m 755 "$BASE/caddy"
{
  echo "# Beheerd door setup-server.sh: opnieuw uitvoeren overschrijft dit bestand."
  if [ -n "$EMAIL" ]; then printf '{\n\temail %s\n}\n\n' "$EMAIL"; fi
  printf '(common) {\n\tencode zstd gzip\n\theader {\n\t\tStrict-Transport-Security "max-age=31536000"\n\t\tX-Content-Type-Options nosniff\n\t\tReferrer-Policy strict-origin-when-cross-origin\n\t\t-Server\n\t}\n}\n\n'
  printf '%s {\n\timport common\n\theader X-Robots-Tag "noindex, nofollow"\n\treverse_proxy projectx-qa:3000\n}\n\n' "$QA"
  printf '%s {\n\timport common\n\theader X-Robots-Tag "noindex, nofollow"\n\treverse_proxy projectx-acc:3000\n}\n\n' "$ACC"
  printf '%s {\n\timport common\n\treverse_proxy projectx-production:3000\n}\n' "$PROD"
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

say "5/5 Klaar. Zet deze waarden in GitHub (Settings → Secrets and variables → Actions → New repository secret)"
echo
echo "DEPLOY_HOST        = $HOST"
echo "DEPLOY_PORT        = $SSH_PORT"
echo "DEPLOY_USER        = deploy"
echo
echo "DEPLOY_KNOWN_HOSTS = (alle regels hieronder)"
for f in /etc/ssh/ssh_host_*_key.pub; do
  if [ "$SSH_PORT" = 22 ]; then printf '%s %s\n' "$HOST" "$(cut -d' ' -f1,2 "$f")"; else printf '[%s]:%s %s\n' "$HOST" "$SSH_PORT" "$(cut -d' ' -f1,2 "$f")"; fi
done
echo
if [ -f "$KEY" ]; then
  echo "DEPLOY_SSH_KEY     = (alles hieronder, ook de regels BEGIN en END)"
  cat "$KEY"
  echo
  echo "Staat DEPLOY_SSH_KEY in GitHub? Gooi dan deze kopie weg: rm $KEY"
else
  echo "DEPLOY_SSH_KEY     = staat al in GitHub (de kopie op de server is weggegooid)."
fi

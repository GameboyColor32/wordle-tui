# Deploy Quackword on the Quack Labs VPS

Build the release on a workstation. The VPS only needs Docker Engine, Docker Compose, the release archive and the existing shared Caddy stack. One image runs as two services with separate writable data volumes.

```text
HTTPS   → shared Caddy on 443 → edge → wordle-web:8080
SSH     → dedicated TCP 2222  → isolated terminal network → ssh:2222

web     → web-data/players.sqlite3     ↘
                                         puzzles/  (shared daily selection)
ssh     → ssh-data/players.sqlite3     ↗
        → ssh-data/ssh_host_ed25519_key
```

This follows the conventions in the sibling `../../vps-infra` project. The app supplies [a site snippet](../deploy/wordle.caddy). The infrastructure owner controls the live Caddy configuration. Nothing in this repo deploys automatically.

## 1. Prepare the host

- Check `uname -m` on the VPS. Use `amd64` for `x86_64` or `arm64` for `aarch64`.
- Check `docker compose version`, `docker network inspect edge`, and the shared Caddy stack under `/srv/vps-infra/caddy`.
- Reserve a free game port. The examples use TCP 2222. Keep the host's administrative SSH port separate. Check for conflicts with the optional SSH box example in `vps-infra`.
- Use DNS that reaches the host for both HTTPS and SSH. The default name is `wordle.quacklabs.io`. Set a different name in both `WORDLE_DOMAIN` and the Caddy snippet if needed.
- Have the administrator provision a locked application account named `wordle` and give it ownership of `/srv/wordle`. On a new host the sibling bootstrap script accepts `APP_USERS="sody anytui platformer wordle"`. Preserve any other existing application accounts. The default list omits `wordle`.

Use a trusted account for Docker commands. Membership in the [Docker group gives root-level access](https://docs.docker.com/engine/install/linux-postinstall/). Never give the game or its players that membership. The application container runs as UID and GID 10001.

## 2. Package an approved commit

Run on the build machine, from the repository root. Check the commit before packaging. The script uses `git archive HEAD`, so uncommitted changes stay out of the release.

```sh
git rev-parse HEAD
scripts/package.sh amd64
```

Replace `amd64` with `arm64` for an ARM VPS. The [package script](../scripts/package.sh) loads a single-platform image into local Docker and saves it with [docker image save](https://docs.docker.com/reference/cli/docker/image/save/). It writes two files under `target/releases/`. The archive contains `image.tar`, a pinned image name in `release.env`, the full commit in `REVISION`, the production Compose files, a Caddy snippet and an example environment. It contains no persistent game data.

Copy the matching `.tar.gz` and `.sha256` files into `/srv/wordle/releases/` over your trusted administrative channel. Compare the digest with the value from the build machine. A checksum distributed with an archive alone cannot authenticate its source.

## 3. Start the application privately

Run as the application operator on the VPS. Substitute the archive basename printed by the package script, without its `.tar.gz` extension.

```sh
cd /srv/wordle/releases
name=quackword-REPLACE_WITH_REVISION-linux-amd64
sha256sum -c "$name.sha256"
tar -xzf "$name.tar.gz"
cd "$name"
cat REVISION release.env
docker image load -i image.tar

# First installation only. Preserve this file across upgrades.
test -e /srv/wordle/.env || install -m 0600 .env.example /srv/wordle/.env
```

Review `/srv/wordle/.env` before starting. Use the same Compose project name, `quackword`, for each release so that upgrades reuse the volumes. Run the following in the extracted release directory. The function always uses the release files in the current directory.

```sh
unset WORDLE_IMAGE COMPOSE_PROJECT_NAME
quackword_compose() {
  docker compose -p quackword -f docker-compose.prod.yml \
    --env-file /srv/wordle/.env --env-file release.env "$@"
}
quackword_compose config --quiet
quackword_compose config --images
quackword_compose up -d --no-build --wait --wait-timeout 60
quackword_compose ps
quackword_compose exec -T ssh /wordle-play host-key | ssh-keygen -lf -
```

Both services should be healthy. `web` has no published port. SSH starts on `127.0.0.1:2222`. Save the SHA256 public host fingerprint and publish it to players through a trusted channel. Keep the private key in `ssh-data`.

### Configuration

| Variable | Default | Effect |
| --- | --- | --- |
| `WORDLE_DOMAIN` | `wordle.quacklabs.io` | Lowercase hostname without scheme or path. The production web origin uses HTTPS. |
| `WORDLE_EDGE_NETWORK` | `edge` | External Docker network shared with Caddy |
| `WORDLE_SSH_BIND` | `127.0.0.1` | Host address for the dedicated game listener |
| `WORDLE_SSH_PORT` | `2222` | Public TCP port and port in the browser's copyable SSH command |
| `WORDLE_MAX_SESSIONS` | `24` | Global SSH concurrency limit. Four connections per source IP are allowed. |
| `WORDLE_OFFLINE` | `0` | Set to `1` on both services to avoid upstream puzzle requests. An existing selection stays fixed. |
| `WORDLE_IMAGE` | Release-specific | Supplied by `release.env` for packaged installs. Source builds default to `quackword:local`. |
| `WORDLE_WEB_PORT` | `8080` | Development loopback port only |
| `CARGO_BUILD_JOBS` | 2 on workstation, 1 for production Compose builds | Compilation parallelism only |

The [shared runtime](../deploy/runtime.yml) limits each service to 64 MiB with no additional swap allowance, half a CPU, 32 tasks and 256 open files. The two memory limits total 128 MiB. Leave headroom for the OS, Caddy, Docker and other applications. Verify the [host's support for resource limits](https://docs.docker.com/engine/containers/resource_constraints/) and check `docker stats --no-stream` after installation. Compilation needs more memory than the running services.

## 4. Enable HTTPS and SSH

Once DNS is ready, have the infrastructure owner review the snippet in the extracted release. Install it as `/srv/vps-infra/caddy/conf.d/wordle.caddy` with ownership `infra:infra`. The filename must end in `.caddy` to match the import in the shared Caddyfile. Do not mount the infrastructure repo into the game.

From `/srv/vps-infra/caddy`, as the infrastructure operator, [validate and reload Caddy](https://caddyserver.com/docs/command-line/) and verify the site.

```sh
docker compose exec -T caddy caddy validate --config /etc/caddy/Caddyfile
docker compose exec -T caddy caddy reload --config /etc/caddy/Caddyfile
curl --fail --silent --show-error https://wordle.quacklabs.io/healthz
```

Caddy owns the public HTTP and HTTPS ports. The [reverse proxy](https://caddyserver.com/docs/caddyfile/directives/reverse_proxy) must preserve the original host and origin. Open the site and verify that the board loads. A 421 response usually means the host differs from `WORDLE_DOMAIN`.

For public SSH, first check provider and host firewall rules for the chosen TCP port. [Docker's port publishing interacts with firewall rules](https://docs.docker.com/engine/network/packet-filtering-firewalls/). A UFW rule alone may give a misleading view of exposure. The sibling bootstrap configures web ports and leaves this step to the operator.

Set `WORDLE_SSH_BIND` in `/srv/wordle/.env` to the intended VPS IPv4 address, or `0.0.0.0` to accept connections on all IPv4 interfaces. From the extracted release directory, rerun `quackword_compose up -d --no-build --wait`. From another machine, connect with your player key and compare the fingerprint saved in step 3.

```sh
ssh -p 2222 play@wordle.quacklabs.io
```

Play one turn, reconnect with the same key, and confirm the board resumes. Public key authentication is open registration for the game. Use a provider firewall or private interface if access should be limited to a group.

## 5. Operate, back up and roll back

`quackword_compose logs --tail 100` shows startup errors and the SSH fingerprint. `check-web` and `check-ssh` check the listener and read the local SQLite schema. They never fetch a puzzle. A healthy service can still be offline upstream. Check a real game when investigating puzzle selection or storage issues.

The default production project uses these [Docker volumes](https://docs.docker.com/engine/storage/volumes/).

| Volume | Preserve |
| --- | --- |
| `quackword_ssh-data` | Player database and the permanent Ed25519 host key |
| `quackword_web-data` | Browser player database |
| `quackword_puzzles` | Shared per-day selections and the cache lock |

**Never run `down -v` on production or the shared Caddy stack.** Back up all three volumes together. Keep backups encrypted and access-restricted. The puzzle cache includes answers and the SSH volume contains private key material.

Take a consistent cold backup from the release directory using [Docker's archive mode](https://docs.docker.com/reference/cli/docker/container/cp/). This disconnects active games. Accepted moves are already saved. Point `WORDLE_BACKUP_ROOT` at a restricted, encrypted backup location outside the application tree.

```sh
(
  set -eu
  umask 077
  test -d "$WORDLE_BACKUP_ROOT"
  backup=$(mktemp -d "$WORDLE_BACKUP_ROOT/quackword.XXXXXXXX")
  quackword_compose stop
  trap 'quackword_compose up -d --no-build --wait' EXIT
  web_id=$(quackword_compose ps --all --quiet web)
  ssh_id=$(quackword_compose ps --all --quiet ssh)
  test -n "$web_id"
  test -n "$ssh_id"
  docker cp --archive "$web_id:/data/." - > "$backup/web-data.tar"
  docker cp --archive "$ssh_id:/data/." - > "$backup/ssh-data.tar"
  docker cp --archive "$web_id:/puzzles/." - > "$backup/puzzles.tar"
  cp REVISION "$backup/"
  (
    cd "$backup"
    for file in *.tar; do tar -tf "$file" > /dev/null; done
    sha256sum REVISION *.tar > SHA256SUMS
  )
  printf '%s\n' "$backup"
)
```

Restore only from trusted archives on a clean replacement host. Install the matching release and the operator environment and define `quackword_compose` as in step 3. Leave the containers unstarted. Set `WORDLE_BACKUP` to the backup directory. The following commands refuse to overwrite existing production volumes.

```sh
(
  set -eu
  (cd "$WORDLE_BACKUP" && sha256sum -c SHA256SUMS)
  cmp REVISION "$WORDLE_BACKUP/REVISION"
  for volume in web-data ssh-data puzzles; do
    if docker volume inspect "quackword_$volume" > /dev/null 2>&1; then
      echo "Refusing to overwrite quackword_$volume" >&2
      exit 1
    fi
  done
  quackword_compose create --no-build
  web_id=$(quackword_compose ps --all --quiet web)
  ssh_id=$(quackword_compose ps --all --quiet ssh)
  docker cp --archive - "$web_id:/data/" < "$WORDLE_BACKUP/web-data.tar"
  docker cp --archive - "$ssh_id:/data/" < "$WORDLE_BACKUP/ssh-data.tar"
  docker cp --archive - "$web_id:/puzzles/" < "$WORDLE_BACKUP/puzzles.tar"
  quackword_compose up -d --no-build --wait
  quackword_compose exec -T ssh /wordle-play host-key | ssh-keygen -lf -
)
```

Compare the public host fingerprint to the saved value and test a saved game from each service. Keep the operator environment and previous release separately.

To upgrade, take a backup, unpack the new archive into its own release directory and repeat step 3. To roll back a compatible release, return to its directory and rerun `quackword_compose up -d --no-build --wait`. If a future release changes the data format, follow its migration notes and restore the matching backup before downgrading. Keep the shared Caddy stack running throughout.

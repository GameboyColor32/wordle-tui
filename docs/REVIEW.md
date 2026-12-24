# Code and security review

Reviewed 24 December 2026. Scope covers the six Rust crates, build scripts, word lists, browser assets, HTTP and SSH entry points, SQLite persistence, container packaging, tests, CI and the integration contract with `vps-infra`. The review combines source inspection, local integration tests and dependency scans. It covers the application branch and its packaged images. The live VPS, DNS, production firewall, other applications and public certificate issuance were outside the test environment.

**Assessment.** No unresolved critical or high-severity issue was identified in the reviewed application under the deployment assumptions below. The largest remaining risks are public resource exhaustion, trust in the shared Docker host, and losing persistent volumes. The [deployment checklist](DEPLOY.md) addresses those risks. This is a point-in-time implementation review. No independent certification was performed.

## Scope and trust boundaries

- Anyone with a supported signing key can play over SSH. Browser identities are anonymous bearer cookies. Neither grants operating-system access. There are no administrative API endpoints.
- The operator controls the image, environment, clock, Caddy configuration, named volumes and other containers on the shared `edge` network. The public HTTP connection ends at Caddy. Plain HTTP between Caddy and the web process remains inside the trusted network.
- The upstream daily service is optional. Its response is untrusted. Only the server requests a dated puzzle. It sends no player credentials, guesses or progress to that service.
- Web and SSH share only the puzzle cache. A compromise of one service could affect the shared puzzle selection. The web container has no mount containing the SSH host key or SSH player database.
- The game is for personal streaks. A fresh cookie or signing key creates a separate player, so scores cannot establish a unique human identity.

## Code review

- **Game rules.** A checked five-byte word makes the letter-count indexing safe. Guess validation precedes mutation, and the win check runs before the last-turn loss check. Public snapshots keep the solution out of the rendering layer during play.
- **Rendering.** Native and browser clients share the same input state machine, animation clock and Ratatui widgets. A compact cell buffer feeds the browser's semantic buttons and grid. The browser builds a small JSON view for each changed frame. This costs local CPU during an animation and sends no frames over the network. The SSH renderer retains two bounded buffers and writes only changed cells.
- **Persistence.** One SQLite connection per service serializes short transactions. Database work runs on a blocking worker, leaving the async listener free. Replaying a board costs at most six dictionary lookups for its guesses. This design fits a single modest VPS. A multi-host deployment would need shared coordination for both the puzzle and player state.
- **Maintenance.** The protocol has two small contracts, the submission and the visible snapshot. Rebuild the WebAssembly package with the server when either changes. The stored JSON profile currently has no schema version. Add a migration and recovery test before introducing incompatible fields.

## Risks addressed

The impact column describes the potential consequence if the corresponding control were absent.

| Risk | Impact | Implemented control and evidence |
| --- | --- | --- |
| SSH requests reaching a host shell or using an unverified identity | High | [Handler](../crates/wordle-play/src/ssh/handler.rs) accepts proof of key possession and one PTY-backed game channel. Commands, subsystems, environment and X11 requests fail. Agent, TCP and Unix socket forwarding use the rejecting russh defaults. [OpenSSH tests](../tests/ssh.py) verify rejection of unauthenticated access, command execution, SFTP and non-PTY shell requests. |
| Cross-player access, answer exposure or client-supplied scores | High | [Game](../crates/wordle-core/src/game.rs) keeps its solution out of serializable state. [The service](../crates/wordle-play/src/service.rs) reconstructs each game from saved guesses, checks the word server-side and commits its own result. Strict requests accept only date, row and word. The client sees the answer on a loss. [API tests](../crates/wordle-play/src/web/tests.rs) check separate players and reject extra fields. |
| Excessive container access or exposure | High | [Runtime](../deploy/runtime.yml) drops all capabilities, disables privilege escalation, sets a read-only root filesystem and limits resources. The [production topology](../docker-compose.prod.yml) publishes no HTTP port and starts SSH on loopback. [Integration tests](../tests/containers.py) inspect the actual containers, including user, mounts and limits. |
| Cross-origin submissions, script injection and accidental caching | High | [Origin and cookie checks](../crates/wordle-play/src/web/site.rs) require the configured host, exact origin on writes, a custom header and a single well-formed credential. Cross-site requests are refused and no CORS allowlist is configured. The [HTTP service](../crates/wordle-play/src/web/mod.rs) applies CSP, framing restrictions, HSTS on HTTPS and `no-store` for game responses. The [DOM adapter](../web/app.js) writes text with `textContent`. |
| Unbounded sessions, queued frames and input | Medium | [Admission](../crates/wordle-play/src/limit.rs) limits connections and per-IP occupancy, bounds the peer table and releases permits on drop. [SSH rendering](../crates/wordle-play/src/ssh/terminal.rs) caps the viewport, bounds input rates and sends differences only. [HTTP](../crates/wordle-play/src/web/mod.rs) bounds headers, submission length, concurrent connections, lifetime and operation rates. |
| Replayed turns, lost responses and simultaneous tabs | Medium | The server checks the UTC date and row inside the same immediate SQLite transaction as the move and stats update. Replayed submissions receive the current board. [Browser tests](../tests/browser/game.spec.js) exercise lost responses and two tabs submitting the same row. |
| Different answers across processes after a restart | Medium | [Daily selection](../crates/wordle-daily/src/lib.rs) uses a bounded exclusive file lock, validates the requested date and dictionary entry, and atomically publishes a synced record. An accepted offline selection also stays fixed until the next UTC day. |
| Host-key rotation after a restart or damaged file | Medium | [Key storage](../crates/wordle-play/src/ssh/host.rs) publishes a new Ed25519 key without overwriting an existing key. It refuses symlinks, invalid files and group or world access. Tests reconnect against a pinned public key after recreating the services. |
| Terminal state left broken, missing input and disabled color feedback | Medium | The [shared listener](../crates/wordle-play/src/listener.rs) drains on SIGTERM. The console sends cursor restoration, exit status, EOF and channel close. [Terminal tests](../tests/terminal.py) check cell backgrounds, resizing and restoration. Local monochrome sessions enable symbols. Fast typing after a submitted row completes its reveal. |
| Repeated letters, incomplete games and missed days | Correctness | [Scoring](../crates/wordle-core/src/word.rs) allocates exact matches first and counts remaining copies. [Statistics](../crates/wordle-core/src/stats.rs) update on completion. Tests cover every letter-equality pattern, final-row wins and losses, duplicate retries, restarted sessions and broken streaks. |

## Storage and privacy

[SQLite](../crates/wordle-play/src/service.rs) uses a strict table, parameterized statements, defensive mode, disabled trusted schema, a 1 MiB page cache target and a 16,384-page ceiling per service. At the default 4 KiB page size the database limit is 64 MiB. The limit excludes the temporary journal, cache files, container logs and backups. It provides no quota on the entire Docker volume.

Each player has one row, created only after the first valid move. It contains a domain-separated SHA256 identity and a bounded JSON profile with the most recently played day's guesses, completion day and aggregate stats. The service stores neither a raw cookie nor a raw SSH player key. A public key can still be matched to its hash by someone who knows it. These records are pseudonymous. No automatic data deletion is enabled.

Production browser credentials use 32 random bytes, a `__Host-` cookie, `Secure`, `HttpOnly`, `SameSite=Strict` and `Path=/`. The one-year cookie lifetime refreshes when loading the game. A stolen cookie grants access to that browser's record. Clearing cookies drops access without erasing the server row. The development cookie is separate and permits HTTP only with a loopback origin. See [cookie directives](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Set-Cookie), [CSRF controls](https://cheatsheetseries.owasp.org/cheatsheets/Cross-Site_Request_Forgery_Prevention_Cheat_Sheet.html) and [WebAssembly CSP](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Content-Security-Policy/script-src).

The application intentionally avoids logging guesses, player identifiers, arbitrary client strings and client addresses. Startup logs include the listener, configured web origin and public server fingerprint. Review any separately enabled proxy, network or host logs before publishing.

## Resource controls and delivery

| Component | Limits or behavior |
| --- | --- |
| SSH | 24 sessions by default, four per source IP, 1,024 tracked peers, 8 s stream setup and 18 s channel setup windows, 15 min idle timeout, 1 h game lifetime, 5 s output timeout |
| Terminal | At most 140×60 cells over SSH, 64 KiB channel window, 16 KiB channel packet setting, bounded queues, no continuous idle repaint |
| HTTP | 64 concurrent connections, 8 s header deadline, 40 headers, 16 KiB buffer limit, 45 s connection lifetime, 256-byte submissions |
| API | Global read budget of 40/s with burst 100, write budget of 16/s with burst 48. No trust in user-provided forwarded addresses. |
| Upstream | Fixed HTTPS URL, redirects disabled, 2 s connect and 4 s total timeout, 8 KiB response limit, in-memory cache plus a shared file per selected day |
| Each service | UID/GID 10001, zero capabilities, 64 MiB memory, 0.5 CPU, 32 tasks, 256 open files, core dumps disabled, rotated local logs up to three 2 MB files |
| Browser | Local Ratatui WebAssembly rendering with no per-key server traffic. Gzipped module about 85 KiB, generated JS glue about 2.6 KiB. Only an explicit [list of static assets](../crates/wordle-play/src/web/assets.rs) can be requested. |

The [Dockerfile](../Dockerfile) starts from a digest-pinned bootstrap image, selects the repository's Rust toolchain, verifies the wasm-bindgen download and builds the release with networking disabled after `cargo fetch --locked`. The final scratch stage includes the compiled program, CA bundle, web assets, licenses and empty state directories. It has no shell or package manager. The [build context](../.dockerignore) excludes local state and generated web output. The [CI workflow](../.github/workflows/ci.yml) grants read-only repository access, pins checkout by commit and does not persist Git credentials. See [OWASP container hardening](https://cheatsheetseries.owasp.org/cheatsheets/Docker_Security_Cheat_Sheet.html) and [GitHub Actions security guidance](https://docs.github.com/en/actions/reference/security/secure-use).

## Verification

Run the [reproduction steps](DEVELOPMENT.md) after changing the implementation.

- All 35 Rust tests passed in debug and release. The suite includes 115,975 duplicate-letter patterns, all 14,855 legal words and validation of the 588-word offline rotation. Formatting and strict Clippy passed for native and WebAssembly targets.
- All 18 Playwright cases passed across Chromium, Firefox and WebKit. Viewports included 320×568 portrait, 568×320 landscape and 1440×900 desktop. Reduced motion, accessible row feedback, retry behavior and spoiler-free sharing were exercised.
- Real PTYs and OpenSSH clients played, disconnected, resumed, resized and exited. Docker tests used separate Ed25519 and ECDSA player keys and checked three simultaneous sessions. The interactive Docker player also resumed after its container was removed.
- Both Linux ARM64 and x86-64 release archives passed checksum verification, image loading and local production Compose tests with a temporary Caddy CA. The tests verified hostname validation, internal DNS, gzip WebAssembly, secure cookies, a real POST and no host web port. The x86-64 image ran under emulation locally. No public certificate or production firewall was tested.
- A cold backup drill stopped the test stack and restored all three persistent volumes into a separate project. The browser and SSH player retained their games and stats. The SSH fingerprint survived and both databases and the host key kept UID/GID 10001 and mode 0600.
- A separate container fetched the real daily puzzle over HTTPS. The initial board contained no solution. Restarting with upstream access disabled retained the same cached daily selection.
- `cargo update --dry-run --verbose` found no compatible changes. Axum 0.8.9 pins `matchit` to 0.8.4. `cargo audit --deny warnings` checked 338 lockfile dependencies against [RustSec](https://rustsec.org/) with no reported advisories. `npm audit` reported zero vulnerabilities.
- [Trivy](https://trivy.dev/docs/latest/target/container_image/) 0.77.0 checked the source snapshot including Cargo, npm and Python dependencies. No vulnerabilities or secrets were reported. All 27 Dockerfile checks passed. The scratch image scan had no package inventory, so the lockfile scans are essential. Compose restrictions were checked separately against the running containers.

### Local samples

Docker Desktop on an ARM64 Mac reported image sizes of 4,883,739 bytes for ARM64 and 5,099,660 bytes for x86-64. In a native ARM64 sample, SSH consumed **2.4 MiB** with three 80×24 sessions connected after a turn. After finishing the games the SSH service used **1.6 MiB** and web used **1.7 MiB**. These samples exclude Caddy and Docker engine overhead. They do not measure peak handshake memory, a saturated host or sustained public traffic.

## Remaining operational risks

1. **Public traffic and finite storage.** Distributed traffic can fill global budgets or create many new player rows. Shared NAT users also share SSH admission slots. Monitor free space and connection failures. Restrict public access at the provider if necessary. Decide on a retention policy before publicizing a large deployment.
2. **Host and network trust.** Docker administrators can access volumes. Other members of the Caddy network can reach the HTTP listener. Keep the network restricted to trusted services, protect the host and verify [published-port firewall behavior](https://docs.docker.com/engine/network/packet-filtering-firewalls/).
3. **Single host and persistent identity.** Disk damage, deleted volumes or an incorrectly restored cache can invalidate progress or change the day's solution. Back up the databases, puzzle selection and host key together. Treat an unexpected fingerprint change as an incident.
4. **Dependency and upstream changes.** Advisory scans cannot detect every defect. Builder package repositories, the CA set and the optional daily endpoint can change. Refresh the image and lockfile, rerun CI, and use `WORDLE_OFFLINE=1` if the endpoint should be disabled.
5. **Validation limits.** No independent penetration test, peak-capacity exercise, destructive restore on production, or audit of third-party library internals was performed. Check the [VPS runbook](DEPLOY.md) before publishing the service.

# Build and test

For the Docker path, see the [quick start](../README.md) and [production guide](DEPLOY.md). These instructions cover local source builds. Run commands from the repository root.

## Source build

Install rustup, a C/C++ toolchain, CMake, Perl, and Git. The repository [pins Rust 1.101.0](../rust-toolchain.toml), Clippy, rustfmt and the `wasm32-unknown-unknown` target. The Docker builder installs the same compiler from this file. Keep `Cargo.lock` checked in.

```sh
rustup show active-toolchain
cargo build --locked -p wordle-play
cargo run --locked -p wordle-play -- play
```

Run each server in its own terminal. The native web server loads the asset allowlist at startup. Rebuild the WebAssembly package after changes to the shared widgets or browser crate, then restart the web server after any asset changes.

```sh
cargo install wasm-bindgen-cli --version '=0.2.130' --locked
scripts/build-web.sh
cargo run --locked -p wordle-play -- web
```

```sh
cargo run --locked -p wordle-play -- host-key | ssh-keygen -lf -
cargo run --locked -p wordle-play -- ssh
```

The native servers bind to `127.0.0.1:8080` and `127.0.0.1:2222`. Use [localhost:8080](http://localhost:8080) for the browser. The SSH command is `ssh -p 2222 play@localhost`. If a separate Docker environment is already using these ports, stop it first or configure different ports. Different server volumes have different SSH host identities. Investigate any host-key warning before trusting a change.

### Native configuration

| Variable | Purpose |
| --- | --- |
| `WORDLE_DATA_DIR` | Persistent directory for `players.sqlite3` and the SSH host key. Defaults to the platform's local app data path for Quackword. |
| `WORDLE_PUZZLE_DIR` | Shared cache directory. Defaults to `puzzles` inside the data directory. |
| `WORDLE_OFFLINE` | `1` or `true` disables the optional upstream lookup. `0` or `false` enables it. |
| `WORDLE_BIND` | Explicit IP address and port for the current server process |
| `WORDLE_ORIGIN` | Exact origin for HTTP requests. Defaults to `http://localhost:<port>`. Use HTTPS away from loopback. |
| `WORDLE_WEB_DIR` | Unpacked web directory. Defaults to `web` relative to the process working directory. |
| `WORDLE_SSH_PORT` | Port advertised by the web UI. For a native SSH listener, use `WORDLE_BIND`. |
| `WORDLE_MAX_SESSIONS` | Global SSH admission limit, 1–128. Keep the 24-session default or lower it on small hosts. |

Native mode reads the process environment. Compose reads `.env`. When running multiple native servers, use a shared puzzle directory and separate private data directories, as in [the Docker runtime](../deploy/runtime.yml).

## Rust checks

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo clippy --locked --target wasm32-unknown-unknown -p wordle-web -- -D warnings
cargo test --locked --workspace
cargo test --locked --workspace --release
cargo install cargo-audit --version '=0.23.0' --locked
cargo audit --deny warnings
```

The scoring test enumerates 115,975 equality patterns across the ten positions of a guess and solution. The app tests drive a monotonic clock through flip and shake frames. Other tests cover the dictionary, daily cache, saved games, stats, SSH input decoding, rate controls, HTTP credentials and response shape.

## Local terminal and SSH tests

These use Python 3.11+, a POSIX pseudo-terminal and the OpenSSH client tools. They create temporary offline boards and their own keys. They never use a real player's data or trust store.

```sh
python3 -m pip install --target target/test-python --require-hashes --only-binary=:all: -r tests/requirements.txt
export PYTHONPATH="$PWD/target/test-python"
cargo build --locked -p wordle-play
python3 tests/terminal.py
python3 tests/ssh.py
```

Use `WORDLE_BINARY=target/release/wordle-play` after a release build to check the optimized binary. The tests inspect terminal cell colors and the terminal restoration sequence, including after server shutdown.

## Browser tests

Install a current Node.js LTS and npm. Node and Playwright are test dependencies only. The [Playwright configuration](../tests/browser/playwright.config.js) starts a separate offline server on loopback port 18282. The fixture uses a known answer unrelated to today's actual puzzle.

```sh
scripts/build-web.sh
cargo build --locked -p wordle-play
npm ci --ignore-scripts --prefix tests/browser
tests/browser/node_modules/.bin/playwright install chromium firefox webkit
npm --prefix tests/browser test
npm --prefix tests/browser audit
```

On Linux CI, use [Playwright's `--with-deps` installation](https://playwright.dev/docs/ci). Set `WORDLE_SCREENSHOTS` to an absolute directory to export the Chromium preview frames. The tests cover keyboard and touch interaction, portrait and landscape, reduced motion, feedback for assistive technology, download failure, lost responses, simultaneous tabs, sharing, wins and losses.

## Container integration tests

Run after installing the Python requirements and setting `PYTHONPATH` above. Docker Compose needs permission to start disposable containers, networks and volumes. The TLS test uses a local certificate authority and `caddy:2-alpine`, the same tag as the shared stack. It never uses public ACME or joins the live `edge` network.

```sh
docker compose build web
docker compose -f docker-compose.prod.yml config --quiet
python3 tests/containers.py
python3 tests/edge.py
```

`tests/containers.py` plays in the interactive Docker profile, runs independent OpenSSH games, submits through the web API, checks runtime restrictions and recreates the containers. It then restores a cold backup into fresh volumes and checks both games and host-key continuity. It prints Docker memory samples and removes its own randomly named projects and volumes.

To verify a portable release, build and extract one in a temporary directory, then run `WORDLE_BUNDLE=/absolute/path/to/extracted-release python3 tests/edge.py`. This also loads the shipped image and checks that both services select the pinned tag.

## Updating

Run `cargo update --dry-run --verbose` to inspect compatibility before changing dependencies. Update `rust-toolchain.toml`, the workspace Rust version and the lockfile together. Keep the `wasm-bindgen` crate, CLI and both verified [Linux binary checksums](../scripts/install-bindgen.sh) in sync. Refresh pinned Docker digests and CI action references deliberately, then repeat the release, browser, container and audit checks. [CI](../.github/workflows/ci.yml) runs on pushes and pull requests with read-only repository access. It never deploys to the VPS.

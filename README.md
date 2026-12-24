# Quackword · wordle-tui

One five-letter puzzle every day, with six chances to solve it. Play in a local terminal, over SSH, or in your browser. The same Rust engine scores every guess. Ratatui draws the board and keyboard in all three clients.

[Deploy on the VPS](docs/DEPLOY.md) · [Code and security review](docs/REVIEW.md) · [Build and test](docs/DEVELOPMENT.md)

![An 80 by 24 OpenSSH session showing the first guess, ALLEY, and its green, gold and gray letter tiles](docs/terminal.png)

## Run with Docker

From the repository root, build the shared image once. The development stack publishes both listeners on loopback. No Rust, Node, or database installation is needed on the host.

```sh
docker compose build web
docker compose up -d --no-build --wait
```

- **Browser** — open [http://localhost:8080](http://localhost:8080). Use this exact hostname. The web service checks the request host and origin.
- **Local terminal** — run `docker compose run --rm play` in an interactive terminal.
- **SSH** — check the host fingerprint from the running container. Compare it with the prompt when you connect for the first time.

```sh
docker compose exec -T ssh /wordle-play host-key | ssh-keygen -lf -
ssh -p 2222 play@localhost
```

Bring an Ed25519 or ECDSA client key. Any player with a supported signing key can join. If you have several keys, use `ssh -o IdentitiesOnly=yes -i ~/.ssh/id_ed25519 -p 2222 play@localhost`. This service opens only the game. It provides no shell, file transfer, or forwarding.

Stop the development stack with `docker compose down`. Named volumes keep your progress and the server identity. The [production Compose file](docker-compose.prod.yml) uses the VPS's shared Caddy network and a dedicated SSH port. Read the [deployment guide](docs/DEPLOY.md) before publishing either service.

## Play

Guess a word and press **Enter**. A green tile is in the right place. Gold means the letter belongs elsewhere. Gray means there are no remaining copies. The keyboard keeps the strongest evidence for each letter. A rejected word shakes the board and keeps the draft without spending a turn.

| Action | Local and SSH | Browser |
| --- | --- | --- |
| Enter a guess | A–Z, Backspace, Enter | Physical or on-screen keyboard |
| Help | `?` | Help button or `?` |
| Statistics | Tab, or Enter after finishing | Chart button |
| Settings | `/` | Settings button or `/` |
| High contrast with letter hints | `1` | Settings or `1` |
| Reduce motion | `2` | Settings or `2` |
| Share a finished score | `#` | Share button |
| Return from a panel | Esc or Enter | Esc or Close |
| Leave a game | Esc, Ctrl+C or Ctrl+D | Close the tab |

For terminals, 80×24 and 24-bit color work well. The compact layout fits 32×14. The high-contrast palette adds `+` for correct, `~` for misplaced, and `-` for absent. The local client enables these hints when `NO_COLOR` is set. Web preferences stay in your browser and honor reduced motion by default.

![The web game in a desktop browser with the same letter feedback above an on-screen keyboard](docs/game.png)

## Daily puzzle and stats

The day changes at **00:00 UTC**. The first request of the day selects a validated puzzle from the New York Times daily endpoint. If the service is unreachable or the response is invalid, Quackword selects a word from its bundled rotation and labels the game **Offline**. The selection stays fixed for that day across the three Docker clients, including after restarts.

Set `WORDLE_OFFLINE=1` in `.env` before starting to avoid contacting the upstream service. An existing daily selection is preserved. See [the configuration example](.env.example).

Each valid turn is saved. Games played, win percentage, current and best streaks, and the six-bin guess distribution update once per finished game. A loss, missed day, or unfinished previous day breaks the streak.

- SSH progress follows the verified public key, independent of the login name.
- Browser progress follows a private cookie. Clearing it or switching browser profiles starts a new record.
- Local play uses one record per data directory or local Docker volume.

These identities are separate. A player can start fresh with a new key or cookie. The share text contains outcomes only. The browser receives the solution on a loss, and otherwise only sees its own guesses and their marks.

## Project map

| Component | Responsibility |
| --- | --- |
| [wordle-core](crates/wordle-core) | Checked words, repeated letters, completion rules, visible state and statistics |
| [wordle-lexicon](crates/wordle-lexicon) | A compile-time index of 14,855 legal guesses |
| [wordle-daily](crates/wordle-daily) | UTC selection, HTTPS fetch, shared cache and 588 offline answers |
| [wordle-app](crates/wordle-app) | Ratatui tiles, keyboard, panels, input and animation timing |
| [wordle-play](crates/wordle-play) | Native CLI, SQLite storage, SSH and HTTP servers |
| [wordle-web](crates/wordle-web) and [web](web) | WebAssembly rendering, responsive DOM, touch and keyboard controls |

## Credits

Quackword is an independent project with its own artwork. The optional daily puzzle comes from the New York Times Wordle endpoint. This project is unofficial and has no affiliation with or endorsement from The New York Times. Wordle is a trademark of The New York Times Company.

The [word list](https://github.com/tabatkins/wordle-list) is © 2022 Tab Atkins Jr. Its [MIT license](crates/wordle-lexicon/data/LICENSE) is included alongside the data. The project is distributed under the [MIT license](LICENSE).

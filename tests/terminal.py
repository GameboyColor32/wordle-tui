"""Black-box smoke test. Requires pyte, Python 3.11+ and a POSIX PTY.
With no arguments, run the local binary against a temporary fixture.
With --ssh PORT KEY KNOWN_HOSTS, target a fresh test SSH server using APPLE.
"""
import datetime
import errno
import fcntl
import json
import os
from pathlib import Path
import pty
import select
import signal
import struct
import subprocess
import sys
import tempfile
import termios
import time

import pyte


def exercise(command, env, resume=False, shutdown=None, on_turn=None):
    master, slave = pty.openpty()
    screen = pyte.Screen(80, 24)
    stream = pyte.ByteStream(screen)
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', 24, 80, 0, 0))
    proc = subprocess.Popen(command, env=env, stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)

    def send(keys):
        os.write(master, keys)

    def resize(cols, rows):
        screen.resize(lines=rows, columns=cols)
        fcntl.ioctl(master, termios.TIOCSWINSZ, struct.pack('HHHH', rows, cols, 0, 0))
        proc.send_signal(signal.SIGWINCH)

    def expect(needle, timeout=4):
        until = time.monotonic() + timeout
        while time.monotonic() < until:
            if needle in '\n'.join(screen.display):
                return
            if select.select([master], [], [], 0.1)[0]:
                try:
                    output = os.read(master, 16384)
                except OSError as exc:
                    if exc.errno == errno.EIO:
                        break
                    raise
                if not output:
                    break
                stream.feed(output)
        raise AssertionError(f"Missing {needle!r}\n" + '\n'.join(screen.display))

    try:
        if resume:
            expect("Solved in 2/6", 12)
            send(b"\t")
            expect("STATISTICS")
            expect("100")
            if shutdown:
                # Exercise a resize through OpenSSH, then a service restart
                # while the client is still inside the alternate screen.
                resize(30, 12)
                expect("Resize to 32")
                resize(94, 31)
                expect("STATISTICS")
                send(b"\r")
                expect("Solved in 2/6")
                shutdown()
            else:
                send(b"\x03")
        else:
            expect("Guess 1 of 6", 12)
            send(b"qq\r")
            expect("Enter five letters")
            send(b"\x7f\x7fzzzzz\r")
            expect("Not in the word list")
            send(b"\x7f" * 5 + b"alley\r")
            expect("Guess 2 of 6")
            line = next(i for i, row in enumerate(screen.display) if row.replace(" ", "") == "ALLEY")
            colors = [screen.buffer[line][i].bg for i, letter in enumerate(screen.display[line])
                      if letter.isalpha()]
            correct, present, absent, present_again, absent_again = colors
            assert len({correct, present, absent}) == 3 and "default" not in colors, colors
            assert present == present_again and absent == absent_again, colors
            if on_turn:
                on_turn()
            send(b"apple\r")
            expect("Solved in 2/6")
            send(b"\t")
            expect("STATISTICS")
            expect("100")
            send(b"\r")
            expect("Solved in 2/6")
            send(b"#")
            expect("SHARE YOUR SCORE")
            assert "APPLE" not in ''.join(screen.display).replace(" ", "")
            send(b"\r")
            expect("Solved in 2/6")
            send(b"?")
            expect("HOW TO PLAY")
            send(b"\x03")
        # Drain the remaining repaint and terminal restore sequence before waiting.
        deadline = time.monotonic() + 8
        closing = bytearray()
        while time.monotonic() < deadline:
            if select.select([master], [], [], 0.1)[0]:
                try:
                    output = os.read(master, 16384)
                    if not output:
                        break
                    closing.extend(output)
                except OSError as exc:
                    if exc.errno == errno.EIO:
                        break
                    raise
            elif proc.poll() is not None:
                break
        assert proc.wait(timeout=1) == 0
        assert b"\x1b[?25h" in closing and b"\x1b[?1049l" in closing, closing[-160:]
        print("Saved game restored" if resume else "Game, tile colors and stats verified")
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=2)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait(timeout=2)
        os.close(master)


def main():
    env = dict(os.environ, TERM="xterm-256color", NO_COLOR="")
    if len(sys.argv) > 1:
        _, flag, port, key, known = sys.argv
        assert flag == "--ssh"
        exercise(["ssh", "-F", "/dev/null", "-tt", "-p", port,
                  "-i", key, "-o", "IdentitiesOnly=yes", "-o", "BatchMode=yes",
                  "-o", "StrictHostKeyChecking=yes", "-o", f"UserKnownHostsFile={known}",
                  "play@127.0.0.1"], env)
        return
    with tempfile.TemporaryDirectory() as data:
        env.update(WORDLE_DATA_DIR=data, WORDLE_OFFLINE="1", WORDLE_PUZZLE_DIR=data)
        day = datetime.datetime.now(datetime.UTC).date().isoformat()
        Path(data, f"{day}.json").write_text(json.dumps({
            "date": day, "solution": "apple", "offline": True
        }))
        exercise([env.get("WORDLE_BINARY", "target/debug/wordle-play"), "play"], env)


if __name__ == "__main__":
    main()

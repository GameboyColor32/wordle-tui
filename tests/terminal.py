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
import struct
import subprocess
import sys
import tempfile
import termios
import time

import pyte


def exercise(command, env, resume=False):
    master, slave = pty.openpty()
    screen = pyte.Screen(80, 24)
    stream = pyte.ByteStream(screen)
    fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack('HHHH', 24, 80, 0, 0))
    proc = subprocess.Popen(command, env=env, stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)

    def send(keys):
        os.write(master, keys)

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
            send(b"\x03")
        else:
            expect("Guess 1 of 6", 12)
            send(b"qq\r")
            expect("Enter five letters")
            send(b"\x7f\x7fzzzzz\r")
            expect("Not in the word list")
            send(b"\x7f" * 5 + b"alley\r")
            expect("Guess 2 of 6")
            print('\n'.join(screen.display))
            send(b"apple\r")
            expect("Solved in 2/6")
            send(b"\t")
            expect("STATISTICS")
            expect("100")
            send(b"\r")
            expect("Solved in 2/6")
            send(b"?")
            expect("HOW TO PLAY")
            send(b"\x03")
        # Drain the remaining repaint and terminal restore sequence before waiting.
        deadline = time.monotonic() + 4
        while proc.poll() is None and time.monotonic() < deadline:
            if select.select([master], [], [], 0.1)[0]:
                try:
                    if not os.read(master, 16384):
                        break
                except OSError as exc:
                    if exc.errno == errno.EIO:
                        break
                    raise
        assert proc.wait(timeout=1) == 0
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait(timeout=4)
        os.close(master)


def main():
    env = dict(os.environ, TERM="xterm-256color")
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

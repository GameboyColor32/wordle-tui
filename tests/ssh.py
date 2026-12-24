"""Exercise our own ephemeral server using a fresh OpenSSH key and pinned host."""
import datetime
import json
import os
from pathlib import Path
import socket
import subprocess
import tempfile
import time

from terminal import exercise


def main():
    binary = os.environ.get("WORDLE_BINARY", "target/debug/wordle-play")
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        known, key = root / "known", root / "player"
        subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", key], check=True)
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = str(sock.getsockname()[1])
        env = dict(os.environ, TERM="xterm-256color", WORDLE_OFFLINE="1",
                   WORDLE_BIND=f"127.0.0.1:{port}", WORDLE_DATA_DIR=work, WORDLE_PUZZLE_DIR=work)
        day = datetime.datetime.now(datetime.UTC).date().isoformat()
        (root / f"{day}.json").write_text(json.dumps({
            "date": day, "solution": "apple", "offline": True
        }))
        public = subprocess.check_output([binary, "host-key"], env=env, text=True)
        known.write_text(f"[127.0.0.1]:{port} {public}")
        cmd = ["ssh", "-F", "/dev/null", "-p", port, "-i", str(key),
               "-o", "IdentitiesOnly=yes", "-o", "BatchMode=yes",
               "-o", "StrictHostKeyChecking=yes", "-o", f"UserKnownHostsFile={known}"]
        host = "play@127.0.0.1"
        for resume in (False, True):
            proc = subprocess.Popen([binary, "ssh"], env=env)
            try:
                for _ in range(50):
                    if subprocess.run([binary, "check-ssh"], env=env, capture_output=True).returncode == 0:
                        break
                    time.sleep(0.1)
                else:
                    raise RuntimeError("SSH did not start")
                exercise(cmd + ["-tt", host], env, resume=resume)
                if resume:
                    for args, message in [
                        (["-T", host, "true"], "exec request failed"),
                        (["-Ts", host, "sftp"], "subsystem request failed"),
                        (["-T", host], "shell request failed"),
                        (["-T", "-o", "PreferredAuthentications=none", host], "Permission denied")
                    ]:
                        result = subprocess.run(cmd + args, input="", text=True, capture_output=True, timeout=7)
                        assert result.returncode != 0 and message in result.stderr, result.stderr
                    exercise(cmd + ["-tt", host], env, resume=True, shutdown=proc.terminate)
                    assert proc.wait(timeout=8) == 0
                    print("SSH request restrictions, resize and graceful shutdown verified")
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    proc.wait(timeout=8)


if __name__ == "__main__":
    main()

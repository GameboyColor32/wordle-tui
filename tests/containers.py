"""Check a freshly built image using temporary loopback ports and named volumes.

Run from the repo root. Set WORDLE_IMAGE to test a specific local image.
Never attaches to a deployed project or the real edge network.
"""
from concurrent.futures import ThreadPoolExecutor
import datetime
import http.cookiejar
import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
import tempfile
import threading
import urllib.request

from terminal import exercise


def run(*args, env=None, capture=False, timeout=60):
    return subprocess.run(args, check=True, env=env, text=True, timeout=timeout,
                          stdout=subprocess.PIPE if capture else None).stdout


def port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return str(sock.getsockname()[1])


def restore_volumes(dc, replacement, root):
    """Rehearse the documented cold restore into a fresh, stopped project."""
    dc("stop")
    dc("create", "--no-build", project=replacement)
    for role, directory in [("web", "data"), ("ssh", "data"), ("web", "puzzles")]:
        source = dc("ps", "--all", "--quiet", role, capture=True).strip()
        dest = dc("ps", "--all", "--quiet", role, capture=True, project=replacement).strip()
        assert source and dest and source != dest
        archive = root / f"{role}-{directory}.tar"
        with archive.open("wb") as stream:
            subprocess.run(["docker", "cp", "--archive", f"{source}:/{directory}/.", "-"],
                           stdout=stream, timeout=20, check=True)
        with archive.open("rb") as stream:
            subprocess.run(["docker", "cp", "--archive", "-", f"{dest}:/{directory}/"],
                           stdin=stream, timeout=20, check=True)
    dc("up", "--detach", "--no-build", "--wait", "--wait-timeout", "45", project=replacement)


def main():
    name = "quackword-test-" + secrets.token_hex(5)
    ssh_port, http_port = port(), port()
    env = dict(os.environ, WORDLE_OFFLINE="1", WORDLE_MAX_SESSIONS="24", WORDLE_SSH_PORT=ssh_port,
               WORDLE_WEB_PORT=http_port, WORDLE_SSH_BIND="127.0.0.1",
               WORDLE_EDGE_NETWORK=name + "-edge", TERM="xterm-256color")
    env.pop("COMPOSE_FILE", None)

    def dc(*args, capture=False, prod=False, project=name):
        file = "docker-compose.prod.yml" if prod else "compose.yaml"
        return run("docker", "compose", "-f", file, "-p", project, *args, env=env, capture=capture)

    cfg = json.loads(dc("config", "--format", "json", capture=True, prod=True))
    web, ssh = cfg["services"]["web"], cfg["services"]["ssh"]
    assert not web.get("ports")
    assert set(web["networks"]) == {"edge"}
    assert "wordle-web" in web["networks"]["edge"]["aliases"]
    assert set(ssh["networks"]) == {"terminal"}
    assert len(ssh["ports"]) == 1 and ssh["ports"][0]["target"] == 2222
    assert {v["source"] for v in ssh["volumes"]} & {v["source"] for v in web["volumes"]} == {"puzzles"}

    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        known = root / "known_hosts"
        keys = [root / f"player-{i}" for i in range(3)]
        for key, algorithm in zip(keys, ("ed25519", "ecdsa", "ed25519"), strict=True):
            run("ssh-keygen", "-q", "-t", algorithm, "-N", "", "-f", str(key))
        day = datetime.datetime.now(datetime.UTC).date().isoformat()
        file = root / f"{day}.json"
        file.write_text(json.dumps({"date": day, "offline": True, "solution": "apple"}))
        file.chmod(0o644)
        try:
            dc("up", "--detach", "--no-build", "--wait", "--wait-timeout", "45")
            ids = [dc("ps", "-q", role, capture=True).strip() for role in ["web", "ssh"]]
            for cid in ids:
                details = json.loads(run("docker", "inspect", cid, capture=True))[0]
                host = details["HostConfig"]
                assert details["Config"]["User"] == "10001:10001"
                assert not host["Privileged"] and host["ReadonlyRootfs"]
                assert "ALL" in host["CapDrop"]
                assert any("no-new-privileges" in opt for opt in host["SecurityOpt"])
                assert host["PidsLimit"] == 32 and host["Memory"] == 64 * 1024 * 1024
                assert host["NanoCpus"] == 500_000_000 and host["MemorySwap"] == host["Memory"]
                assert host["LogConfig"]["Type"] == "local"
                assert {limit["Name"]: limit["Hard"] for limit in host["Ulimits"]} == {"core": 0, "nofile": 256}
                assert {m["Destination"] for m in details["Mounts"]} == {"/data", "/puzzles"}
                assert details["State"]["Health"]["Status"] == "healthy"
            run("docker", "cp", str(file), ids[0] + ":/puzzles/" + file.name)
            interactive = ["docker", "compose", "-f", "compose.yaml", "-p", name,
                           "run", "--rm", "--no-deps", "play"]
            exercise(interactive, env)
            exercise(interactive, env, resume=True)
            public = dc("exec", "-T", "ssh", "/wordle-play", "host-key", capture=True)
            known.write_text(f"[127.0.0.1]:{ssh_port} {public}")

            def client(key):
                return ["ssh", "-F", "/dev/null", "-tt", "-p", ssh_port, "-i", str(key),
                        "-o", "IdentitiesOnly=yes", "-o", "BatchMode=yes",
                        "-o", "StrictHostKeyChecking=yes", "-o", f"UserKnownHostsFile={known}",
                        "play@127.0.0.1"]

            def measure():
                run("docker", "stats", "--no-stream", "--format", "{{.Name}} {{.MemUsage}} {{.CPUPerc}}", *ids)

            # All three keys must receive a fresh, independent board.
            submitted = threading.Barrier(len(keys), action=measure, timeout=30)
            print("Three connected players with one saved turn each", flush=True)
            with ThreadPoolExecutor(max_workers=len(keys)) as executor:
                games = [executor.submit(exercise, client(key), env, on_turn=submitted.wait) for key in keys]
                for game in games:
                    game.result()

            origin = "http://localhost:" + http_port
            opener = urllib.request.build_opener(
                urllib.request.ProxyHandler({}), urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))

            def api(path, body=None):
                req = urllib.request.Request(origin + path, data=body, headers={
                    "X-Quackword": "1", "Content-Type": "application/json", "Origin": origin
                })
                with opener.open(req, timeout=8) as response:
                    return json.load(response)["view"]

            first = api("/api/today")
            assert not first["rows"] and first["offline"]
            turn = json.dumps({"word": "apple", "row": 0, "date": day}).encode()
            won = api("/api/guess", turn)
            assert won["outcome"] == "won" and won["stats"]["played"] == 1
            print("Idle after SSH games and one web game", flush=True)
            measure()
            dc("up", "--detach", "--force-recreate", "--no-build", "--wait", "--wait-timeout", "45")
            exercise(client(keys[0]), env, resume=True)
            assert api("/api/today") == won
            replacement = name + "-restore"
            try:
                restore_volumes(dc, replacement, root)
                exercise(client(keys[1]), env, resume=True)
                assert api("/api/today") == won
            finally:
                dc("down", "--volumes", "--timeout", "8", project=replacement)
            print("Isolated services, resource controls, persistence and cold restore passed")
        finally:
            # Only the randomly named project and its own disposable data.
            # Include play so Compose also cleans up its profile-only volume.
            dc("--profile", "interactive", "down", "--volumes", "--timeout", "8")


if __name__ == "__main__":
    main()

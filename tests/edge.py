"""Exercise production Compose behind a disposable Caddy with a local CA.

No public DNS, ACME, administrative SSH or real infrastructure is involved.
"""
import http.client
import json
import os
from pathlib import Path
import secrets
import socket
import ssl
import subprocess
import tempfile
import time

from containers import port, run


def main():
    name = "quackword-edge-test-" + secrets.token_hex(5)
    network = name + "-net"
    host = "wordle.quacklabs.io"
    env = dict(os.environ, WORDLE_OFFLINE="1", WORDLE_DOMAIN=host, WORDLE_SSH_PORT=port(),
               WORDLE_EDGE_NETWORK=network, WORDLE_SSH_BIND="127.0.0.1")
    compose = ["docker", "compose", "-f", "docker-compose.prod.yml", "-p", name]
    tls_port = port()
    with tempfile.TemporaryDirectory() as work:
        root = Path(work)
        path = root / "Caddyfile"
        path.write_text("""{
    admin off
    local_certs
    skip_install_trust
    auto_https disable_redirects
}
""" + Path("deploy/wordle.caddy").read_text())
        run("docker", "network", "create", network)
        try:
            run(*compose, "up", "--detach", "--no-build", "--wait", "--wait-timeout", "45", env=env)
            run("docker", "run", "--detach", "--name", name, "--network", network,
                "--publish", f"127.0.0.1:{tls_port}:443", "--volume", f"{path}:/etc/caddy/Caddyfile:ro",
                "caddy:2-alpine")
            ca = root / "local-ca.crt"
            for _ in range(50):
                cp = subprocess.run(["docker", "cp", name + ":/data/caddy/pki/authorities/local/root.crt", ca],
                                    capture_output=True, timeout=5)
                if cp.returncode == 0:
                    break
                time.sleep(0.1)
            else:
                raise RuntimeError("Caddy did not issue a local certificate")
            context = ssl.create_default_context(cafile=str(ca))

            def request(resource, payload=None, extra=None):
                connection = http.client.HTTPSConnection(host, timeout=10, context=context)
                # Always dial loopback, still verifying the full production SNI name.
                raw = socket.create_connection(("127.0.0.1", int(tls_port)), timeout=5)
                connection.sock = context.wrap_socket(raw, server_hostname=host)
                headers = {"Host": host, "X-Quackword": "1", **(extra or {})}
                if payload is not None:
                    headers.update({"Origin": "https://" + host, "Content-Type": "application/json"})
                connection.request("POST" if payload else "GET", resource, body=payload, headers=headers)
                res = connection.getresponse()
                data = res.read()
                connection.close()
                assert res.status == 200, (resource, res.status)
                return data, res.headers

            # The CA file exists slightly before the site certificate is issued.
            # Wait for a verified handshake, without retrying any assertions.
            deadline = time.monotonic() + 15
            while True:
                try:
                    page, headers = request("/")
                    break
                except (ConnectionError, ssl.SSLError):
                    if time.monotonic() >= deadline:
                        raise
                    time.sleep(0.15)
            assert b"Quackword" in page and "strict-transport-security" in headers
            wasm, headers = request("/pkg/wordle_web_bg.wasm", extra={"Accept-Encoding": "gzip"})
            assert headers["Content-Type"] == "application/wasm" and headers["Content-Encoding"] == "gzip"
            assert wasm.startswith(bytes([31, 139]))
            data, headers = request("/api/today")
            cookie = headers["Set-Cookie"]
            assert cookie.startswith("__Host-quackword=")
            assert all(attr in cookie for attr in ("HttpOnly", "Secure", "SameSite=Strict", "Path=/"))
            view = json.loads(data)["view"]
            assert view["offline"] and not view["rows"]
            body = json.dumps({"row": 0, "word": "alley", "date": view["date"]})
            data, _ = request("/api/guess", body, {"Cookie": cookie.split(";")[0]})
            assert len(json.loads(data)["view"]["rows"]) == 1
            print("Local Caddy TLS, container DNS, gzip, security headers, cookie and submission passed")
        finally:
            subprocess.run(["docker", "rm", "--force", "--volumes", name], timeout=15, capture_output=True)
            run(*compose, "down", "--volumes", "--timeout", "8", env=env)
            run("docker", "network", "rm", network)


if __name__ == "__main__":
    main()

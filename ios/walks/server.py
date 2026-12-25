#!/usr/bin/env python3
"""Starts a throwaway delune with a big generated library, and Navidrome beside it, for the walks.

    DELUNE=<delune binary> NAVIDROME=<navidrome binary> python3 server.py <data folder> [--state huge]

The delune binary may still be building: the library is made and read by Navidrome first, then this waits for it.

Everything lives in the data folder, which is wiped first, and listens on 127.0.0.1 only. The admin password
is made up for this run. What the walks need is written as TEST_RUNNER_ variables to <data folder>/walk.env.

States: huge (the default) and empty (two albums). Either way proxy.py also serves it slow, failing and older, each
on a port of its own, so one server is enough for every walk.
"""

import argparse
import json
import os
import platform
import secrets
import shutil
import signal
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
NAVIDROME, STUB, DELUNE = 14533, 17480, 17474
MOODS = {"slow": 17475, "failing": 17476, "older": 17477}
# Navidrome names its first admin itself.
ADMIN = "admin"


def say(text):
    print(text, file=sys.stderr, flush=True)


def ask(url, method="GET", body=None, token=None, timeout=60):
    request = urllib.request.Request(url, method=method, data=None if body is None else json.dumps(body).encode())
    request.add_header("content-type", "application/json")
    if token:
        request.add_header("authorization", f"Bearer {token}")
    with urllib.request.urlopen(request, timeout=timeout) as answer:
        data = answer.read()
    return json.loads(data) if data else None


def sign_in(password):
    """Signs in to Navidrome, and returns the parameters its Subsonic API takes instead of a password."""
    me = ask(f"http://127.0.0.1:{NAVIDROME}/auth/login", "POST", {"username": ADMIN, "password": password})
    return f"u={ADMIN}&t={me['subsonicToken']}&s={me['subsonicSalt']}&v=1.16.1&c=walks&f=json"


def subsonic(who, view):
    return ask(f"http://127.0.0.1:{NAVIDROME}/rest/{view}?{who}")["subsonic-response"]


def until(what, seconds, check, every=0.3):
    started = time.time()
    while time.time() - started < seconds:
        try:
            if answer := check():
                say(f"{what}: {time.time() - started:.1f} s")
                return answer
        except (OSError, urllib.error.URLError, KeyError, ValueError):
            pass
        time.sleep(every)
    sys.exit(f"{what}: gave up after {seconds} s")


def certificate(folder):
    """A certificate for the stub catalogue's names, trusted by this throwaway machine only."""
    config = folder / "cert.conf"
    config.write_text(
        "[req]\ndistinguished_name=dn\nprompt=no\nx509_extensions=ext\n[dn]\nCN=delune walks stub\n[ext]\n"
        "basicConstraints=critical,CA:TRUE\nkeyUsage=critical,digitalSignature,keyCertSign\n"
        "extendedKeyUsage=serverAuth\nsubjectKeyIdentifier=hash\n"
        "subjectAltName=DNS:api.deezer.com,DNS:cdn-images.dzcdn.net,DNS:e-cdns-images.dzcdn.net\n"
    )
    # One certificate that signs a second: a verifier may refuse a CA that is itself the server.
    leaf = folder / "leaf.conf"
    leaf.write_text(config.read_text().replace("CA:TRUE", "CA:FALSE").replace(",keyCertSign", ",keyEncipherment")
                    .replace("CN=delune walks stub", "CN=api.deezer.com").replace("subjectKeyIdentifier=hash\n", ""))
    ca, ca_key, cert, key, csr = (folder / n for n in ("ca.pem", "ca.key", "cert.pem", "key.pem", "leaf.csr"))
    run = lambda *command: subprocess.run(["openssl", *map(str, command)], check=True, capture_output=True)
    run("req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", 2, "-config", config, "-keyout", ca_key, "-out", ca)
    run("req", "-new", "-newkey", "rsa:2048", "-nodes", "-config", leaf, "-keyout", key, "-out", csr)
    run("x509", "-req", "-in", csr, "-CA", ca, "-CAkey", ca_key, "-set_serial", secrets.randbits(63), "-days", 2,
        "-sha256", "-extfile", leaf, "-extensions", "ext", "-out", cert)
    if platform.system() == "Darwin":
        # delune checks certificates with macOS, which only trusts what's in a keychain. A CI runner only.
        if not os.environ.get("GITHUB_ACTIONS"):
            sys.exit("On a Mac this adds a certificate to the system keychain, so it only runs on a CI runner.")
        subprocess.run(["sudo", "security", "add-trusted-cert", "-d", "-r", "trustRoot",
                        "-k", "/Library/Keychains/System.keychain", str(ca)], check=True)
    return ca, cert, key


def start(name, command, logs, env=None):
    log = open(logs / f"{name}.log", "wb")
    process = subprocess.Popen([str(c) for c in command], stdout=log, stderr=subprocess.STDOUT,
                               stdin=subprocess.DEVNULL, env={**os.environ, **(env or {})}, start_new_session=True)
    with open(logs / "pids", "a") as pids:
        pids.write(f"{process.pid} {name}\n")


def stop(data):
    """End what an earlier run here started, and only that."""
    pids = data / "logs" / "pids"
    for line in pids.read_text().splitlines() if pids.exists() else []:
        try:
            os.killpg(int(line.split()[0]), signal.SIGTERM)
        except ProcessLookupError:
            pass
    pids.unlink(missing_ok=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("data")
    parser.add_argument("--state", default="huge", choices=["huge", "empty"])
    parser.add_argument("--albums", type=int, default=1500)
    parser.add_argument("--songs", type=int, default=18000)
    parser.add_argument("--stop", action="store_true", help="stop what was started here, and nothing else")
    args = parser.parse_args()
    data = Path(args.data).resolve()
    stop(data)
    if args.stop:
        return
    if data.exists():
        # Only ever wipe what this script made.
        if any(data.iterdir()) and not (data / "walks-data").exists():
            sys.exit(f"{data} isn't a walks folder; not wiping it")
        shutil.rmtree(data)
    logs = data / "logs"
    logs.mkdir(parents=True)
    (data / "walks-data").touch()
    delune, navidrome = os.environ["DELUNE"], os.environ["NAVIDROME"]

    password = secrets.token_urlsafe(24)
    size = (0, 0) if args.state == "empty" else (args.albums, args.songs)
    music, catalogue = data / "music", data / "catalogue.json"
    subprocess.run([sys.executable, HERE / "library.py", music, catalogue, "--albums", str(size[0]),
                    "--songs", str(size[1])], check=True)
    ca, cert, key = certificate(data)

    start("navidrome", [navidrome], logs, {
        "ND_MUSICFOLDER": str(music), "ND_DATAFOLDER": str(data / "navidrome"), "ND_ADDRESS": "127.0.0.1",
        "ND_PORT": str(NAVIDROME), "ND_LOGLEVEL": "info", "ND_DEVAUTOCREATEADMINPASSWORD": password,
        "ND_ENABLEEXTERNALSERVICES": "false", "ND_ENABLEINSIGHTSCOLLECTOR": "false", "ND_AGENTS": "",
        "ND_SCANNER_SCHEDULE": "0", "ND_ENABLEARTWORKPRECACHE": "false",
    })
    until("Navidrome is up", 240, lambda: ask(f"http://127.0.0.1:{NAVIDROME}/rest/ping?f=json"))
    who = sign_in(password)

    def scanned():
        status = subsonic(who, "getScanStatus")["scanStatus"]
        return not status["scanning"] and status.get("count", 0) > 0 and status

    songs = until("Navidrome has read the library", 600, scanned)["count"]
    say(f"Navidrome has {songs} songs")

    until("delune is built", 1200, Path(delune).exists)
    start("catalogue", [sys.executable, "-u", HERE / "catalogue.py", catalogue, cert, key, STUB], logs)
    start("delune", [delune, "serve"], logs, {
        "DELUNE_BIND": f"127.0.0.1:{DELUNE}", "DELUNE_DATA_DIR": str(data / "delune"), "DELUNE_LIBRARY_DIR": str(music),
        "DELUNE_NAVIDROME_URL": f"http://127.0.0.1:{NAVIDROME}", "DELUNE_NAVIDROME_USERNAME": ADMIN,
        "DELUNE_NAVIDROME_PASSWORD": password, "NO_COLOR": "1",
        # No Soulseek, and nothing past the stub: see catalogue.py.
        "HTTPS_PROXY": f"http://127.0.0.1:{STUB}", "https_proxy": f"http://127.0.0.1:{STUB}",
        "NO_PROXY": "127.0.0.1,localhost", "no_proxy": "127.0.0.1,localhost",
        **({} if platform.system() == "Darwin" else {"SSL_CERT_FILE": str(ca)}),
    })
    base = f"http://127.0.0.1:{DELUNE}"
    until("delune is up", 60, lambda: ask(f"{base}/api/v1/health")["status"] == "ok")
    token = ask(f"{base}/api/v1/session", "POST", {"username": ADMIN, "password": password, "token": True})["token"]
    ask(f"{base}/api/v1/external", "PUT", {
        "enabled": True, "mode": "command", "name": "Walker", "program": sys.executable,
        "arguments": [str(HERE / "fake_downloader.py"), str(catalogue), "{url}", "{output}"],
    }, token)
    # The catalogue answers through delune, so the certificate and the stub work before a Mac minute goes on them.
    hits = ask(f"{base}/api/v1/music/search?q=glass+meridian", token=token)["albums"]
    if not any(hit["title"] == "Glass Meridian" for hit in hits):
        sys.exit("delune can't reach the stub catalogue; see logs/catalogue.log and logs/delune.log")

    moods = {}
    for mood, port in MOODS.items():
        start(f"proxy-{mood}", [sys.executable, "-u", HERE / "proxy.py", mood, port, DELUNE], logs)
        moods[f"WALK_{mood.upper()}_URL"] = url = f"http://127.0.0.1:{port}"
        until(f"the {mood} proxy is up", 30, lambda: ask(f"{url}/api/v1/health"))

    out = {
        "WALK_BASE_URL": base, "WALK_TOKEN": token, **moods,
        "WALK_UNTAGGED": json.loads(catalogue.read_text())["untagged"],
        "WALK_NAVIDROME_URL": f"http://127.0.0.1:{NAVIDROME}", "WALK_NAVIDROME_TOKEN": who,
    }
    # Whole or not at all: something may be waiting for it.
    part = data / "walk.env.part"
    part.touch(mode=0o600)
    part.write_text("".join(f"TEST_RUNNER_{name}={value}\n" for name, value in out.items()))
    part.rename(data / "walk.env")
    say("Ready")


if __name__ == "__main__":
    main()

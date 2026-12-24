#!/usr/bin/env python3
"""Times each Library endpoint of a running walks server, cold, as a table: how long the first answer takes, and
how long until the check behind it is done.

    env $(xargs < <data folder>/walk.env) python3 measure.py
"""

import json
import os
import sys
import time
import urllib.error
import urllib.request

BASE, TOKEN = os.environ["TEST_RUNNER_WALK_BASE_URL"], os.environ["TEST_RUNNER_WALK_TOKEN"]
# The page, its endpoint, and where its rows are.
PAGES = [
    ("Duplicates, Mixed quality", "/library/health", "findings"),
    ("Split albums", "/library/splits", "findings"),
    ("Tags and covers", "/library/tags", "findings"),
    ("Storage", "/library/storage", "biggest"),
    ("Never played", "/library/unplayed", "albums"),
    ("Upgrades", "/library/upgrades", "albums"),
]


def ask(path):
    request = urllib.request.Request(f"{BASE}/api/v1{path}", headers={"authorization": f"Bearer {TOKEN}"})
    started = time.time()
    with urllib.request.urlopen(request, timeout=900) as answer:
        body = answer.read()
    return json.loads(body), len(body), time.time() - started


def main():
    print(f"{'page':28}{'first answer':>14}{'done':>10}{'rows':>8}{'size':>10}")
    for page, path, rows in PAGES:
        started = time.time()
        try:
            body, size, first = ask(path)
            while body.get("checking") or ("checked_at" in body and body["checked_at"] is None and not body.get("error")):
                time.sleep(0.5)
                body, size, _ = ask(path)
        except urllib.error.HTTPError as e:
            print(f"{page:28}  {e.code} {e.read()[:200].decode()}")
            continue
        print(f"{page:28}{first:12.2f} s{time.time() - started:8.1f} s{len(body.get(rows) or []):8}{size / 1000:8.0f} kB"
              f"  {body.get('error') or ''}")
        sys.stdout.flush()


if __name__ == "__main__":
    main()

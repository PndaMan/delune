"""Stands in for the internet: the music catalogue delune asks (Deezer's public API and its covers),
answered from the generated catalogue.json. Everything else is refused, so a walk never depends on, or
reaches, a live service.

delune is started with HTTPS_PROXY pointing here and trusts the throwaway certificate, so its own code
runs unchanged: `CONNECT api.deezer.com:443` gets this answer instead of the real one.

    python3 catalogue.py <catalogue.json> <cert.pem> <key.pem> [port]
"""

import json
import re
import ssl
import sys
import unicodedata
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from socketserver import TCPServer
from urllib.parse import parse_qs, urlsplit

import audio

HOSTS = {"api.deezer.com", "cdn-images.dzcdn.net", "e-cdns-images.dzcdn.net"}
COVERS = "https://cdn-images.dzcdn.net/images/cover"


def words(text):
    text = unicodedata.normalize("NFKD", text.lower())
    return re.findall(r"[a-z0-9]+", text)


class Catalogue:
    def __init__(self, path):
        with open(path) as f:
            albums = json.load(f)["albums"]
        self.albums = {a["id"]: a for a in albums}
        self.tracks = {t["id"]: (t, a) for a in albums for t in a["tracks"]}
        names = sorted({a["artist"] for a in albums})
        self.artists = {i + 1: name for i, name in enumerate(names)}
        self.artist_ids = {name: i for i, name in self.artists.items()}
        self.index = [(set(words(f"{a['artist']} {a['title']}")), a) for a in albums]

    def artist(self, name):
        i = self.artist_ids[name]
        return {"id": i, "name": name, "nb_fan": 1000 + i, "type": "artist", "picture_medium": f"{COVERS}/a{i}/250x250.png"}

    def album(self, a, full=False):
        out = {
            "id": a["id"], "title": a["title"], "type": "album", "record_type": "album",
            "nb_tracks": len(a["tracks"]), "release_date": f"{a['year']}-03-01", "artist": self.artist(a["artist"]),
            "cover_medium": f"{COVERS}/{a['id']}/250x250.png", "cover_xl": f"{COVERS}/{a['id']}/1000x1000.png",
            "link": f"https://www.deezer.com/album/{a['id']}",
        }
        if full:
            out["duration"] = sum(t["seconds"] for t in a["tracks"])
            out["tracks"] = {"data": [self.track(t, a) for t in a["tracks"]]}
        return out

    def track(self, t, a, full=False):
        out = {
            "id": t["id"], "title": t["title"], "title_short": t["title"], "duration": t["seconds"], "type": "track",
            "track_position": t["position"], "disk_number": 1, "artist": self.artist(a["artist"]),
            "isrc": f"ZZWLK{t['id']:07}", "link": f"https://www.deezer.com/track/{t['id']}",
        }
        if full:
            out["album"] = self.album(a)
        return out

    def find(self, query):
        """Albums whose artist and title hold every word asked for (the last may be half typed)."""
        fields = re.findall(r'\w+:"([^"]*)"', query)
        wanted = words(" ".join(fields) if fields else query)
        if not wanted:
            return []
        *whole, last = wanted
        return [a for have, a in self.index
                if have.issuperset(whole) and (last in have or any(w.startswith(last) for w in have))]

    def answer(self, path, query):
        limit = int(query.get("limit", ["25"])[0])
        q = query.get("q", [""])[0]
        if path == "/search/album":
            return {"data": [self.album(a) for a in self.find(q)[:limit]]}
        if path == "/search/artist":
            asked = words(q)
            named = [n for n in self.artist_ids if asked and all(any(w.startswith(x) for w in words(n)) for x in asked)]
            return {"data": [self.artist(n) for n in named[:limit]]}
        if path in ("/search", "/search/track"):
            asked = words(q)
            found = [(t, a) for t, a in self.tracks.values()
                     if asked and set(words(f"{a['artist']} {t['title']}")).issuperset(asked)]
            return {"data": [self.track(t, a, full=True) for t, a in found[:limit]]}
        if m := re.fullmatch(r"/album/(\d+)(/tracks)?", path):
            if album := self.albums.get(int(m[1])):
                return {"data": [self.track(t, album) for t in album["tracks"]]} if m[2] else self.album(album, full=True)
        if (m := re.fullmatch(r"/track/(\d+)", path)) and int(m[1]) in self.tracks:
            return self.track(*self.tracks[int(m[1])], full=True)
        if m := re.fullmatch(r"/artist/(\d+)(/\w+)?", path):
            if name := self.artists.get(int(m[1])):
                own = [a for a in self.albums.values() if a["artist"] == name]
                if m[2] == "/albums":
                    return {"data": [self.album(a) for a in own[:limit]]}
                if m[2] == "/top":
                    return {"data": [self.track(a["tracks"][0], a, full=True) for a in own[:limit]]}
                return {"data": []} if m[2] else self.artist(name)
        return {"error": {"type": "DataException", "message": "no data", "code": 800}}


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    catalogue = None
    tls = None
    host = None

    def do_CONNECT(self):
        host = self.path.rsplit(":", 1)[0]
        if host not in HOSTS:
            # As a runner with no internet would find it.
            self.log_message("refused %s", host)
            self.send_error(502, "Not in the walk's world")
            self.close_connection = True
            return
        self.send_response(200)
        self.end_headers()
        self.wfile.flush()
        self.connection = self.tls.wrap_socket(self.connection, server_side=True)
        self.rfile = self.connection.makefile("rb")
        self.wfile = self.connection.makefile("wb")
        self.host = host
        self.close_connection = False
        while not self.close_connection:
            self.handle_one_request()

    def do_GET(self):
        url = urlsplit(self.path)
        if self.host is None:
            self.send_error(502, "Not in the walk's world")
            return
        if self.host == "api.deezer.com":
            kind, body = "application/json", json.dumps(self.catalogue.answer(url.path, parse_qs(url.query))).encode()
        else:
            n = sum(url.path.encode())
            kind, body = "image/png", audio.png(1000, (60 + n % 120, 50 + n * 7 % 120, 70 + n * 13 % 120))
        self.send_response(200)
        self.send_header("content-type", kind)
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
        self.wfile.flush()



class Server(ThreadingHTTPServer):
    # HTTPServer looks its own address up by name when it starts, which takes a Mac half a minute.
    def server_bind(self):
        TCPServer.server_bind(self)
        self.server_name, self.server_port = self.server_address


def main():
    catalogue, cert, key = sys.argv[1:4]
    port = int(sys.argv[4]) if len(sys.argv) > 4 else 7480
    Handler.catalogue = Catalogue(catalogue)
    Handler.tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    Handler.tls.load_cert_chain(cert, key)
    Server(("127.0.0.1", port), Handler).serve_forever()


if __name__ == "__main__":
    main()

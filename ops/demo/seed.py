#!/usr/bin/env python3
"""Наполнить демо-сервер: медиатеки, а у appreview — начатое, список, оценки и плейлист. Гости получают их копию.

На сервере в ~/dalycinema-demo после fetch.py: ./seed.py, затем ./reset.sh snapshot. Повторный запуск ничего не удваивает.
"""
import http.cookiejar, json, os, sys, time, urllib.error, urllib.request
from pathlib import Path

env = dict(l.split("=", 1) for l in (Path(__file__).resolve().parent / ".env").read_text().split("\n") if "=" in l)
BASE = os.environ.get("BASE", f"https://{env['SITE_ADDRESS']}")


def client():
    jar = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(http.cookiejar.CookieJar()))

    def call(method, path, body=None):
        req = urllib.request.Request(BASE + path, method=method, data=None if body is None else json.dumps(body).encode(),
                                     headers={"content-type": "application/json", "origin": BASE, "user-agent": "dalycinema-demo/1.0"})
        try:
            with jar.open(req, timeout=60) as r:
                text = r.read()
        except urllib.error.HTTPError as e:
            sys.exit(f"{method} {path}: {e.code} {e.read().decode()[:300]}")
        return json.loads(text) if text else None

    return call


admin = client()
admin("POST", "/api/auth/password", {"password": env["DALYCINEMA_ADMIN_PASSWORD"]})
admin("PATCH", "/api/admin/settings", {"serverName": "DalyCinema Demo", "metadataLang": "en"})
have = {l["path"]: l["id"] for l in admin("GET", "/api/admin/libraries")}
for name, kind, path in [("Movies", "movies", "/media/Movies"), ("Series", "series", "/media/Series")]:
    if path not in have:
        have[path] = admin("POST", "/api/admin/libraries", {"name": name, "kind": kind, "path": path})["id"]
for id in have.values():
    admin("POST", f"/api/admin/libraries/{id}/scan")

films = json.loads((Path(__file__).resolve().parent / "films.json").read_text())
want = {x["title"] for x in films["movies"] + films["series"]}
guest = client()
guest("POST", "/api/auth/local", {"login": "appreview", "password": env["DEMO_REVIEW_PASSWORD"], "name": "seed", "platform": "web"})
for _ in range(90):
    ids = {t["title"]: t["id"] for t in guest("GET", "/api/titles?limit=100")["items"]}
    if want <= ids.keys():
        break
    time.sleep(2)
else:
    sys.exit(f"не появились: {want - ids.keys()}")

guest("PATCH", "/api/me/settings", {"audioLangs": ["en", "orig"], "subtitleLang": "en"})
for title in ["Sprite Fright", "Charge", "Elephants Dream"]:
    guest("PUT", f"/api/titles/{ids[title]}/list")
for title, score in [("Big Buck Bunny", 9), ("Spring", 10), ("Wing It!", 8)]:
    guest("PUT", f"/api/titles/{ids[title]}/watched", {"watched": True})
    guest("PUT", f"/api/titles/{ids[title]}/score", {"score": score})

caps = {"platform": "web", "video": ["h264"], "audio": ["aac"], "containers": ["mp4"], "hdr": False, "maxHeight": 1080, "maxChannels": 2, "ass": True}


def begin(title, ms, episode=None):
    s = guest("POST", "/api/playback", {"titleId": ids[title], "episodeId": episode, "caps": caps})
    guest("POST", f"/api/playback/{s['id']}/progress", {"positionMs": ms, "state": "playing"})
    guest("DELETE", f"/api/playback/{s['id']}")


begin("Tears of Steel", 250_000)
begin("Cosmos Laundromat", 160_000)
episodes = guest("GET", f"/api/titles/{ids['Caminandes']}/episodes?season=1")
guest("PUT", f"/api/titles/{ids['Caminandes']}/watched", {"watched": True, "episodeId": episodes[0]["id"]})
begin("Caminandes", 60_000, episodes[1]["id"])
begin("Sintel", 330_000)

if not any(p["title"] == "Short film night" for p in guest("GET", "/api/playlists")):
    guest("POST", "/api/playlists", {"title": "Short film night", "description": "An hour of open movies, back to back.", "items": [{"titleId": ids[t]} for t in ["Wing It!", "Spring", "Charge", "Sprite Fright", "Sintel"]]})
print(f"наполнено: {len(ids)} тайтлов, {len(episodes)} серии")

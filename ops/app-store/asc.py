"""App Store Connect API по ключу из ~/.appstoreconnect/dalycinema.env. Ключ и токен никуда не печатаются."""
import base64, json, subprocess, sys, time, urllib.error, urllib.request
from pathlib import Path

HOME = Path.home() / ".appstoreconnect"
BUNDLE = "rest.daly.cinema"
LOCALES = {"en": "en-US", "ru": "ru", "uk": "uk"}
env = dict(l.removeprefix("export ").split("=", 1) for l in (HOME / "dalycinema.env").read_text().splitlines() if "=" in l and not l.startswith("#"))
env = {k.strip(): v.strip().strip("\"'") for k, v in env.items()}
b64 = lambda x: base64.urlsafe_b64encode(x).rstrip(b"=").decode()


def token():
    now = int(time.time())
    text = ".".join(b64(json.dumps(x).encode()) for x in ({"alg": "ES256", "kid": env["ASC_KEY_ID"], "typ": "JWT"},
                                                          {"iss": env["ASC_ISSUER_ID"], "iat": now, "exp": now + 900, "aud": "appstoreconnect-v1"}))
    der = subprocess.run(["openssl", "dgst", "-sha256", "-sign", str(HOME / "private_keys" / f"AuthKey_{env['ASC_KEY_ID']}.p8")],
                         input=text.encode(), capture_output=True, check=True).stdout
    raw, i = b"", 2
    for _ in range(2):
        n = der[i + 1]
        raw += int.from_bytes(der[i + 2:i + 2 + n], "big").to_bytes(32, "big")
        i += 2 + n
    return text + "." + b64(raw)


BEARER = token()


class Refused(Exception):
    pass


def api(method, path, body=None, tries=4):
    r = urllib.request.Request("https://api.appstoreconnect.apple.com" + path, method=method, data=body and json.dumps({"data": body}).encode(),
                               headers={"Authorization": "Bearer " + BEARER, "Content-Type": "application/json"})
    try:
        with urllib.request.urlopen(r, timeout=60) as x:
            text = x.read()
    except urllib.error.HTTPError as e:
        # Свои временные сбои Apple отдаёт как 5xx: тот же запрос со второго раза проходит
        if e.code >= 500 and tries > 1:
            time.sleep(3)
            return api(method, path, body, tries - 1)
        try:
            why = "; ".join(str(x.get("detail") or x["title"]) for x in json.loads(e.read())["errors"])
        except ValueError:
            why = "без пояснения"
        raise Refused(f"{method} {path.split('?')[0]}: {e.code} {why}") from None
    return json.loads(text).get("data") if text else None


def one(kind, id, attributes, **links):
    d = {"type": kind, "attributes": attributes} | ({"id": id} if id else {})
    if links:
        d["relationships"] = {k: {"data": {"type": t, "id": i}} for k, (t, i) in links.items()}
    return d


def app(bundle):
    found = [a for a in api("GET", f"/v1/apps?filter[bundleId]={bundle}") if a["attributes"]["bundleId"] == bundle]
    return found[0]["id"] if found else sys.exit(f"в App Store Connect нет записи {bundle}: её создают на сайте")


def draft(me):
    """Версии, которые ещё можно править: платформа → номер"""
    return {v["attributes"]["platform"]: v["id"] for v in api("GET", f"/v1/apps/{me}/appStoreVersions?limit=20")
            if v["attributes"]["appVersionState"] in ("PREPARE_FOR_SUBMISSION", "DEVELOPER_REJECTED", "REJECTED", "METADATA_REJECTED")}

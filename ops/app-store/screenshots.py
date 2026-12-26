#!/usr/bin/env python3
"""Загрузить снимки в App Store Connect. Прежние снимки той же платформы, языка и размера заменяются.

  ./screenshots.py <папка> [--check]    <папка>/<en|ru|uk>/<IOS|MAC_OS|TV_OS|VISION_OS>/01-имя.png — порядок по имени, до 10 на размер

Размер экрана узнаётся по самой картинке. --check только проверяет файлы.
"""
import hashlib, struct, sys, time, urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from asc import BUNDLE, LOCALES, api, app, draft, one

KINDS = {"IOS": {(1320, 2868): "APP_IPHONE_67", (1206, 2622): "APP_IPHONE_61", (2064, 2752): "APP_IPAD_PRO_3GEN_129",
                 # Duo: внешний экран и внутренний — в одном наборе
                 (1398, 2034): "APP_IPHONE_DUO", (2007, 2853): "APP_IPHONE_DUO"},
         "MAC_OS": {(2880, 1800): "APP_DESKTOP", (2560, 1600): "APP_DESKTOP"},
         "TV_OS": {(3840, 2160): "APP_APPLE_TV", (1920, 1080): "APP_APPLE_TV"},
         "VISION_OS": {(3840, 2160): "APP_APPLE_VISION_PRO"}}


def kind(platform, f):
    head = f.read_bytes()[:26]
    if head[:8] != b"\x89PNG\r\n\x1a\n":
        sys.exit(f"{f}: нужен PNG")
    w, h, _, color = struct.unpack(">IIBB", head[16:26])
    if color in (4, 6):
        sys.exit(f"{f}: есть прозрачность, Apple такое не принимает")
    turned = platform == "IOS" and w > h
    return KINDS[platform].get((h, w) if turned else (w, h)) or sys.exit(f"{f}: размер {w}×{h} не подходит")


def upload(shots, f):
    data = f.read_bytes()
    s = api("POST", "/v1/appScreenshots", one("appScreenshots", None, {"fileName": f.name, "fileSize": len(data)}, appScreenshotSet=("appScreenshotSets", shots)))
    for op in s["attributes"]["uploadOperations"]:
        part = data[op["offset"]:op["offset"] + op["length"]]
        urllib.request.urlopen(urllib.request.Request(op["url"], method=op["method"], data=part, headers={h["name"]: h["value"] for h in op["requestHeaders"]}), timeout=120).close()
    api("PATCH", f"/v1/appScreenshots/{s['id']}", one("appScreenshots", s["id"], {"uploaded": True, "sourceFileChecksum": hashlib.md5(data).hexdigest()}))
    for _ in range(60):
        state = api("GET", f"/v1/appScreenshots/{s['id']}")["attributes"]["assetDeliveryState"]
        if state["state"] == "COMPLETE":
            return s["id"]
        if state["state"] == "FAILED":
            sys.exit(f"{f}: Apple не принял: {state['errors']}")
        time.sleep(2)
    sys.exit(f"{f}: Apple так и не обработал снимок")


root, plan = Path(sys.argv[1]), {}
for lang in LOCALES:
    for platform in KINDS:
        for f in sorted((root / lang / platform).glob("*.png")):
            plan.setdefault((platform, lang), {}).setdefault(kind(platform, f), []).append(f)
for (platform, lang), sets in plan.items():
    for k, files in sets.items():
        print(f"{platform} {lang} {k}: {len(files)}")
        if len(files) > 10:
            sys.exit("не больше 10 на размер")
if not plan:
    sys.exit("снимков нет")
if "--check" in sys.argv:
    sys.exit()

versions = draft(app(BUNDLE))
for (platform, lang), sets in plan.items():
    locale = next(x["id"] for x in api("GET", f"/v1/appStoreVersions/{versions[platform]}/appStoreVersionLocalizations") if x["attributes"]["locale"] == LOCALES[lang])
    old = {x["attributes"]["screenshotDisplayType"]: x["id"] for x in api("GET", f"/v1/appStoreVersionLocalizations/{locale}/appScreenshotSets")}
    for k, files in sets.items():
        if k in old:
            api("DELETE", f"/v1/appScreenshotSets/{old[k]}")
        shots = api("POST", "/v1/appScreenshotSets", one("appScreenshotSets", None, {"screenshotDisplayType": k}, appStoreVersionLocalization=("appStoreVersionLocalizations", locale)))["id"]
        with ThreadPoolExecutor(4) as pool:
            ids = list(pool.map(lambda f: upload(shots, f), files))
        # Загружаются вперемешку, поэтому порядок задаём отдельно
        api("PATCH", f"/v1/appScreenshotSets/{shots}/relationships/appScreenshots", [{"type": "appScreenshots", "id": i} for i in ids])
        print(f"загружено: {platform} {lang} {k}, {len(ids)}")

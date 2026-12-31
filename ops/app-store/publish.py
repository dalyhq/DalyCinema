#!/usr/bin/env python3
"""Заполнить страницу DalyCinema в App Store Connect из listing.md и review-notes.md. На проверку не отправляет.

  ./publish.py [IOS MAC_OS TV_OS VISION_OS]    ключ и номера — ~/.appstoreconnect/dalycinema.env (ASC_KEY_ID, ASC_ISSUER_ID,
                                               ASC_OWNER — имя для строки об авторских правах)

Без имён — IOS, MAC_OS и TV_OS: Vision Pro называют прямо, чтобы его страница не завелась раньше сборки. Описание у него своё,
«### vision» в listing.md.

Запись приложения сначала создают на сайте: в API этого нет. Контакты для проверки берутся из уже выпущенного
приложения той же учётной записи (CONTACT_FROM=<bundle id>), пароль демо — из переменной DEMO_REVIEW_PASSWORD.
"""
import json, os, re, sys
from datetime import date
from pathlib import Path
from asc import BUNDLE, LOCALES, api, app, draft, env, one

HERE, SITE = Path(__file__).resolve().parent, "https://cinema.daly.rest"
AGE = dict.fromkeys(["alcoholTobaccoOrDrugUseOrReferences", "contests", "gamblingSimulated", "gunsOrOtherWeapons", "medicalOrTreatmentInformation",
                     "sexualContentGraphicAndNudity", "sexualContentOrNudity", "matureOrSuggestiveThemes", "violenceRealistic",
                     "violenceRealisticProlongedGraphicOrSadistic"], "NONE")
AGE |= {"violenceCartoonOrFantasy": "INFREQUENT_OR_MILD", "horrorOrFearThemes": "INFREQUENT_OR_MILD", "profanityOrCrudeHumor": "INFREQUENT_OR_MILD",
        "gambling": False, "unrestrictedWebAccess": False, "lootBox": False, "advertising": False, "ageAssurance": False,
        "healthOrWellnessTopics": False, "datingAndRelationships": False, "sharedLocation": False, "parentalControls": True,
        # Чат и свои стикеры есть; ленты, которая разносит чужое многим, — нет
        "messagingAndChat": True, "userGeneratedContent": True, "socialMedia": False,
        # Что лежит в библиотеке, решает её хозяин, поэтому не ниже 13+
        "ageRatingOverrideV2": "THIRTEEN_PLUS"}

def texts():
    body = (HERE / "listing.md").read_text()
    return {LOCALES[l]: dict((k, v.strip()) for k, v in re.findall(r"^### (\w+)\n(.*?)(?=^### |\Z)", t, re.S | re.M))
            for l, t in re.findall(r"^## (en|ru|uk)\n(.*?)(?=^## |\Z)", body, re.S | re.M)}


# Apple TV ссылок не открывает: политика показывается текстом. Берём её с сайта, чтобы тексты не разошлись
def policy(locale):
    p = json.loads((HERE / f"../../locales/{locale.split('-')[0]}/site.json").read_text())["legal"]["privacy"]
    parts = ["\n\n".join(v.values()) for v in p.values() if isinstance(v, dict)]
    return "\n\n".join([p["title"], p["lead"], *parts]) + " https://daly.rest"


def upsert(kind, path, parent, values, make):
    """Переводы: какие есть — обновить, каких нет — завести."""
    have = {x["attributes"]["locale"]: x["id"] for x in api("GET", path)}
    for locale, t in values.items():
        a = make(locale, t)
        if locale in have:
            api("PATCH", f"/v1/{kind}/{have[locale]}", one(kind, have[locale], a))
        else:
            api("POST", f"/v1/{kind}", one(kind, None, {"locale": locale, **a}, **parent))


me, words = app(BUNDLE), texts()
lang = lambda l: "?lang=" + l.split("-")[0]
info = next(i for i in api("GET", f"/v1/apps/{me}/appInfos") if i["attributes"].get("state") != "READY_FOR_DISTRIBUTION")
if info["attributes"].get("state") in ("WAITING_FOR_REVIEW", "IN_REVIEW"):
    # Сведения общие для всех платформ: пока одна на проверке, другую заводим, их не трогая
    print("общие сведения на проверке: оставлены как есть")
else:
    info = info["id"]
    api("PATCH", f"/v1/apps/{me}", one("apps", me, {"contentRightsDeclaration": "USES_THIRD_PARTY_CONTENT"}))
    upsert("appInfoLocalizations", f"/v1/appInfos/{info}/appInfoLocalizations", {"appInfo": ("appInfos", info)}, words,
           lambda l, t: {"name": t["name"], "subtitle": t["subtitle"], "privacyPolicyUrl": f"{SITE}/privacy{lang(l)}", "privacyPolicyText": policy(l)})
    api("PATCH", f"/v1/appInfos/{info}", {"type": "appInfos", "id": info, "relationships": {
        "primaryCategory": {"data": {"type": "appCategories", "id": "ENTERTAINMENT"}}, "secondaryCategory": {"data": {"type": "appCategories", "id": "PHOTO_AND_VIDEO"}}}})
    age = api("GET", f"/v1/appInfos/{info}/ageRatingDeclaration")["id"]
    api("PATCH", f"/v1/ageRatingDeclarations/{age}", one("ageRatingDeclarations", age, AGE))
    print("сведения, категории и возраст заполнены")

contact = {}
if source := os.environ.get("CONTACT_FROM"):
    for v in api("GET", f"/v1/apps/{app(source)}/appStoreVersions?limit=5"):
        d = api("GET", f"/v1/appStoreVersions/{v['id']}/appStoreReviewDetail")
        if d:
            contact = {k: d["attributes"][k] for k in ("contactFirstName", "contactLastName", "contactPhone", "contactEmail")}
            break
notes = (HERE / "review-notes.md").read_text().split("\n---\n", 1)[1].strip()
VISION = """

APPLE VISION PRO
- Sign in and use the app exactly as on iPad.
- The cinema: start a film, open the environments menu in the player controls and choose "Cinema". Turn the Digital Crown to leave.
- "From the start" and "Watch together" are in the player's Info tab; the seat in the cinema is in its Settings tab.
- Room chat opens in a window next to the film. Picture enhancement, Picture in Picture and AirPlay are not on this platform."""
have = draft(me)
number = os.environ.get("VERSION", "1.0")
out = {v["attributes"]["platform"] for v in api("GET", f"/v1/apps/{me}/appStoreVersions?limit=50")
       if v["attributes"]["appVersionState"] in ("READY_FOR_DISTRIBUTION", "REPLACED_WITH_NEW_VERSION")}
for platform in sys.argv[1:] or ["IOS", "MAC_OS", "TV_OS"]:
    about = {"versionString": number, "copyright": f"{date.today().year} {env['ASC_OWNER']}", "releaseType": "MANUAL"}
    if platform in have:
        v = have[platform]
        api("PATCH", f"/v1/appStoreVersions/{v}", one("appStoreVersions", v, about))
    else:
        v = api("POST", "/v1/appStoreVersions", one("appStoreVersions", None, {"platform": platform, **about}, app=("apps", me)))["id"]
    # «Что нового» у первого выпуска не бывает: Apple его не принимает
    news = {} if platform not in out else {"whatsNew": "tvnews" if platform == "TV_OS" else "whatsnew"}
    upsert("appStoreVersionLocalizations", f"/v1/appStoreVersions/{v}/appStoreVersionLocalizations", {"appStoreVersion": ("appStoreVersions", v)}, words,
           lambda l, t: {"description": t["vision" if platform == "VISION_OS" else "description"], "keywords": t["keywords"], "promotionalText": t["promo"],
                         "supportUrl": f"{SITE}/support{lang(l)}", "marketingUrl": SITE, **{k: t[v] for k, v in news.items()}})
    detail = {**contact, "demoAccountName": "appreview", "demoAccountRequired": True, "notes": notes + (VISION if platform == "VISION_OS" else "")}
    if p := os.environ.get("DEMO_REVIEW_PASSWORD"):
        detail["demoAccountPassword"] = p
    old = api("GET", f"/v1/appStoreVersions/{v}/appStoreReviewDetail")
    if old:
        api("PATCH", f"/v1/appStoreReviewDetails/{old['id']}", one("appStoreReviewDetails", old["id"], detail))
    else:
        api("POST", "/v1/appStoreReviewDetails", one("appStoreReviewDetails", None, detail, appStoreVersion=("appStoreVersions", v)))
    print(f"{platform}: версия {number}, тексты на {len(words)} языках, заметка для проверки")

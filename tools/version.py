#!/usr/bin/env python3
"""Одна версия на сервер и все приложения, один адрес репозитория.

  tools/version.py                      — какая сейчас
  tools/version.py 1.3.0                — поставить везде
  tools/version.py --check [1.3.0]      — всё ли совпадает (и та ли это версия): проверяет CI
  tools/version.py --repo owner/name    — репозиторий переехал: поправить ссылки и имя образа
"""
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
V = r"\d+(?:\.\d+){1,2}"
# Файл и место версии в нём: группа 1 остаётся, за ней идёт версия
PLACES = [
    ("Cargo.toml", rf'(\[workspace\.package\]\nversion = "){V}'),
    ("apps/android/app/build.gradle.kts", rf'(versionName = "){V}'),
    ("apps/windows/App/App.csproj", rf"(<Version [^>]*>){V}"),
    ("apps/apple/project.yml", rf'(MARKETING_VERSION: "){V}'),
    ("infra/dokploy/docker-compose.yml", rf"(image: ghcr\.io/[^/]+/dalycinema:){V}"),
    ("infra/dokploy/meta.json", rf'("version": "){V}'),
]
# Где назван репозиторий. Каталог плагинов — другой: DalyCinema-plugins сюда не относится
LINKED = ["Cargo.toml", "README.md", "README.ru.md", "README.uk.md", "install.sh", "docs/self-hosting.md", "docs/self-hosting.ru.md", "docs/self-hosting.uk.md", "infra/selfhost/docker-compose.yml",
          "infra/dokploy/docker-compose.yml", "infra/dokploy/meta.json", "infra/dokploy/template.toml", ".github/ISSUE_TEMPLATE/config.yml", "CHANGELOG.md"]


def read(name):
    return (ROOT / name).read_text(encoding="utf8")


def repo():
    return re.search(r'repository = "https://github\.com/([\w.-]+/[\w.-]+)"', read("Cargo.toml"))[1]


def versions():
    out = {}
    for name, place in PLACES:
        found = re.findall(place.replace(V, f"({V})"), read(name))
        out[name] = {f[1] for f in found} or {"не найдена"}
    return out


def rebuild():
    subprocess.run([ROOT / "infra/dokploy/build.sh"], check=True)


def main(args):
    now = versions()
    if not args:
        print(next(iter(now["Cargo.toml"])))
    elif args[0] == "--check":
        want = {args[1]} if len(args) > 1 else now["Cargo.toml"]
        bad = [f"{name}: {', '.join(v)}, а нужна {', '.join(want)}" for name, v in now.items() if v != want]
        lock = re.search(rf'name = "dalycinema-server"\nversion = "({V})"', read("Cargo.lock"))[1]
        bad += [f"Cargo.lock: {lock}"] if {lock} != want else []
        name = repo()
        image = f"ghcr.io/{name.split('/')[0].lower()}/dalycinema"
        for f in LINKED:
            text = read(f) if (ROOT / f).exists() else ""
            bad += [f"{f}: ссылка на {x}" for x in set(re.findall(r"github(?:usercontent)?\.com/([\w-]+/DalyCinema)\b(?!-)", text, re.I)) if x != name]
            bad += [f"{f}: образ {x}" for x in set(re.findall(r"ghcr\.io/[\w-]+/dalycinema", text)) if x != image]
        if f"REPO={name}\n" not in read("install.sh"):
            bad.append("install.sh: другой REPO")
        print("\n".join(bad) or f"версия {', '.join(want)}, репозиторий {name}")
        return bool(bad)
    elif args[0] == "--repo":
        old, new = repo(), args[1]
        if not re.fullmatch(r"[\w-]+/[\w.-]+", new):
            sys.exit("нужно owner/name")
        for f in LINKED:
            if (ROOT / f).exists():
                text = re.sub(rf"{re.escape(old)}\b(?!-)", new, read(f))
                text = text.replace(f"ghcr.io/{old.split('/')[0].lower()}/dalycinema", f"ghcr.io/{new.split('/')[0].lower()}/dalycinema")
                (ROOT / f).write_text(text, encoding="utf8")
        rebuild()
        print(f"{old} → {new}")
    elif re.fullmatch(V, args[0]):
        for name, place in PLACES:
            (ROOT / name).write_text(re.sub(place, rf"\g<1>{args[0]}", read(name)), encoding="utf8")
        rebuild()
        for d in (ROOT, ROOT / "examples/plugins"):
            subprocess.run(["cargo", "update", "--workspace", "--offline", "--quiet"], cwd=d, check=True)
        print(f"версия {args[0]}")
    else:
        sys.exit(__doc__)


sys.exit(main(sys.argv[1:]))

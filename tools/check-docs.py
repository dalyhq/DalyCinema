#!/usr/bin/env python3
"""Документация на трёх языках: у файла.md есть .ru.md и .uk.md с теми же разделами и примерами, а ссылки ведут туда, где что-то есть."""
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TRANSLATED = ["README", "CHANGELOG", "CONTRIBUTING", "SECURITY", "docs/self-hosting", "docs/library", "docs/plugins", "docs/api", "docs/conventions", "locales/README"]
FENCE = re.compile(r"^( *)(```|~~~).*?^\1\2 *$", re.M | re.S)


def anchors(text):
    out = set()
    for title in re.findall(r"^#{1,6} +(.+?) *$", FENCE.sub("", text), re.M):
        title = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", title).lower()
        slug, k = re.sub(r"[^\w\- ]", "", title).replace(" ", "-"), 0
        while (name := slug if not k else f"{slug}-{k}") in out:
            k += 1
        out.add(name)
    return out | set(re.findall(r'(?:id|name)="([^"]+)"', text))


def shape(text):
    levels = [len(x) for x in re.findall(r"^(#{1,6}) ", FENCE.sub("", text), re.M)]
    return {"разделы": levels, "блоки кода": len(FENCE.findall(text)), "строки таблиц": len(re.findall(r"^\|", FENCE.sub("", text), re.M))}


bad = []
for name in TRANSLATED:
    files = {x: ROOT / f"{name}{x}.md" for x in ("", ".ru", ".uk")}
    missing = [str(f.relative_to(ROOT)) for f in files.values() if not f.exists()]
    if missing:
        bad.append(f"нет {', '.join(missing)}")
        continue
    # У README свой состав на каждом языке: сверяются только разделы
    want = shape(files[""].read_text("utf8"))
    for x in (".ru", ".uk"):
        have = shape(files[x].read_text("utf8"))
        bad += [f"{name}{x}.md: {what} не как в {name}.md ({have[what]} и {want[what]})" for what in want if have[what] != want[what] and (name != "README" or what == "разделы")]

for file in subprocess.run(["git", "ls-files", "-co", "--exclude-standard", "*.md"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.split("\n"):
    path = ROOT / file
    if not file or not path.exists():
        continue
    text = FENCE.sub("", path.read_text("utf8"))
    text = re.sub(r"`[^`\n]*`", "", text)
    for link in re.findall(r"\]\(([^)\s]+)\)", text) + re.findall(r'(?:href|src)="([^"]+)"', text):
        if re.match(r"[a-z][\w+.-]*:|//|/", link):
            continue
        target, _, anchor = link.partition("#")
        to = (path.parent / target).resolve() if target else path
        if not to.exists():
            bad.append(f"{file}: нет {link}")
        elif anchor and to.suffix == ".md" and anchor not in anchors(to.read_text("utf8")):
            bad.append(f"{file}: нет раздела {link}")
print("\n".join(bad) or f"документация: {len(TRANSLATED)} текстов на трёх языках, ссылки целы")
sys.exit(bool(bad))

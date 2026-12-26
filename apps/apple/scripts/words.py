#!/usr/bin/env python3
"""Слова приложений. Ключ — русская фраза из кода, переводы — locales/<язык>/apps.json в корне репозитория.

  scripts/words.py            — проверить: всё русское в коде завёрнуто в L(…) и переведено, лишнего в словарях нет
  scripts/words.py build      — собрать из словарей языки приложения: Shared/Languages/<язык>.lproj (запускают xcodegen и каждая сборка)
  scripts/words.py missing    — что ещё не переведено, в JSON
  scripts/words.py prune      — убрать из словарей то, чего в коде больше нет
  scripts/words.py add <файл> — дописать переводы: {"фраза": {"en": "…", "uk": "…"}}

Словарь общий с приложениями для Android и Windows: там фраза пишется сразу с подстановками — L("Осталось %@", …).
"""
import json, plistlib, re, shutil, sys
from pathlib import Path

HOME = Path(__file__).resolve().parent.parent
LOCALES = HOME.parent.parent / "locales"
OUT = HOME / "Shared/Languages"
# На этих языках переведено всё, остальным недостающее даёт английский
WHOLE = ("en", "uk")
CYR = re.compile("[А-Яа-яЁёІіЇїЄєҐґ]")


def sources():
    for d in ("Shared", "iOS", "iOS-macOS", "macOS", "tvOS", "TopShelf", "visionOS"):
        for f in sorted((HOME / d).rglob("*.swift")):
            if not f.name.startswith("Mock"):  # встроенные данные для проверок
                yield f


class Literal:
    """Строка из кода. `key` — фраза с %@ на месте подстановок, `inner` — строки внутри подстановок."""
    def __init__(self, start):
        self.start, self.end, self.key, self.inner = start, start, "", []


def literals(s, i=0, stop=None):
    """Строки кода с позиции i; со `stop` — до закрывающей скобки подстановки. Возвращает (строки, где остановились)."""
    out, depth = [], 0
    while i < len(s):
        c = s[i]
        if s.startswith("//", i):
            i = s.find("\n", i) if "\n" in s[i:] else len(s)
        elif s.startswith("/*", i):
            i = s.index("*/", i) + 2
        elif c == "/" and re.search(r"(?:\(|\bof:)\s*$", s[max(0, i - 40):i]) and (x := re.match(r"/(?! )(?:\\.|[^/\\\n])+/", s[i:])):
            i += x.end()  # /регулярное выражение/: кавычки внутри — не строка
        elif c == "#" and re.match(r'#+"', s[i:]):
            fence = re.match(r"#+", s[i:])[0]
            i = s.index('"' + fence, i + len(fence) + 1) + 1 + len(fence)
        elif c == '"':
            one = literal(s, i)
            out.append(one)
            i = one.end
        else:
            depth += (c == "(") - (c == ")")
            if stop and depth < 0:
                return out, i + 1
            i += 1
    return out, i


ESCAPES = {"n": "\n", "t": "\t", '"': '"', "\\": "\\", "0": "\0", "'": "'"}


def literal(s, i):
    x = Literal(i)
    quote = '"""' if s.startswith('"""', i) else '"'
    i += len(quote)
    while not s.startswith(quote, i):
        if s.startswith("\\(", i):
            begin = i + 2
            inner, i = literals(s, begin, stop=True)
            # Неразрывный пробел — не подстановка, а часть фразы
            if s[begin:i - 1] in ("Format.nb", "nb"):
                x.key += " "
            else:
                x.inner += inner
                x.key += "%@"
        elif s.startswith("\\u{", i):
            e = s.index("}", i)
            x.key += chr(int(s[i + 3:e], 16))
            i = e + 1
        elif s[i] == "\\":
            x.key += ESCAPES.get(s[i + 1], "")
            i += 2
        else:
            x.key += "%%" if s[i] == "%" else s[i]
            i += 1
    x.end = i + len(quote)
    x.key = x.key.replace("\u00a0", " ")
    return x


# case movies = "Фильмы", series = "Сериалы": имя переводят там, где показывают, через .local
NAMED = re.compile(r"\bcase \w+ = [^:\n]*$|\bcase [^:\n]*, \w+ = $")


def phrases(s):
    """(строка, как она стоит в коде: L, plural, key, bare)."""
    def walk(list_):
        n = 0
        while n < len(list_):
            x = list_[n]
            before = s[max(0, x.start - 160):x.start]
            three = list_[n:n + 3]
            if CYR.search(x.key) and len(three) == 3 and all(re.fullmatch(r",\s*", s[a.end:b.start]) for a, b in zip(three, three[1:])) \
                    and re.search(r"\b(?:count|plural|forms)\((?:[^\"\n]*,\s*)?$", before):
                yield three[0], "plural", "|".join(t.key for t in three)
                n += 3
                continue
            if CYR.search(x.key) or before.endswith("L("):
                yield x, "L" if before.endswith("L(") else "raw" if NAMED.search(before) else "bare", x.key
            yield from walk(x.inner)
            n += 1
    yield from walk(literals(s)[0])


ANDROID = HOME.parent / "android"


def kotlin(s):
    """То же для Kotlin: подстановки в фразе уже стоят, `$имя` в ней — ошибка."""
    i, found = 0, []
    while i < len(s):
        c = s[i]
        if s.startswith("//", i):
            i = s.find("\n", i) if "\n" in s[i:] else len(s)
        elif s.startswith("/*", i):
            i = s.index("*/", i) + 2
        elif c == "'":
            i = s.index("'", i + (2 if s[i + 1] == "\\" else 1) + (0 if s[i + 1] == "\\" else 1)) + 1
        elif c == '"':
            x, (key, end, hole) = Literal(i), kotlin_string(s, i)
            x.key, x.end = key.replace("\u00a0", " "), end
            found.append((x, hole))
            i = end
        else:
            i += 1
    yield from called(s, found)


def called(s, found):
    """Как строка стоит в коде — для Kotlin и C#: found — пары (строка, есть ли в ней подстановка языка)."""
    n = 0
    while n < len(found):
        x, hole = found[n]
        before = s[max(0, x.start - 160):x.start]
        three = [f[0] for f in found[n:n + 3]]
        if CYR.search(x.key) and len(three) == 3 and all(re.fullmatch(r",\s*", s[a.end:b.start]) for a, b in zip(three, three[1:])) and re.search(r"\b(?:[cC]ount|[pP]lural)\((?:[^\"\n]*,\s*)?$", before):
            yield x, "plural", "|".join(t.key for t in three)
            n += 3
            continue
        wrapped = re.search(r"\bL\($", before)
        if wrapped and not (hole and "%@" not in x.key and not CYR.search(x.key)):
            yield x, "bare" if hole else "L", x.key
        elif CYR.search(x.key) and not re.search(r"\b(?:error|require|check|Log\.\w|\w*Exception|Debug\.\w+)\((?:\"[^\"]*\", )?$", before):
            head = s.rfind("enum class", 0, x.start)
            inside = head >= 0 and s.count("{", head, x.start) > s.count("}", head, x.start)
            yield x, "raw" if inside else "bare", x.key
        n += 1


WINDOWS = HOME.parent / "windows"


def csharp(s):
    yield from called(s, csharp_strings(s)[0])


def csharp_strings(s, i=0, inside=False):
    """Строки C# с позиции i; inside — до скобки, которая закрывает подстановку. Возвращает (строки, где остановились)."""
    found, depth = [], 0
    while i < len(s):
        c = s[i]
        if s.startswith("//", i) or c == "#" and not s[s.rfind("\n", 0, i) + 1:i].strip():
            i = s.find("\n", i) if "\n" in s[i:] else len(s)
        elif s.startswith("/*", i):
            i = s.index("*/", i) + 2
        elif c == "'":
            i += re.match(r"'(?:\\.[^']*|[^\\])'", s[i:]).end()
        elif c in '$@"' and (m := re.match(r'(\$*@?\$?)("""+|")', s[i:])):
            x, more, hole = csharp_string(s, i, m)
            found += [(x, hole), *more]
            i = x.end
        else:
            depth += (c in "({[") - (c in ")}]")
            if inside and depth < 0:
                return found, i
            i += 1
    return found, i


def csharp_string(s, i, m):
    """Одна строка любого вида — простая, @, $, в тройных кавычках: (строка, строки внутри подстановок, есть ли подстановка)."""
    x, more, hole = Literal(i), [], False
    head, quote = m[1], m[2]
    holes, plain = head.count("$"), "@" in head or len(quote) > 1
    i += m.end()
    while not s.startswith(quote, i) or "@" in head and s.startswith('""', i):
        if "@" in head and s.startswith('""', i):
            x.key, i = x.key + '"', i + 2
        elif holes and len(quote) == 1 and s[i:i + 2] in ("{{", "}}"):
            x.key, i = x.key + s[i], i + 2
        elif holes and s.startswith("{" * holes, i):
            # У $$"""…""" лишние скобки — текст, подстановку открывают последние
            while s.startswith("{" * (holes + 1), i):
                x.key, i = x.key + "{", i + 1
            inner, i = csharp_strings(s, i + holes, inside=True)
            more, hole, x.key, i = more + inner, True, x.key + "%@", i + holes
        elif not plain and s.startswith("\\u", i):
            x.key, i = x.key + chr(int(s[i + 2:i + 6], 16)), i + 6
        elif not plain and s[i] == "\\":
            x.key, i = x.key + ESCAPES.get(s[i + 1], ""), i + 2
        else:
            x.key, i = x.key + s[i], i + 1
    x.end, x.key = i + len(quote), x.key.replace("\u00a0", " ")
    return x, more, hole


def kotlin_string(s, i):
    """Строка с позиции кавычки: (текст, где кончилась, есть ли в ней `$подстановка`)."""
    raw = s.startswith('"""', i)
    i += 3 if raw else 1
    key, hole = "", False
    while not s.startswith('"""' if raw else '"', i):
        if s.startswith("${", i):
            hole, depth, i = True, 1, i + 2
            while depth:
                if s[i] == '"':
                    i = kotlin_string(s, i)[1]
                    continue
                depth += (s[i] == "{") - (s[i] == "}")
                i += 1
        elif s[i] == "$" and re.match(r"[A-Za-z_]", s[i + 1]):
            hole, i = True, i + 1
        elif not raw and s.startswith("\\u", i):
            key, i = key + chr(int(s[i + 2:i + 6], 16)), i + 6
        elif not raw and s[i] == "\\":
            key, i = key + ({"$": "$"} | ESCAPES).get(s[i + 1], ""), i + 2
        else:
            key, i = key + s[i], i + 1
    return key, i + (3 if raw else 1), hole


def tables():
    return {f.parent.name: json.loads(f.read_text()) for f in sorted(LOCALES.glob("*/apps.json"))}


def save(lang, words):
    (LOCALES / lang / "apps.json").write_text(json.dumps(dict(sorted(words.items())), ensure_ascii=False, indent=2) + "\n")


def add(more):
    all_ = tables()
    for k, v in more.items():
        if missing := set(WHOLE) - set(v):
            sys.exit(f"нужны {', '.join(missing)}: {k}")
        for l, x in v.items():
            # Ключи — с обычными пробелами, как их и ищут
            all_[l][k.replace("\u00a0", " ")] = x
    for l, words in all_.items():
        save(l, words)


UNIT = re.compile(r"(%(?:\d\$)?@|\d) (?=(?:min|h|s|ms|sec|GB|MB|Mbps|хв|год|с|мс|ГБ|МБ|Мбіт/с)\b)")


def tidy(lang, s):
    """Число — вместе с единицей, тире и предлог не отрываются от слова. В словарях пробелы обычные."""
    s = UNIT.sub("\\1\u00a0", s).replace(" —", "\u00a0—")
    return re.sub(r"(?<![\w’'])(\w{1,2}) (?=\w|«|%)", "\\1\u00a0", s) if lang == "uk" else s


# Свой случай для нуля и двух (Unicode CLDR). Остальным языкам их не называть: иначе система берёт их для 0 и 2 всегда
ZERO, TWO = {"ar", "cy", "lv"}, {"ar", "br", "cy", "ga", "gd", "he", "sl"}


def cases(lang):
    """Какую из форм «серия|серии|серий» взять, система решает сама: словарь только называет случай."""
    lang = lang.split("-")[0]
    names = ["zero"] * (lang in ZERO) + ["one"] + ["two"] * (lang in TWO) + ["few", "many", "other"]
    return {"n": {"NSStringLocalizedFormatKey": "%#@n@", "n": {
        "NSStringFormatSpecTypeKey": "NSStringPluralRuleType", "NSStringFormatValueTypeKey": "ld", **{c: c for c in names}}}}


def build():
    """Языки приложения. Чего нет в словаре, берётся из английского; русский — сами фразы кода."""
    all_, asks = tables(), permissions()
    for old in OUT.glob("*.lproj"):
        if old.stem != "ru" and old.stem not in all_:
            shutil.rmtree(old)
    for lang, words in {"ru": {}, **all_}.items():
        d = OUT / f"{lang}.lproj"
        d.mkdir(parents=True, exist_ok=True)
        full = {} if lang == "ru" else {**all_["en"], **{k: v for k, v in words.items() if v}}
        files = {"Localizable.strings": {k: tidy(lang, v) for k, v in full.items()}, "InfoPlist.strings": {k: full.get(v, v) for k, v in asks.items()}, "Plurals.stringsdict": cases(lang)}
        for name, body in files.items():
            # То же самое не переписываем: иначе Xcode собирал бы слова заново каждый раз
            if not (d / name).exists() or (d / name).read_bytes() != plistlib.dumps(body):
                (d / name).write_bytes(plistlib.dumps(body))


def permissions():
    """Пояснения к запросам системы записаны в project.yml."""
    return dict(re.findall(r"^\s*(NS\w+UsageDescription): (.+)$", (HOME / "project.yml").read_text(), re.M))


def look():
    need, bare = {p: ["project.yml"] for p in permissions().values()}, []
    for f in sources():
        s = f.read_text()
        for x, how, key in phrases(s):
            at = f"{f.relative_to(HOME)}:{s.count(chr(10), 0, x.start) + 1}"
            if how == "bare":
                bare.append(f"{at}: {key}")
            need.setdefault(key, []).append(at)
    windows = (f for f in WINDOWS.glob("*/**/*.cs") if not {"bin", "obj", "Core.Tests"} & set(f.relative_to(WINDOWS).parts))
    for f in sorted([*ANDROID.glob("*/src/main/kotlin/**/*.kt"), *ANDROID.glob("*/src/quest/kotlin/**/*.kt"), *windows]):
        if f.stem in ("Words", "Checks"):  # сам словарь и самопроверка приложения: фраз для человека в них нет
            continue
        s = f.read_text(encoding="utf-8-sig")
        for x, how, key in (csharp if f.suffix == ".cs" else kotlin)(s):
            at = f"{f.relative_to(HOME.parent)}:{s.count(chr(10), 0, x.start) + 1}"
            if how == "bare":
                bare.append(f"{at}: {key}")
            else:
                need.setdefault(key, []).append(at)
    return need, bare


HOLE = re.compile(r"%(?:(\d)\$)?@")


def broken(key, unit):
    """Подстановки в переводе те же, что в ключе: иначе приложение упадёт или потеряет слово."""
    if "|" in key:
        return False
    n, got = key.count("%@"), HOLE.findall(unit.replace("%%", ""))
    return len(got) != n or (any(got) and sorted(got) != [str(i + 1) for i in range(n)])


if __name__ == "__main__":
    what = sys.argv[1] if len(sys.argv) > 1 else "check"
    if what == "add":
        add(json.loads(Path(sys.argv[2]).read_text()))
    if what == "build":
        sys.exit(build())
    need, bare = look()
    known = tables()
    if what == "prune":
        for l, words in known.items():
            save(l, {k: v for k, v in words.items() if k in need})
        known = tables()
    lost = {k: v for k, v in need.items() if any(k not in known[l] for l in WHOLE)}
    if what == "missing":
        print(json.dumps(lost, ensure_ascii=False, indent=1))
        sys.exit()
    bad = [f"не завёрнуто в L: {b}" for b in bare] + [f"не переведено: {k!r} ({v[0]})" for k, v in lost.items()]
    for l, words in known.items():
        bad += [f"{l}: лишнее в словаре: {k!r}" for k in words if k not in need]
        bad += [f"{l}: подстановки не сходятся: {k!r}" for k, v in words.items() if broken(k, v)]
    print("\n".join(bad[:60]) or f"слова: {len(need)} фраз, " + ", ".join(f"{l} {100 * len(words) // len(need)} %" for l, words in known.items()))
    sys.exit(bool(bad))

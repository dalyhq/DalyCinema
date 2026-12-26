#!/usr/bin/env python3
"""Фразы, которые сервер пишет сам: отказы, причины, названия задач. В коде они по-русски, на другие языки их
переводит ответ (crates/server/src/tell.rs) по словарю locales/<язык>/phrases.json. Ключ — фраза с {} на месте подстановок.

  tools/phrases.py          — проверить: каждая фраза переведена, лишнего нет
  tools/phrases.py missing  — что не переведено, в JSON
"""
import json, re, sys
from pathlib import Path

HOME = Path(__file__).resolve().parent.parent
WHOLE = ("en", "uk")
CYR = re.compile("[А-Яа-яЁё]")
# Здесь русские слова — то, что ищут в чужих названиях, а не то, что говорят человеку
SKIP = ("library/spelling.rs", "library/themes.rs", "library/heading.rs", "library/recommend/find.rs", "indexers/src/parse.rs", "/say.rs", "/tell.rs", "plugin/src/testing.rs")
# То же, но среди обычных фраз: слова для запросов к источникам, имена студий, части названий
NOT = {"дубляж", "{} дубляж", "{} сезон {}", "Так Треба Продакшн", "Цікава Ідея", "(коллекция)", "(колекція)", "коллекция", "колекція", "кино", "Загрузка",
       "запрос отправляют send, text, bytes или json",
       # даты и кодировка чужих форумов: crates/plugin/src/forum.rs
       "ЂЃ‚ѓ„…†‡€‰Љ‹ЊЌЋЏђ‘’“”•–—™љ›њќћџ ЎўЈ¤Ґ¦§Ё©Є«¬­®Ї°±Ііґµ¶·ё№є»јЅѕї", "янв jan січ", "фев feb лют", "мар mar бер", "апр apr кві", "май мая may тра", "июн jun чер", "июл jul лип", "авг aug сер", "сен sep вер", "окт oct жов", "ноя nov лис", "дек dec гру", "сегодня", "сьогодні", "вчера", "вчора"}


def literals(s):
    """(начало, строка) — все строки кода; комментарии пропускаем."""
    i = 0
    while i < len(s):
        c = s[i]
        if s.startswith("//", i):
            i = s.find("\n", i) if "\n" in s[i:] else len(s)
        elif s.startswith("/*", i):
            i = s.index("*/", i) + 2
        elif c == "r" and (m := re.match(r'r(#*)"', s[i:])) and not (i and (s[i - 1].isalnum() or s[i - 1] == "_")):
            end = s.index('"' + m[1], i + len(m[0]))
            i = end + 1 + len(m[1])  # r"…" — выражения и образцы, не фразы
        elif c == "'":
            m = re.match(r"'(\\.[^']*|[^\\'])'", s[i:])
            i += len(m[0]) if m else 1
        elif c == '"':
            j, out = i + 1, ""
            while s[j] != '"':
                if s[j] == "\\":
                    if s[j + 1] == "\n":
                        j += 2
                        while s[j].isspace():
                            j += 1
                        continue
                    if s[j + 1] == "u":
                        e = s.index("}", j)
                        out += chr(int(s[j + 3:e], 16)); j = e + 1
                        continue
                    out += {"n": "\n", "t": "\t"}.get(s[j + 1], s[j + 1]); j += 2
                    continue
                out += s[j]; j += 1
            yield i, out
            i = j + 1
        else:
            i += 1


def plain(t):
    t = t.replace("\u00a0", " ").replace("{{", "\x01").replace("}}", "\x02")
    return re.sub(r"\{[^{}]*\}", "{}", t).replace("\x01", "{").replace("\x02", "}")


def phrases():
    out = {}
    # Названия, записанные в базу миграциями, и готовые источники
    given = re.search(r"const GIVEN[^=]*= \[(.*?)\];", (HOME / "crates/server/src/tell.rs").read_text(), re.S)[1]
    out.update({t: "crates/server/src/tell.rs" for _, t in literals(given)})
    presets = "crates/indexers/src/presets.json"
    out.update({p[k]: presets for p in json.loads((HOME / presets).read_text()) for k in ("name", "description") if CYR.search(p.get(k) or "")})
    for root in ("server", "indexers", "torrents", "taste", "meaning", "plugin"):
        for f in sorted((HOME / "crates" / root / "src").rglob("*.rs")):
            if any(x in str(f) for x in SKIP) or f.name == "tests.rs":
                continue
            s = f.read_text()
            s = re.split(r"\n\s*#\[cfg\(test\)\]\s*\n\s*(?:pub )?mod ", s)[0]
            for at, t in literals(s):
                p = plain(t)
                if CYR.search(p) and len(p) > 1 and p not in NOT and not re.match(r"\s*(SELECT|INSERT|UPDATE|WITH) ", p) and " без был была " not in p:
                    out.setdefault(p, f"{f.relative_to(HOME)}:{s.count(chr(10), 0, at) + 1}")
    return out


def main():
    have, bad = phrases(), 0
    words = {l: json.loads((HOME / f"locales/{l}/phrases.json").read_text()) if (HOME / f"locales/{l}/phrases.json").exists() else {} for l in WHOLE}
    if sys.argv[1:] == ["missing"]:
        print(json.dumps({k: v for k, v in have.items() if any(k not in w for w in words.values())}, ensure_ascii=False, indent=1))
        return 0
    for f in sorted((HOME / "locales").glob("*/phrases.json")):
        l, d = f.parent.name, json.loads(f.read_text())
        faults = [f"лишнее: {k!r}" for k in d if k not in have]
        faults += [f"подстановок {v.count('{}')} вместо {k.count('{}')}: {k!r}" for k, v in d.items() if not re.search(r"\{\d\}", v) and v.count("{}") != k.count("{}")]
        if l in WHOLE:
            faults += [f"не переведено: {k!r} ({at})" for k, at in have.items() if k not in d]
        for x in faults:
            print(f"locales/{l}/phrases.json: {x}")
        bad += len(faults)
    print(f"фразы сервера: {len(have)}, ошибок: {bad}")
    return bad > 0


sys.exit(main())

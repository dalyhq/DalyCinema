#!/usr/bin/env python3
"""Фильмы демо-сервера: скачать из films.json, привести к H.264 и AAC, сделать постеры и описания.

Запускается на сервере в ~/dalycinema-demo: ./fetch.py [название…]. Готовое не перекачивает; постеры и .nfo пишет заново.
Список лицензий — LICENSES.md рядом. ffmpeg берётся из образа кинотеатра.
"""
import html, json, os, shutil, subprocess, sys, tempfile, urllib.request, zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
MEDIA, RAW = HERE / "media", HERE / "raw"
IMAGE = os.environ.get("IMAGE", "dalycinema:demo")
VIDEO = (".mp4", ".mov", ".mkv", ".webm")


def tool(name, *args, out=False):
    """ffmpeg и ffprobe из образа, под своим пользователем: файлы останутся своими."""
    cmd = ["docker", "run", "--rm", "--network=none", "--cpus=4", "-u", f"{os.getuid()}:{os.getgid()}", "-v", f"{HERE}:{HERE}", "--entrypoint", name, IMAGE, *map(str, args)]
    return subprocess.run(cmd, check=True, capture_output=out, text=True).stdout


def download(url, to, mb=None):
    if to.exists():
        return to
    to.parent.mkdir(parents=True, exist_ok=True)
    part = to.with_name(to.name + ".part")
    req = urllib.request.Request(url, headers={"User-Agent": "dalycinema-demo/1.0"})
    with urllib.request.urlopen(req, timeout=60) as r, open(part, "wb") as f:
        shutil.copyfileobj(r, f, 1 << 20)
    size = part.stat().st_size >> 20
    # Другой размер — другой файл: лицензия проверена у того, что в списке
    if mb and abs(size - mb) > max(3, mb * 0.05):
        part.unlink()
        sys.exit(f"{url}: {size} МБ вместо {mb}")
    part.rename(to)
    return to


def source(url, mb, key):
    name = url.rsplit("/", 1)[-1]
    raw = download(url, RAW / f"{key}{'.zip' if name.endswith('.zip') else os.path.splitext(name)[1]}", mb)
    if raw.suffix != ".zip":
        return raw
    with zipfile.ZipFile(raw) as z:
        inside = max((i for i in z.infolist() if i.filename.lower().endswith(VIDEO)), key=lambda i: i.file_size)
        to = RAW / f"{key}{os.path.splitext(inside.filename)[1]}"
        if not to.exists():
            with z.open(inside) as a, open(to.with_name(to.name + ".part"), "wb") as b:
                shutil.copyfileobj(a, b, 1 << 20)
            to.with_name(to.name + ".part").rename(to)
    return to


def video(src, to):
    """Что уже H.264 и AAC — только переложить; остальное сжать. Главное, чтобы любое устройство играло файл как есть."""
    if to.exists():
        return
    to.parent.mkdir(parents=True, exist_ok=True)
    s = json.loads(tool("ffprobe", "-v", "error", "-show_streams", "-of", "json", src, out=True))["streams"]
    v = next(x for x in s if x["codec_type"] == "video")
    a = next((x for x in s if x["codec_type"] == "audio"), {})
    ready = v["codec_name"] == "h264" and v.get("pix_fmt") == "yuv420p" and v["height"] <= 1080
    part = to.with_name("." + to.name + ".part")
    tool("ffmpeg", "-v", "error", "-y", "-i", src, "-map", "0:v:0", "-map", "0:a:0?", "-map_metadata", "-1",
         *(["-c:v", "copy"] if ready else ["-vf", "scale='min(1920,iw)':-2", "-c:v", "libx264", "-preset", "medium", "-crf", "19", "-pix_fmt", "yuv420p"]),
         *(["-c:a", "copy"] if a.get("codec_name") == "aac" else ["-c:a", "aac", "-b:a", "192k", "-ac", "2"]),
         "-metadata:s:a:0", "language=eng", "-movflags", "+faststart", "-f", "mp4", part)
    part.rename(to)


def length(path):
    return float(tool("ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", path, out=True))


def frame(film, at, to, how):
    tool("ffmpeg", "-v", "error", "-y", "-ss", f"{length(film) * at:.2f}", "-i", film, "-frames:v", "1", "-vf", how, "-q:v", "2", to)


# Поля сверху и снизу у широкого кадра вшиты в картинку: без обрезки они попали бы на постер
def bars(film, at):
    log = subprocess.run(["docker", "run", "--rm", "--network=none", "--cpus=4", "-v", f"{HERE}:{HERE}:ro", "--entrypoint", "ffmpeg", IMAGE, "-ss", f"{length(film) * at:.2f}",
                          "-i", str(film), "-t", "4", "-vf", "cropdetect=24:2:0", "-f", "null", "-"], capture_output=True, text=True).stderr
    found = [l.rsplit("crop=", 1)[1].split()[0] for l in log.splitlines() if "crop=" in l]
    return f"crop={found[-1]}," if found else ""


def pictures(x, film, folder):
    cut = bars(film, x["frame"])
    frame(film, x["frame"], folder / "fanart.jpg", f"{cut}scale=1920:1080:force_original_aspect_ratio=increase,crop=1920:1080")
    # Постер: тот же кадр, вырезанный по высоте, внизу название
    lines, size = x["title"].split(" ", 1) if len(x["title"]) > 11 and " " in x["title"] else [x["title"]], 118
    size = min(size, int(880 / (0.62 * max(map(len, lines)))))
    texts = []
    for i, line in enumerate(reversed(lines)):
        (HERE / "raw" / f"line{i}.txt").write_text(line)
        texts.append(f"drawtext=fontfile={HERE}/font.ttf:textfile={HERE}/raw/line{i}.txt:fontcolor=white:fontsize={size}:x=60:y=h-120-{i}*{int(size * 1.08)}-text_h/2-ascent/2:shadowcolor=black@0.55:shadowx=0:shadowy=3")
    x_at = x.get("posterX", 0.5)
    frame(film, x.get("posterFrame", x["frame"]), folder / "poster.jpg",
          f"{cut}scale=1000:1500:force_original_aspect_ratio=increase:flags=lanczos,crop=1000:1500:(iw-1000)*{x_at}:(ih-1500)/2,eq=brightness=-0.04," + ",".join(texts))


def nfo(tag, x, folder, name, extra=""):
    e = lambda v: html.escape(str(v), quote=False)
    many = lambda t, vs: "".join(f"  <{t}>{e(v)}</{t}>\n" for v in vs)
    # Авторство показываем там же, где сам фильм: этого требует лицензия
    by = x.get("license") and f"\n\n© {AUTHOR}, {x['license']}." or ""
    (folder / name).write_text(f'<?xml version="1.0" encoding="UTF-8"?>\n<{tag}>\n  <title>{e(x["title"])}</title>\n  <plot>{e(x["plot"] + by)}</plot>\n'
                               + (f"  <year>{x['year']}</year>\n  <mpaa>{x['mpaa']}</mpaa>\n  <studio>{AUTHOR}</studio>\n" if "year" in x else "")
                               + many("genre", x.get("genres", [])) + many("director", x.get("director", [])) + extra + f"</{tag}>\n")


def subtitles(x, base):
    for lang, url in x.get("subs", {}).items():
        to = base.with_name(f"{base.name}.{lang}.srt")
        download(url, to)
        # Метка порядка байтов посреди файла и пустая строка в начале сбивают разбор
        to.write_bytes(to.read_bytes().replace(b"\xef\xbb\xbf", b"").lstrip())


def licenses(data):
    rows = [(m["title"], m) for m in data["movies"]] + [(f"{s['title']} {e['number']}: {e['title']}", {**e, "home": s["home"], "year": s["year"]}) for s in data["series"] for e in s["episodes"]]
    text = f"""# Фильмы демо-сервера и их лицензии

Все фильмы выпустила {AUTHOR} под лицензиями Creative Commons, которые разрешают показ и распространение, в том числе
коммерческое, при указании авторства. Лицензий с запретом переработки (ND) и коммерческого использования (NC) здесь нет.

Что изменено: файлы переложены в MP4 и при нужде пережаты в H.264 и AAC; постеры и фоны сделаны из кадров самих фильмов.

| Фильм | Лицензия | Страница фильма | Файл |
|---|---|---|---|
"""
    text += "".join(f"| {t} | [{m['license']}]({m['licenseUrl']}) | {m['home']} | {m['url']} |\n" for t, m in rows)
    (HERE / "LICENSES.md").write_text(text)


if __name__ == "__main__":
    data = json.loads((HERE / "films.json").read_text())
    AUTHOR = data["author"]
    licenses(data)
    if "--licenses" in sys.argv:
        sys.exit()
    only = sys.argv[1:]
    RAW.mkdir(exist_ok=True)
    for x in data["movies"]:
        if only and x["title"] not in only:
            continue
        name = f"{x['title']} ({x['year']})"
        folder = MEDIA / "Movies" / name
        film = folder / f"{name}.mp4"
        video(source(x["url"], x["mb"], name), film) if not film.exists() else None
        subtitles(x, film.with_suffix(""))
        pictures(x, film, folder)
        nfo("movie", x, folder, "movie.nfo")
        print("готово:", name, flush=True)
    for s in data["series"]:
        if only and s["title"] not in only:
            continue
        folder = MEDIA / "Series" / f"{s['title']} ({s['year']})"
        for e in s["episodes"]:
            base = folder / "Season 1" / f"{s['title']} S01E{e['number']:02}"
            film = base.with_name(base.name + ".mp4")
            video(source(e["url"], e["mb"], base.name), film) if not film.exists() else None
            frame(film, e["frame"], base.with_name(base.name + "-thumb.jpg"), "scale=1280:-2")
            nfo("episodedetails", e, base.parent, base.name + ".nfo", f"  <season>1</season>\n  <episode>{e['number']}</episode>\n")
        first = folder / "Season 1" / f"{s['title']} S01E{s.get('cover', 3):02}.mp4"
        pictures({"frame": 0.4, **s}, first, folder)
        nfo("tvshow", {**s, "license": s["episodes"][0]["license"]}, folder, "tvshow.nfo")
        print("готово:", s["title"], flush=True)

#!/usr/bin/env python3
"""Собрать, поставить на эмулятор, пройти по шагам и снять экран.

  scripts/droid.py build                       — только сборка (по очереди с соседними копиями: память одна)
  scripts/droid.py <phone|tablet|tv> [настройки] [шаги…]

Настройки: `ключ=значение` — то, что принимает MainActivity (tab=list, open=title:saito, lang=uk),
`port=4650` — порт мока, `flags="role=viewer,old=1"` — сценарий мока, `keep` — не перезапускать приложение.
Шаги по порядку:
  shot:имя        снимок в $DROID_OUT (по умолчанию build/shots) — печатает путь
  tap:Текст       нажать на то, где написано это (или x,y в точках снимка); long:Текст — долгое нажатие
  swipe:up|down|left|right · scroll:Текст (листать вниз, пока не появится) · wait:секунды
  twice:x,y (двойное) · drag:x1,y1,x2,y2,мс (вести пальцем; снимок по пути — drag:…+имя) · state (что играет, картинка в картинке)
  text:строка · key:BACK (любой KEYCODE_…; на телевизоре DPAD_DOWN, DPAD_CENTER; key:DPAD_RIGHT,3) · hold:DPAD_CENTER — долго
  turn:side|up    положить экран на бок или вернуть · tree — вывести, что на экране (текст и рамки)
  close · start   свернуть и убить процесс, как это делает система · открыть со значка, без настроек проверки
  net:off|cell|on выключить сеть на устройстве или оставить мобильную (потом включается сама) · mac:команда — выполнить здесь, на Mac: остановить свой мок
  poll · shade    спросить о новостях сейчас, а не раз в 15 минут · открыть шторку уведомлений
  allow:off|on    отобрать или дать право на уведомления
  nets            сверить сети улучшения картинки с эталоном на видеоядре эмулятора и замерить их
Экран возвращается вертикально сам. Падения приложения печатаются в конце, код выхода тогда 1.
"""
import fcntl, hashlib, json, os, re, subprocess, sys, time, urllib.request
import xml.etree.ElementTree as XML
from pathlib import Path

HOME = Path(__file__).resolve().parent.parent
SDK = Path.home() / "Library/Android/sdk"
PORTS = {"phone": 5570, "tablet": 5572, "tv": 5574}
LOCKS = Path("/tmp/dalycinema-droid"); LOCKS.mkdir(exist_ok=True)
OUT = Path(os.environ.get("DROID_OUT", HOME / "build/shots")); OUT.mkdir(parents=True, exist_ok=True)
APK = HOME / "app/build/outputs/apk/handset/debug/app-handset-debug.apk"


def lock(name):
    f = open(LOCKS / name, "w")
    fcntl.flock(f, fcntl.LOCK_EX)
    return f


def build():
    with lock("build"):
        env = dict(os.environ, JAVA_HOME="/Library/Java/JavaVirtualMachines/temurin-21.jdk/Contents/Home")
        r = subprocess.run(["./gradlew", ":app:assembleHandsetDebug", "-w"], cwd=HOME, env=env, capture_output=True, text=True)
    if r.returncode:
        lines = [l.replace(f"file://{HOME}/", "") for l in (r.stdout + r.stderr).splitlines()]
        errors = [l for l in lines if l.startswith(("e:", "error:")) or "error:" in l]
        sys.exit("\n".join((errors or lines)[:60]))
    print("\n".join([l.replace(f"file://{HOME}/", "") for l in (r.stdout + r.stderr).splitlines() if l.startswith("w:")] + ["собрано"]))


def main():
    if len(sys.argv) < 2 or sys.argv[1] not in (*PORTS, "build"):
        sys.exit(__doc__)
    if sys.argv[1] == "build":
        return build()
    kind = sys.argv[1]
    dev = f"emulator-{PORTS[kind]}"
    adb = lambda *a, **k: subprocess.run([SDK / "platform-tools/adb", "-s", dev, *a], capture_output=True, **k)
    sh = lambda c: adb("shell", c).stdout.decode(errors="replace")
    steps, extras, port, flags, keep = [], {"token": "mock", "lang": "ru"}, "4650", None, False
    for a in sys.argv[2:]:
        if re.match(r"(shot|tap|long|swipe|scroll|wait|text|key|hold|drag|twice|turn|net|mac|allow):", a) or a in ("tree", "state", "close", "start", "poll", "shade", "nets"): steps.append(a)
        elif a == "keep": keep = True
        elif a.startswith("port="): port = a[5:]
        elif a.startswith("flags="): flags = dict(x.partition("=")[::2] for x in a[6:].split(",") if x)
        elif "=" in a: k, v = a.split("=", 1); extras[k] = v
        else: sys.exit(f"не понимаю: {a}\n{__doc__}")
    if flags is not None:
        for m, d in (("DELETE", None), ("POST", json.dumps(flags).encode())):
            urllib.request.urlopen(urllib.request.Request(f"http://127.0.0.1:{port}/mock/flags", d, {"content-type": "application/json"}, method=m)).read()
    own = lock(kind)
    if dev not in subprocess.run([SDK / "platform-tools/adb", "devices"], capture_output=True, text=True).stdout:
        log = open(LOCKS / f"{kind}.log", "w")
        subprocess.Popen([SDK / "emulator/emulator", "-avd", f"dc_{kind}", "-port", str(PORTS[kind]), "-no-window", "-no-audio", "-no-boot-anim", "-no-snapshot-save"], stdout=log, stderr=log, start_new_session=True, close_fds=True)
        for _ in range(90):
            time.sleep(1)
            if sh("getprop sys.boot_completed").strip() == "1": break
        else: sys.exit("эмулятор не загрузился")
        time.sleep(4)
    mark, sum_ = LOCKS / f"{kind}.apk", hashlib.md5(APK.read_bytes()).hexdigest()
    if not mark.exists() or mark.read_text() != sum_:
        r = adb("install", "-r", str(APK))
        if r.returncode: sys.exit(r.stderr.decode())
        mark.write_text(sum_); keep = False
    adb("logcat", "-c")
    if not keep:
        extras.setdefault("server", f"http://10.0.2.2:{port}")
        if extras["token"] == "": del extras["token"]
        q = lambda s: "'" + s.replace("'", "'\\''") + "'"
        sh("cmd statusbar collapse; am force-stop rest.daly.cinema")
        sh("am start -W -n rest.daly.cinema/.MainActivity " + " ".join(f"-e {k} {q(v)}" for k, v in extras.items()))
        time.sleep(3.5)

    def tree():
        for _ in range(4):
            x = adb("exec-out", "uiautomator dump /dev/tty").stdout.decode(errors="replace")
            m = re.search(r"<\?xml.*</hierarchy>", x, re.S)
            if m:
                out = []
                for n in XML.fromstring(m[0]).iter("node"):
                    t = (n.get("text") or n.get("content-desc") or "").replace("\u00a0", " ")
                    b = list(map(int, re.findall(r"-?\d+", n.get("bounds"))))
                    if t: out.append((t, b, n))
                return out
            time.sleep(0.7)
        return []

    def find(what):
        if re.fullmatch(r"\d+,\d+", what): return tuple(map(int, what.split(",")))
        all_ = tree()
        for ok in (lambda t: t == what, lambda t: t.startswith(what), lambda t: what.lower() in t.lower()):
            for t, b, _ in all_:
                if ok(t) and b[2] > b[0] and b[3] > b[1]: return (b[0] + b[2]) // 2, (b[1] + b[3]) // 2
        return None

    def size():
        w, h = map(int, re.findall(r"(\d+)x(\d+)", sh("wm size"))[-1])
        r = re.search(r"mCurrentRotation=ROTATION_(\d+)", sh("dumpsys window displays"))
        return (h, w) if r and r[1] in ("90", "270") else (w, h)

    def swipe(way):
        w, h = size()
        x, y, d = w // 2, h // 2, {"up": (0, -h // 3), "down": (0, h // 3), "left": (-w // 3, 0), "right": (w // 3, 0)}[way]
        sh(f"input swipe {x - d[0] // 2} {y - d[1] // 2} {x + d[0] // 2 + d[0] // 4} {y + d[1] // 2 + d[1] // 4} 260"); time.sleep(0.7)

    turned, bad = False, False
    for s in steps:
        how, _, v = s.partition(":")
        if how == "shot":
            p = OUT / f"{v}.png"
            p.write_bytes(adb("exec-out", "screencap -p").stdout)
            subprocess.run(["sips", "-Z", "1400", str(p)], capture_output=True)
            print(p)
        elif how in ("tap", "long"):
            at = find(v)
            if not at: print(f"НЕ НАШЛОСЬ: {v}"); bad = True; continue
            sh(f"input tap {at[0]} {at[1]}" if how == "tap" else f"input swipe {at[0]} {at[1]} {at[0]} {at[1]} 700"); time.sleep(1.2)
        elif how == "swipe": swipe(v)
        elif how == "twice": x, y = v.split(","); sh(f"input tap {x} {y} & sleep 0.12; input tap {x} {y}"); time.sleep(0.6)
        elif how == "drag":
            v, _, name = v.partition("+")
            go = subprocess.Popen([SDK / "platform-tools/adb", "-s", dev, "shell", "input swipe " + " ".join((v.split(",") + ["1200"])[:5])])
            if name:
                time.sleep(int(v.split(",")[4]) / 1000 * 0.75)
                (OUT / f"{name}.png").write_bytes(adb("exec-out", "screencap -p").stdout)
                subprocess.run(["sips", "-Z", "1400", str(OUT / f"{name}.png")], capture_output=True)
            go.wait(); time.sleep(0.8)
        elif how == "state":
            m = sh("dumpsys media_session")
            for l in re.findall(r"state=PlaybackState \{.*|metadata: size.*", m)[:4]: print(l.strip()[:220])
            print("картинка в картинке:", "mode=pinned" in sh("dumpsys activity activities | grep -A3 rest.daly.cinema"), "· служба:", *re.findall(r"ServiceRecord\{.*?PlaybackService|isForeground=\w+|startRequested=\w+", sh("dumpsys activity services rest.daly.cinema")) or ["нет"])
        elif how == "scroll":
            for _ in range(12):
                if find(v): break
                swipe("up")
            else: print(f"НЕ НАШЛОСЬ: {v}"); bad = True
        elif how == "wait": time.sleep(float(v))
        elif how == "text": sh(f"input text '{v.replace(' ', '%s')}'"); time.sleep(0.5)
        elif how == "key":
            k, _, n = v.partition(",")
            for _ in range(int(n or 1)): sh(f"input keyevent KEYCODE_{k}"); time.sleep(0.35)
            time.sleep(0.4)
        elif how == "hold": sh(f"input keyevent --duration 900 KEYCODE_{v}"); time.sleep(1.2)
        elif how == "turn":
            turned = v == "side"
            natural_wide = kind == "tablet"
            sh("settings put system accelerometer_rotation 0"); sh(f"settings put system user_rotation {int(turned != natural_wide) if not natural_wide else int(not turned)}"); time.sleep(1.8)
        elif how == "close": sh("input keyevent KEYCODE_HOME"); time.sleep(1.5); sh("am kill rest.daly.cinema"); time.sleep(1)
        elif how == "start": sh("am start -W -a android.intent.action.MAIN -c android.intent.category.LAUNCHER -n rest.daly.cinema/.MainActivity"); time.sleep(3.5)
        elif how == "net": sh(f"svc wifi {'enable' if v == 'on' else 'disable'}; svc data {'disable' if v == 'off' else 'enable'}"); time.sleep(4)
        elif how == "mac": subprocess.run(v, shell=True); time.sleep(0.5)
        elif how == "poll": sh("am broadcast -n rest.daly.cinema/.CheckReceiver"); time.sleep(5)
        elif how == "nets":
            sh("am broadcast -n rest.daly.cinema/.player.NetsReceiver")
            for _ in range(60):
                time.sleep(1)
                said = [l.split("nets    : ")[-1] for l in adb("logcat", "-d", "-s", "nets:I").stdout.decode(errors="replace").splitlines() if "nets " in l]
                if said and said[-1].endswith("всё"): break
            print("\n".join(said)); bad = bad or "МНОГО" in "".join(said) or "сорвалось" in "".join(said)
        elif how == "shade": sh("cmd statusbar expand-notifications"); time.sleep(1.5)
        elif how == "allow": sh(f"pm {'grant' if v == 'on' else 'revoke'} rest.daly.cinema android.permission.POST_NOTIFICATIONS"); time.sleep(1)
        elif how == "tree":
            for t, b, n in tree(): print(f"{b[0]},{b[1]} {b[2] - b[0]}×{b[3] - b[1]}{' [фокус]' if n.get('focused') == 'true' else ''}  {t}")
    if any(s.startswith("turn:") for s in steps): sh("settings put system user_rotation 0")
    if any(s.startswith("net:") for s in steps): sh("svc wifi enable; svc data enable")
    crash = [l for l in adb("logcat", "-d", "-s", "AndroidRuntime:E").stdout.decode(errors="replace").splitlines() if "AndroidRuntime" in l]
    if crash: print("\n".join(crash[:25]))
    own.close()
    sys.exit(1 if crash or bad else 0)


main()

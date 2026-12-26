"""Каталоги ресурсов из design/brand. Запуск: python3 apps/apple/scripts/assets.py"""
import json, pathlib, subprocess, tempfile

root = pathlib.Path(__file__).resolve().parents[3]
brand, app = root / "design/brand", root / "apps/apple"
CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
INFO = {"author": "xcode", "version": 1}


def write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps({**data, "info": INFO}, indent=2) + "\n")


def svg(text, w, h, out):
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as t:
        page = pathlib.Path(t) / "i.html"
        page.write_text(f"<style>*{{margin:0}}svg{{display:block;width:{w}px;height:{h}px}}</style>{text}")
        subprocess.run([CHROME, "--headless=new", "--disable-gpu", "--hide-scrollbars", "--default-background-color=00000000",
                        "--force-device-scale-factor=1", f"--window-size={w},{h}", f"--screenshot={out}", page.as_uri()],
                       check=True, capture_output=True)


def resize(src, size, out):
    out.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(["sips", "-z", str(size), str(size), str(src), "--out", str(out)], check=True, capture_output=True)


glyph = (brand / "glyph.svg").read_text()

# iOS: обычная, тёмная, монохромная
ios = app / "iOS/Assets.xcassets"
write(ios / "Contents.json", {})
images = []
for f, look in [("icon-1024", None), ("icon-ios-dark-1024", "dark"), ("icon-ios-tinted-1024", "tinted")]:
    resize(brand / f"{f}.png", 1024, ios / f"AppIcon.appiconset/{f}.png")
    images.append({"filename": f"{f}.png", "idiom": "universal", "platform": "ios", "size": "1024x1024",
                   **({"appearances": [{"appearance": "luminosity", "value": look}]} if look else {})})
write(ios / "AppIcon.appiconset/Contents.json", {"images": images})

# macOS
mac = app / "macOS/Assets.xcassets"
write(mac / "Contents.json", {})
images = []
for s in (16, 32, 128, 256, 512):
    for k in (1, 2):
        f = f"icon-{s}@{k}x.png"
        resize(brand / "icon-macos-1024.png", s * k, mac / "AppIcon.appiconset" / f)
        images.append({"filename": f, "idiom": "mac", "scale": f"{k}x", "size": f"{s}x{s}"})
write(mac / "AppIcon.appiconset/Contents.json", {"images": images})

# tvOS: два слоя параллакса и картинки верхней полки
tv = app / "tvOS/Assets.xcassets"
write(tv / "Contents.json", {})
ba = tv / "AppIcon.brandassets"
back, front = (brand / "tv/back.svg").read_text(), (brand / "tv/front.svg").read_text()
for name, w, h, scales in [("Small", 400, 240, (1, 2)), ("Large", 1280, 768, (1,))]:
    st = ba / f"{name}.imagestack"
    write(st / "Contents.json", {"layers": [{"filename": "Front.imagestacklayer"}, {"filename": "Back.imagestacklayer"}]})
    for layer, text in (("Front", front), ("Back", back)):
        ld = st / f"{layer}.imagestacklayer"
        write(ld / "Contents.json", {})
        imgs = []
        for k in scales:
            svg(text, w * k, h * k, ld / f"Content.imageset/{layer.lower()}@{k}x.png")
            imgs.append({"filename": f"{layer.lower()}@{k}x.png", "idiom": "tv", "scale": f"{k}x"})
        write(ld / "Content.imageset/Contents.json", {"images": imgs})
for name, w in (("TopShelf", 1920), ("TopShelfWide", 2320)):
    imgs = []
    for k in (1, 2):
        g = glyph.replace("<svg ", '<svg x="%d" y="180" width="360" height="360" color="#F7A43A" ' % ((w - 360) // 2), 1)
        svg(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} 720"><rect width="{w}" height="720" fill="#000"/>{g}</svg>',
            w * k, 720 * k, ba / f"{name}.imageset/shelf@{k}x.png")
        imgs.append({"filename": f"shelf@{k}x.png", "idiom": "tv", "scale": f"{k}x"})
    write(ba / f"{name}.imageset/Contents.json", {"images": imgs})
write(ba / "Contents.json", {"assets": [
    {"filename": "Large.imagestack", "idiom": "tv", "role": "primary-app-icon", "size": "1280x768"},
    {"filename": "Small.imagestack", "idiom": "tv", "role": "primary-app-icon", "size": "400x240"},
    {"filename": "TopShelfWide.imageset", "idiom": "tv", "role": "top-shelf-image-wide", "size": "2320x720"},
    {"filename": "TopShelf.imageset", "idiom": "tv", "role": "top-shelf-image", "size": "1920x720"}]})

# visionOS: два слоя, система сама обрежет их в круг и раздвинет под взглядом
vision = app / "visionOS/Assets.xcassets"
write(vision / "Contents.json", {})
st = vision / "AppIcon.solidimagestack"
write(st / "Contents.json", {"layers": [{"filename": "Front.solidimagestacklayer"}, {"filename": "Back.solidimagestacklayer"}]})
for layer, text in (("Front", '<svg xmlns="http://www.w3.org/2000/svg" viewBox="-30 -30 160 160">' + front.split('scale(3.84) translate(-50 -50)">', 1)[1].rsplit("</g></svg>", 1)[0] + "</svg>"),
                    ("Back", '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1 1"><rect width="1" height="1" fill="#EE8E16"/></svg>')):
    ld = st / f"{layer}.solidimagestacklayer"
    write(ld / "Contents.json", {})
    svg(text, 1024, 1024, ld / f"Content.imageset/{layer.lower()}.png")
    write(ld / "Content.imageset/Contents.json", {"images": [{"filename": f"{layer.lower()}.png", "idiom": "vision", "scale": "2x"}]})

for cat in (ios, mac, tv, vision):
    write(cat / "AccentColor.colorset/Contents.json", {"colors": [{"idiom": "universal", "color": {
        "color-space": "srgb", "components": {"red": "0xF7", "green": "0xA4", "blue": "0x3A", "alpha": "1.000"}}}]})

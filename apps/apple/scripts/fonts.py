"""Собирает статичные Onest-*.ttf из подмножеств @fontsource-variable/onest (woff2 приложениям Apple не годится).
   python fonts.py <папка пакета> <куда>   — нужны fonttools и brotli"""
import sys, tempfile, pathlib
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
from fontTools.merge import Merger, Options

src, out = pathlib.Path(sys.argv[1]) / "files", pathlib.Path(sys.argv[2])
subsets = ["latin", "latin-ext", "cyrillic", "cyrillic-ext", "symbols"]
for name, w in {"Regular": 400, "Medium": 500, "SemiBold": 600, "Bold": 700}.items():
    parts = []
    with tempfile.TemporaryDirectory() as tmp:
        for s in subsets:
            p = src / f"onest-{s}-wght-normal.woff2"
            if not p.exists():
                continue
            f = instantiateVariableFont(TTFont(p), {"wght": w})
            f.flavor = None
            t = f"{tmp}/{s}.ttf"
            f.save(t)
            parts.append(t)
        m = Merger(Options(drop_tables=["STAT", "avar", "MVAR", "HVAR", "DSIG", "meta"])).merge(parts)
        fam = "Onest"
        for i, v in {1: fam if name == "Regular" else f"{fam} {name}", 2: "Regular", 4: f"{fam} {name}", 6: f"{fam}-{name}", 16: fam, 17: name}.items():
            m["name"].setName(v, i, 3, 1, 0x409)
            m["name"].setName(v, i, 1, 0, 0)
        m["OS/2"].usWeightClass = w
        m.save(out / f"Onest-{name}.ttf")
        print(name, len(m.getBestCmap()))

#!/usr/bin/env python3
"""Кинозал для Vision Pro: visionOS/Hall/Hall.usda и falloff.png. Запуск: python3 apps/apple/scripts/hall.py

Зал строится числами, а не в редакторе: тёмная коробка, уступы, два ряда кресел впереди, рейки по стенам. Отсвет экрана рисует
система (узел light spill), а сколько света доходит до каждой точки и от какой части кадра, посчитано здесь заранее.
Ноль — место зрителя, экран впереди по -Z. Размеры экрана должны совпадать с Hall.swift.
"""
import math, struct, zlib
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "visionOS/Hall"
SCREEN_Z, SCREEN_Y, SCREEN_W = -8.5, 1.95, 9.0
H = SCREEN_W / 2.4          # область экрана у системы всегда 2,4:1
W = H * 16 / 9              # а светит сам кадр
HALF, TOP, BACK, FRONT = 6.5, 5.2, 9.0, SCREEN_Z - 0.35
# Уступы: пол опускается к экрану
STEPS = [(BACK, -4.4, 0.0), (-4.4, -5.6, -0.22), (-5.6, FRONT, -0.44)]
GRID = [((i + 0.5) / 12, (j + 0.5) / 7) for i in range(12) for j in range(7)]

points, normals, spill, source, faces = [], [], [], [], []


def light(p, n):
    """Доля света экрана в точке и середина той части кадра, откуда он пришёл."""
    total = u = v = 0.0
    for a, b in GRID:
        d = ((a - 0.5) * W - p[0], SCREEN_Y + (0.5 - b) * H - p[1], SCREEN_Z - p[2])
        r2 = sum(x * x for x in d) + 0.02
        r = math.sqrt(r2)
        here, there = sum(x * y for x, y in zip(d, n)) / r, -d[2] / r
        if here <= 0 or there <= 0:
            continue
        e = here * there / (math.pi * r2) * W * H / len(GRID)
        total, u, v = total + e, u + e * a, v + e * (1 - b)
    return (total, u / total, v / total) if total else (0.0, 0.5, 0.5)


def quad(o, a, b, n, albedo, step=0.5):
    """Прямоугольник из угла o по сторонам a и b, лицом к n: мелкая сетка, чтобы отсвет был плавным."""
    la, lb = math.dist(a, (0, 0, 0)), math.dist(b, (0, 0, 0))
    na, nb = max(1, round(la / step)), max(1, round(lb / step))
    cross = (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])
    front = sum(x * y for x, y in zip(cross, n)) > 0
    at = len(points)
    for j in range(nb + 1):
        for i in range(na + 1):
            p = tuple(o[k] + a[k] * i / na + b[k] * j / nb for k in range(3))
            e, u, v = light(p, n)
            points.append(p); normals.append(n)
            # Корень: тёмных ступеней в картинке больше, чем светлых
            spill.append((math.sqrt(min(1, e * albedo)), 0.5)); source.append((u, v))
    for j in range(nb):
        for i in range(na):
            q = [at + j * (na + 1) + i, at + j * (na + 1) + i + 1, at + (j + 1) * (na + 1) + i + 1, at + (j + 1) * (na + 1) + i]
            faces.append(q if front else q[::-1])


def box(c, s, albedo, step=1.0, skip=()):
    (x, y, z), (w, h, d) = c, s
    x0, y0, z0 = x - w / 2, y - h / 2, z - d / 2
    for name, o, a, b, n in (
            ("left", (x0, y0, z0), (0, 0, d), (0, h, 0), (-1, 0, 0)), ("right", (x0 + w, y0, z0), (0, 0, d), (0, h, 0), (1, 0, 0)),
            ("front", (x0, y0, z0), (w, 0, 0), (0, h, 0), (0, 0, -1)), ("back", (x0, y0, z0 + d), (w, 0, 0), (0, h, 0), (0, 0, 1)),
            ("top", (x0, y0 + h, z0), (w, 0, 0), (0, 0, d), (0, 1, 0))):
        if name not in skip:
            quad(o, a, b, n, albedo, step)


# Пол уступами и подъём каждой ступени
for near, far, y in STEPS:
    quad((-HALF, y, far), (2 * HALF, 0, 0), (0, 0, near - far), (0, 1, 0), 0.34, 0.4)
for (_, z, y), (_, _, low) in zip(STEPS, STEPS[1:]):
    quad((-HALF, low, z), (2 * HALF, 0, 0), (0, y - low, 0), (0, 0, -1), 0.3)
low = STEPS[-1][2]
quad((-HALF, TOP, FRONT), (2 * HALF, 0, 0), (0, 0, BACK - FRONT), (0, -1, 0), 0.22, 0.6)
quad((-HALF, low, FRONT), (2 * HALF, 0, 0), (0, TOP - low, 0), (0, 0, 1), 0.2, 1)
quad((-HALF, low, BACK), (2 * HALF, 0, 0), (0, TOP - low, 0), (0, 0, -1), 0.3, 0.8)
for side in (-1, 1):
    quad((side * HALF, low, FRONT), (0, 0, BACK - FRONT), (0, TOP - low, 0), (-side, 0, 0), 0.26, 0.5)
    # Рейки: без них стены в темноте не видно и зал кажется плоским
    z = FRONT + 0.9
    while z < BACK - 0.3:
        box((side * (HALF - 0.07), (TOP + low) / 2, z), (0.14, TOP - low, 0.34), 0.42, 0.7, ("top",))
        z += 1.1
# Кресла двух передних рядов: ниже нижнего края экрана
for z, y in ((-5.0, STEPS[1][2]), (-6.2, STEPS[2][2])):
    for i in range(-7, 8):
        if i:  # проход посередине
            x = i * 0.68
            box((x, y + 0.62, z), (0.54, 0.62, 0.12), 0.4, 0.3)
            box((x, y + 0.24, z - 0.3), (0.54, 0.16, 0.5), 0.4, 0.3)


def png(path, rows):
    raw = b"".join(b"\0" + bytes(r) for r in rows)
    chunk = lambda k, d: struct.pack(">I", len(d)) + k + d + struct.pack(">I", zlib.crc32(k + d))
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", len(rows[0]) // 3, len(rows), 8, 2, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def vec(v):
    return "(" + ", ".join(f"{x:.4g}" for x in v) + ")"


def many(rows):
    return "[" + ", ".join(map(vec, rows)) + "]"


OUT.mkdir(parents=True, exist_ok=True)
png(OUT / "falloff.png", [[c for x in range(128) for c in [round((x / 127) ** 2 * 255)] * 3]] * 4)
lo, hi = [min(p[k] for p in points) for k in range(3)], [max(p[k] for p in points) for k in range(3)]
(OUT / "Hall.usda").write_text(f"""#usda 1.0
(
    defaultPrim = "Hall"
    metersPerUnit = 1
    upAxis = "Y"
    doc = "Собрано scripts/hall.py"
)

def Xform "Hall"
{{
    def Mesh "Room" (
        prepend apiSchemas = ["MaterialBindingAPI"]
    )
    {{
        float3[] extent = [{vec(lo)}, {vec(hi)}]
        int[] faceVertexCounts = [{", ".join("4" for _ in faces)}]
        int[] faceVertexIndices = [{", ".join(str(i) for f in faces for i in f)}]
        rel material:binding = </Hall/Glow>
        uniform token orientation = "rightHanded"
        point3f[] points = {many(points)}
        normal3f[] normals = {many(normals)} (
            interpolation = "vertex"
        )
        texCoord2f[] primvars:attenuationUV = {many(spill)} (
            interpolation = "vertex"
        )
        texCoord2f[] primvars:emissionUV = {many(source)} (
            interpolation = "vertex"
        )
        texCoord2f[] primvars:st = {many(spill)} (
            interpolation = "vertex"
        )
        uniform token subdivisionScheme = "none"
    }}

    def Material "Glow"
    {{
        token outputs:mtlx:surface.connect = </Hall/Glow/Surface.outputs:out>

        def Shader "Surface"
        {{
            uniform token info:id = "ND_UsdPreviewSurface_surfaceshader"
            color3f inputs:diffuseColor = (0, 0, 0)
            color3f inputs:emissiveColor.connect = </Hall/Glow/Lit.outputs:out>
            float inputs:roughness = 1
            float inputs:metallic = 0
            token outputs:out
        }}

        def Shader "Lit"
        {{
            uniform token info:id = "ND_add_color3"
            color3f inputs:in1.connect = </Hall/Glow/Rgb.outputs:out>
            color3f inputs:in2 = (0.0032, 0.003, 0.003)
            color3f outputs:out
        }}

        def Shader "Rgb"
        {{
            uniform token info:id = "ND_swizzle_color4_color3"
            string inputs:channels = "rgb"
            color4f inputs:in.connect = </Hall/Glow/Spill.outputs:out>
            color3f outputs:out
        }}

        def Shader "Spill"
        {{
            uniform token info:id = "ND_realitykit_light_spill_diffuse"
            asset inputs:attenuationMap = @falloff.png@ (
                colorSpace = "raw"
            )
            float2 inputs:attenuationUV.connect = </Hall/Glow/AttenuationUV.outputs:out>
            float2 inputs:emitterUV.connect = </Hall/Glow/EmissionUV.outputs:out>
            color4f outputs:out
        }}

        def Shader "AttenuationUV"
        {{
            uniform token info:id = "ND_UsdPrimvarReader_vector2"
            string inputs:varname = "attenuationUV"
            float2 outputs:out
        }}

        def Shader "EmissionUV"
        {{
            uniform token info:id = "ND_UsdPrimvarReader_vector2"
            string inputs:varname = "emissionUV"
            float2 outputs:out
        }}
    }}
}}
""")
print(len(points), "точек,", len(faces), "граней,", (OUT / "Hall.usda").stat().st_size // 1024, "КБ; свет до", round(max(s[0] for s in spill) ** 2, 3))

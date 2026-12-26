#!/usr/bin/env python3
"""Сети улучшения картинки → один свой формат для сайта и всех приложений.

    python3 tools/upscale/pack.py <папка с ArtCNN_*.onnx и Anime4K_Upscale_CNN_x2_*.glsl> [куда, по умолчанию apps/web/public/upscale]

Источники (обе сети — MIT, лицензии лежат рядом с файлами):
    https://github.com/Artoriuz/ArtCNN  — ONNX/ArtCNN_C4F16.onnx, …
    https://github.com/bloc97/Anime4K   — glsl/Upscale/Anime4K_Upscale_CNN_x2_M.glsl, …

Файл <имя>.nn: «DCNN», u32 длина описания, описание (JSON, дополнено пробелами до 4 байт), веса float16, всё little-endian.
Описание: {"input": "luma"|"rgb", "layers": [{"in": [номера слоёв, -1 — кадр], "act": "none"|"relu"|"crelu", "k": 3|1, "out": каналов, "add": слой|null, "at": с какого числа веса}]}
Веса слоя: для каждой четвёрки выходов → для каждой четвёрки входов → для каждой точки ядра (y, потом x) матрица 4×4
столбцами (столбец — входной канал); затем смещения. crelu: сперва четвёрки max(x,0) входа, затем max(-x,0) того же входа.
Последний слой отдаёт 4 числа — точки 2×2 (слева направо, сверху вниз). luma: это готовая яркость; rgb: прибавка ко всем каналам.
"""
import json, os, re, struct, sys
import numpy as np

def varint(b, i):
    r = s = 0
    while True:
        c = b[i]; i += 1; r |= (c & 127) << s; s += 7
        if c < 128: return r, i

def fields(b):
    """Protobuf без библиотек: пары (номер поля, значение)"""
    i, out = 0, []
    while i < len(b):
        k, i = varint(b, i); f, w = k >> 3, k & 7
        if w == 0: v, i = varint(b, i)
        elif w == 2: n, i = varint(b, i); v = b[i:i + n]; i += n
        elif w == 5: v = b[i:i + 4]; i += 4
        else: v = b[i:i + 8]; i += 8
        out.append((f, v))
    return out

def layer(inputs, act, w, bias, add=None):
    """w: [выход, вход, y, x]; вход — уже после crelu"""
    return dict(inputs=inputs, act=act, w=w.astype(np.float32), bias=bias.astype(np.float32), add=add)

def artcnn(path):
    graph = next(v for f, v in fields(open(path, 'rb').read()) if f == 7)
    weights, nodes = {}, []
    for f, v in fields(graph):
        if f == 5:
            t = fields(v); name = next(x for k, x in t if k == 8).decode()
            weights[name] = np.frombuffer(next(x for k, x in t if k == 9), np.float32).reshape([x for k, x in t if k == 1])
        elif f == 1:
            t = fields(v); nodes.append(([x for k, x in t if k == 4][0].decode(), [x.decode() for k, x in t if k == 1], [x.decode() for k, x in t if k == 2][0]))
    layers, made, act = [], {'input': (-1, 'none')}, None
    for op, inp, out in nodes:
        if op == 'Conv':
            src, a = made[inp[0]]
            layers.append(layer([src], a, weights[inp[1]], weights[inp[2]])); made[out] = (len(layers) - 1, 'none')
        elif op == 'Relu': made[out] = (made[inp[0]][0], 'relu')
        elif op == 'Add':
            a, b = made[inp[0]][0], made[inp[1]][0]
            assert a == len(layers) - 1; layers[a]['add'] = b; made[out] = (a, 'none')
        else: assert op in ('DepthToSpace', 'Clip'), op
    return 'luma', layers

def anime4k(path):
    text = open(path).read(); num = r'[-+0-9.e]+'
    layers, made = [], {'MAIN': -1}
    for part in text.split('//!DESC')[1:]:
        save = re.search(r'//!SAVE (\S+)', part).group(1)
        if save == 'MAIN': continue
        goes = {int(n): (neg == '-', src) for n, neg, src in re.findall(r'#define go_(\d+)\(x_off, y_off\) \(max\((-?)\((\w+?)_tex', part)}
        one = {int(n): (neg == '-', src) for n, neg, src in re.findall(r'#define g_(\d+) \(max\((-?)\((\w+?)_tex', part)}
        point = bool(one); act = 'crelu'
        table = one or goes or {0: (False, 'MAIN')}
        if not (one or goes): act = 'none'
        order, inputs = [], []
        for n in sorted(table):
            neg, src = table[n]
            if made[src] not in inputs: inputs.append(made[src])
        # Наш порядок входа: слой за слоем, у каждого сперва max(x,0), потом max(-x,0)
        place = {n: (inputs.index(made[src]) * 2 + neg if act == 'crelu' else 0) for n, (neg, src) in table.items()}
        k = 1 if point else 3
        w = np.zeros((4, (3 if act == 'none' else 4 * len(table)), k, k), np.float32)
        pattern = rf'mat4\(([^)]*)\) \* (?:g_(\d+)|go_(\d+)\(({num}), ({num})\))'
        found = re.findall(pattern, part)
        assert len(found) == len(table) * k * k, (path, len(found), len(table), k)
        for m, g, go, x, y in found:
            m = np.array([float(v) for v in m.split(',')], np.float32).reshape(4, 4)  # строки — входные каналы
            n = int(g or go); xi, yi = (0, 0) if point else (int(float(x)) + 1, int(float(y)) + 1)
            for c in range(min(4, w.shape[1])): w[:, place[n] * 4 + c, yi, xi] = m[c]
        bias = re.search(r'result \+= vec4\(([^)]*)\);\s*return', part)
        layers.append(layer(inputs, act, w, np.array([float(v) for v in bias.group(1).split(',')]) if bias else np.zeros(4)))
        made[save] = len(layers) - 1
    return 'rgb', layers

def pack(kind, layers):
    out, at, about = [], 0, []
    for l in layers:
        o, i, k, _ = l['w'].shape; full = np.zeros((o, (i + 3) // 4 * 4, k, k), np.float32); full[:, :i] = l['w']
        # [о/4, i/4, y, x, вход, выход]
        m = full.reshape(o // 4, 4, -1, 4, k, k).transpose(0, 2, 4, 5, 3, 1).reshape(-1)
        about.append({'in': l['inputs'], 'act': l['act'], 'k': k, 'out': o, 'add': l['add'], 'at': at})
        out += [m, l['bias']]; at += m.size + o
    text = json.dumps({'input': kind, 'layers': about}, separators=(',', ':')).encode()
    text += b' ' * (-len(text) % 4)
    return b'DCNN' + struct.pack('<I', len(text)) + text + np.concatenate(out).astype('<f2').tobytes()

def run(kind, layers, rgb):
    """Эталон: [h, w, 3] 0…1 → [2h, 2w, 3]. Края повторяют крайнюю точку; веса — те же float16, что в файле"""
    luma = np.array([0.2126, 0.7152, 0.0722], np.float32)
    y = rgb @ luma
    frame = y[None] if kind == 'luma' else rgb.transpose(2, 0, 1)
    done = []
    for l in layers:
        parts = []
        for n in l['inputs']:
            x = frame if n < 0 else done[n]
            parts += [np.maximum(x, 0)] if l['act'] == 'relu' else [np.maximum(x, 0), np.maximum(-x, 0)] if l['act'] == 'crelu' else [x]
        x = np.concatenate(parts); w = l['w'].astype(np.float16).astype(np.float32); k = w.shape[2]; r = k // 2
        p = np.pad(x, ((0, 0), (r, r), (r, r)), 'edge'); h, wd = x.shape[1:]
        s = sum(np.einsum('oi,ihw->ohw', w[:, :, j, i], p[:, j:j + h, i:i + wd]) for j in range(k) for i in range(k)) + l['bias'].astype(np.float16)[:, None, None]
        if l['add'] is not None: s = s + done[l['add']]
        done.append(s)
    h, wd = y.shape; net = done[-1].reshape(2, 2, h, wd).transpose(2, 0, 3, 1).reshape(2 * h, 2 * wd)
    def twice(a):
        """Билинейно вдвое, как текстура с CLAMP_TO_EDGE"""
        for axis in (0, 1):
            n = a.shape[axis]; at = (np.arange(2 * n) + 0.5) / 2 - 0.5; lo = np.floor(at).astype(int); f = (at - lo).astype(np.float32)
            f = f.reshape([-1 if i == axis else 1 for i in range(a.ndim)])
            a = np.take(a, np.clip(lo, 0, n - 1), axis) * (1 - f) + np.take(a, np.clip(lo + 1, 0, n - 1), axis) * f
        return a
    base = twice(rgb)
    delta = np.clip(net, 0, 1) - base @ luma if kind == 'luma' else net
    return np.clip(base + delta[..., None], 0, 1)

NETS = {'light': 'Anime4K_Upscale_CNN_x2_M.glsl', 'fine': 'ArtCNN_C4F16.onnx', 'fine-clean': 'ArtCNN_C4F16_DS.onnx', 'max': 'ArtCNN_C4F32.onnx', 'max-clean': 'ArtCNN_C4F32_DS.onnx'}

def load(src, file): return (artcnn if file.endswith('.onnx') else anime4k)(os.path.join(src, file))

if __name__ == '__main__':
    src = sys.argv[1]; dst = sys.argv[2] if len(sys.argv) > 2 else 'apps/web/public/upscale'; os.makedirs(dst, exist_ok=True)
    for name, file in NETS.items():
        kind, layers = load(src, file); data = pack(kind, layers); open(f'{dst}/{name}.nn', 'wb').write(data)
        print(f'{name}: {len(layers)} слоёв, {sum(l["w"].size + l["bias"].size for l in layers)} весов, {len(data) / 1024:.0f} КБ')

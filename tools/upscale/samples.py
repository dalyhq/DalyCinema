#!/usr/bin/env python3
"""Образцы для сверки: рисованная картинка 64×48 и то, что из неё должна сделать каждая сеть (128×96). Байты RGB подряд.
Каждый исполнитель — WebGPU, Metal, Direct3D, OpenGL ES, процессор — сверяется с ними: расхождение не больше 3 из 255.

    python3 tools/upscale/samples.py <папка с исходными сетями>
"""
import os, sys
import numpy as np
sys.path.insert(0, os.path.dirname(__file__))
from pack import NETS, load, run

W, H = 64, 48
def drawing(w, h, over=8):
    """Контуры, заливки и глаз — то, из чего состоит рисованный кадр"""
    y, x = np.mgrid[0:h * over, 0:w * over] / over
    a = np.stack([0.35 + x / w * 0.3, 0.55 + y / h * 0.25, np.full_like(x, 0.85)], -1)
    def put(mask, c): a[mask] = c
    ink = (0.09, 0.06, 0.12)
    r = np.hypot((x - 30) / 1.0, (y - 25) / 1.15); put(r < 17, ink); put(r < 16, (0.98, 0.85, 0.74))
    for ex in (23, 37):
        e = np.hypot((x - ex) / 0.75, (y - 25) / 1.2); put(e < 4.6, ink); put(e < 3.8, (0.2, 0.45, 0.8)); put(np.hypot(x - ex + 1, y - 23) < 1.1, (1, 1, 1))
    put((np.abs(y - 34 - np.sin((x - 24) / 4) * 0.8) < 0.45) & (x > 25) & (x < 35), (0.5, 0.15, 0.2))
    for i in range(6): put((np.abs((x - 14 - i * 7) + (y - 4) * (0.35 - i * 0.12)) < 0.55) & (y < 15 - abs(i - 2.5)), ink)
    put(np.abs(x * 0.7 + y - 78) < 0.7, (0.95, 0.95, 0.9))
    return a.reshape(h, over, w, over, 3).mean((1, 3)).astype(np.float32)

if __name__ == '__main__':
    out = os.path.join(os.path.dirname(__file__), 'samples'); os.makedirs(out, exist_ok=True)
    img = np.round(drawing(W, H) * 255).astype(np.uint8); img.tofile(f'{out}/in.rgb')
    for name, file in NETS.items():
        np.round(run(*load(sys.argv[1], file), img.astype(np.float32) / 255) * 255).astype(np.uint8).tofile(f'{out}/{name}.rgb')

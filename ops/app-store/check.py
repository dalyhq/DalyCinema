#!/usr/bin/env python3
"""Пределы App Store для listing.md."""
import re, sys
from pathlib import Path
LIMIT = {"name": 30, "subtitle": 30, "promo": 170, "keywords": 100, "description": 4000, "vision": 4000, "whatsnew": 4000, "tvnews": 4000}
bad = 0
for lang, body in re.findall(r"^## (en|ru|uk)\n(.*?)(?=^## |\Z)", Path(__file__).with_name("listing.md").read_text(), re.S | re.M):
    parts = dict((k, v.strip()) for k, v in re.findall(r"^### (\w+)\n(.*?)(?=^### |\Z)", body, re.S | re.M))
    for key, most in LIMIT.items():
        size = len(parts[key].encode()) if key == "keywords" else len(parts[key])
        print(f"{'✓' if size <= most else '✗'} {lang} {key}: {size} из {most}")
        bad += size > most
sys.exit(bad > 0)

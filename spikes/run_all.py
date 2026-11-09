#!/usr/bin/env python3
"""Runs every render benchmark variant under the same loads and prints a
markdown table (avg fps per camera phase, CPU p50 of the overview phase).

Usage: python3 run_all.py [--packs DIR] [--phase-secs N] [--only NAME_SUBSTRING]
Build first: cargo build --release (here) and in render-gpui/.
Logs go to results/<variant>__<load>.log.
"""
import argparse
import os
import re
import subprocess
from pathlib import Path

HERE = Path(__file__).resolve().parent
BIN = HERE / "target/release"

# name, binary, extra env, runs under stress (200k sprites)?
VARIANTS = [
    ("gpui canvas (0.2.2)", HERE / "render-gpui/target/release/spike-render-gpui", {}, False),
    ("egui native", BIN / "render-egui", {"MODE": "native"}, True),
    ("egui + wgpu callback", BIN / "render-egui", {"MODE": "custom"}, True),
    ("iced canvas", BIN / "render-iced", {"MODE": "native"}, True),
    ("iced + shader widget", BIN / "render-iced", {"MODE": "custom"}, True),
    ("slint elements", BIN / "render-slint", {"MODE": "native", "SLINT_BACKEND": "winit-femtovg"}, False),
    ("slint culled model", BIN / "render-slint", {"MODE": "culled", "SLINT_BACKEND": "winit-femtovg"}, False),
    ("slint + GL underlay", BIN / "render-slint", {"MODE": "gl", "SLINT_BACKEND": "winit-femtovg"}, True),
    ("gtk4 snapshot (GSK)", BIN / "render-gtk", {"MODE": "native"}, False),
    ("gtk4 GLArea", BIN / "render-gtk", {"MODE": "gl"}, True),
    ("tauri 2 + WebGL2", BIN / "render-tauri", {"WEBKIT_DISABLE_DMABUF_RENDERER": "1"}, True),
]

PHASE_RE = re.compile(r"avg fps\s+([\d.]+)")
CPU_RE = re.compile(r"cpu (?:prepare|paint) ms\s+p50\s+([\d.]+)")


def run(name, binary, env, load_env, phase_secs, log):
    full_env = {**os.environ, **env, **load_env, "PHASE_SECS": str(phase_secs)}
    try:
        out = subprocess.run(
            [str(binary)], env=full_env, capture_output=True, text=True,
            timeout=phase_secs * 4 + 120,
        )
        text = out.stdout + out.stderr
    except subprocess.TimeoutExpired as e:
        text = (e.stdout or b"").decode() + "\nTIMEOUT"
    log.write_text(text)
    fps = PHASE_RE.findall(text)
    cpu = CPU_RE.findall(text)
    if len(fps) < 4:
        return ["fail"] * 4, "-"
    return [f"{float(f):.0f}" for f in fps[:4]], (f"{float(cpu[0]):.2f}" if cpu else "-")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--packs", help="dir with .dungeondraft_pack files (real-asset load)")
    ap.add_argument("--phase-secs", type=int, default=5)
    ap.add_argument("--only", default="")
    args = ap.parse_args()

    loads = [("20k synthetic", {"SPRITES": "20000", "UNIQUE": "200"}, False),
             ("200k stress", {"SPRITES": "200000", "UNIQUE": "200"}, True)]
    if args.packs:
        loads.append(("20k real (2000 FA textures)",
                      {"SPRITES": "20000", "UNIQUE": "2000", "PACKS_DIR": args.packs}, False))

    results = HERE / "results"
    results.mkdir(exist_ok=True)
    rows = []
    for load_name, load_env, stress in loads:
        for name, binary, env, can_stress in VARIANTS:
            if args.only.lower() not in name.lower() or (stress and not can_stress):
                continue
            if not binary.exists():
                rows.append((load_name, name, ["not built"] * 4, "-"))
                continue
            slug = re.sub(r"[^a-z0-9]+", "-", f"{name}__{load_name}".lower())
            fps, cpu = run(name, binary, env, load_env, args.phase_secs, results / f"{slug}.log")
            print(f"{load_name:28} {name:24} {' / '.join(fps):24} cpu {cpu}", flush=True)
            rows.append((load_name, name, fps, cpu))

    print()
    print("| Load | Variant | Overview | Mid | Close | Sweep | CPU p50 overview (ms) |")
    print("|---|---|---|---|---|---|---|")
    for load_name, name, fps, cpu in rows:
        print(f"| {load_name} | {name} | {' | '.join(fps)} | {cpu} |")


if __name__ == "__main__":
    main()

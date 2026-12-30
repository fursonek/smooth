"""Build a local test folder and preview trusted group scripts without starting the desktop."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tomllib

HERE = Path(__file__).resolve().parent
OUT = HERE.parent / "out"


def main():
    if not sys.stdout.isatty():
        sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("script", nargs="?", default="main.py", help="Python filename next to workshop.py")
    parser.add_argument("--click", action="append", default=[], metavar="counter=plus")
    parser.add_argument("--recorded", type=Path, help="Saved faces from compare.ps1")
    parser.add_argument("--smooth", type=Path, help="Path to smooth.exe (default: out or target/release, target/fast, target/debug)")
    args = parser.parse_args()
    src = HERE / args.script
    if src.parent != HERE or src.suffix != ".py" or not src.stem.isascii() or not src.stem.isidentifier():
        parser.error("Use a filename such as main.py in the python folder")
    candidates = [args.smooth] if args.smooth else [
        OUT / "smooth.exe",
        HERE.parent / "target" / "release" / "smooth.exe",
        HERE.parent / "target" / "fast" / "smooth.exe",
        HERE.parent / "target" / "debug" / "smooth.exe",
    ]
    smooth = next((p.resolve() for p in candidates if p.is_file()), None)
    if smooth is None:
        parser.error("Missing smooth.exe. Run in the project root: cargo build --locked --release --bin smooth")
    home = OUT / ("lab-" + src.stem)
    plugin = home / "plugins" / src.stem
    preview = home / "preview"
    plugin.mkdir(parents=True, exist_ok=True)
    preview.mkdir(parents=True, exist_ok=True)
    for old in preview.glob("panel-*.png"):
        old.unlink()
    env = dict(os.environ, SMOOTH_HOME=str(home))
    shutil.copyfile(src, plugin / "main.py")
    shutil.copyfile(HERE / "smooth_plugin.py", plugin / "smooth_plugin.py")
    command = [sys.executable, "-B", "-S", "main.py"]
    manifest = subprocess.run(command + ["--manifest"], cwd=plugin, env=env, input=b"",
                              stdout=subprocess.PIPE, check=True, timeout=10).stdout
    entries = tomllib.loads(manifest.decode())["islands"]
    keys = [entry["id"] for entry in entries]
    (plugin / "plugin.toml").write_bytes(manifest)

    if args.recorded:
        if args.click:
            parser.error("--recorded cannot take clicks")
        faces = json.loads(args.recorded.read_bytes())
    else:
        events = [{"update": keys}]
        for click in args.click:
            key, sep, value = click.partition("=")
            if key not in keys or not sep:
                parser.error(f"Use --click KEY=ID. Keys: {keys}")
            events.append({"island": key, "click": value})
        requests = "".join(json.dumps(event) + "\n" for event in events)
        result = subprocess.run(command, cwd=plugin, env=env, input=requests.encode(),
                                stdout=subprocess.PIPE, check=True, timeout=15)
        faces = {}
        for line in result.stdout.splitlines():
            faces.update(json.loads(line)["updates"])

    def render(view, filename, *options):
        subprocess.run([smooth, "--render", view, preview / filename, "ru", *options],
                       cwd=preview, env=env, check=True, timeout=30)

    group = []
    for entry in entries:
        key = entry["id"]
        face = faces[key]
        group.append(dict(entry, face=face))
        print(f"{key}: {face['text']}")
        if face.get("panel"):
            (preview / f"panel-{key}.json").write_text(json.dumps(face, ensure_ascii=False), encoding="utf-8")
            render("widget-plugin", f"panel-{key}.png", f"plugin-json=panel-{key}.json", "plugin-name=" + entry["name"])
            for row in face["panel"]:
                if row.get("id"):
                    print(f"  {row['title']} -> --click {key}={row['id']}")
    (preview / "group.json").write_text(json.dumps(group, ensure_ascii=False), encoding="utf-8")
    width = max(640, 165 * len(keys))
    render("bar", "bar.png", "plugin-group=group.json", f"screen={width}x1080")
    render("settings-islands", "settings.png", "plugin-group=group.json", "scroll=855")
    print(preview)


if __name__ == "__main__":
    main()

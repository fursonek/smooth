"""Put a Python island script into Smooth's plugins folder and build plugin.toml.

Run without SMOOTH_HOME: installs into %LOCALAPPDATA%\\Smooth\\plugins.
With SMOOTH_HOME set: installs into %SMOOTH_HOME%\\plugins.
Existing main.py in the plugin folder is kept (use --force to replace it).
"""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import sys

HERE = Path(__file__).resolve().parent


def main():
    if not sys.stdout.isatty():
        sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", help="plugin folder name: 1-64 ASCII letters, digits, - or _")
    parser.add_argument("script", nargs="?", default="main.py", help="Python file next to new_island.py (default: main.py)")
    parser.add_argument("--force", action="store_true", help="replace an existing main.py in the plugin folder")
    args = parser.parse_args()
    if not (1 <= len(args.folder) <= 64 and all(c.isascii() and (c.isalnum() or c in "-_") for c in args.folder)):
        parser.error("Use 1-64 ASCII letters, digits, - or _ for the folder name")
    src = HERE / args.script
    if src.parent != HERE or src.suffix != ".py" or not src.stem.isascii() or not src.stem.isidentifier():
        parser.error("Use a filename such as main.py or monitor.py from the python folder")
    base = Path(os.environ["SMOOTH_HOME"]) if os.environ.get("SMOOTH_HOME") else Path(os.environ.get("LOCALAPPDATA") or Path.home()) / "Smooth"
    dest = base / "plugins" / args.folder
    dest.mkdir(parents=True, exist_ok=True)
    target = dest / "main.py"
    if target.exists() and not args.force:
        print(f"Kept existing {target} (use --force to replace it with {src.name})")
    else:
        shutil.copyfile(src, target)
    shutil.copyfile(HERE / "smooth_plugin.py", dest / "smooth_plugin.py")
    command = [sys.executable, "-B", "-S", "main.py"]
    manifest = subprocess.run(command + ["--manifest"], cwd=dest, env=dict(os.environ, SMOOTH_HOME=str(base)),
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=20)
    if manifest.returncode != 0:
        sys.stderr.buffer.write(manifest.stderr)
        print(f"Could not build plugin.toml: {target} failed to run. Fix it and run this command again.")
        return 1
    (dest / "plugin.toml").write_bytes(manifest.stdout)
    print(f"Plugin folder: {dest}")
    print(f"Manifest: {dest / 'plugin.toml'}")
    print("Now start Smooth (or restart it if it is running).")
    print("Open Settings -> Islands -> Plugins (at the bottom of the Islands page),")
    print(f"find the islands of '{args.folder}' and choose Left, Middle or Right for each one.")
    return 0


if __name__ == "__main__":
    sys.exit(main())

"""Create the Windows x64 aggregate without bundling any radio, driver or private state."""
import hashlib
import re
import sys
import zipfile
from pathlib import Path

tag = sys.argv[1]
if not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag):
    raise ValueError("Expected vMAJOR.MINOR.PATCH")
add = Path("extras/airdrop")
daemon = (add / "target/release/airdrop-send.exe").read_bytes()
smooth = Path("target/release/smooth.exe").read_bytes()
template = (add / "Install-SmoothAirDrop.ps1.in").read_text(encoding="ascii")
if template.count("@DAEMON_SHA256@") != 1:
    raise ValueError("Installer must pin exactly one daemon")
installer = template.replace("@DAEMON_SHA256@", hashlib.sha256(daemon).hexdigest().upper())
out = Path(sys.argv[2])
out.mkdir(exist_ok=True, parents=True)
archive = out / f"Smooth-Custom-{tag[1:]}-Win64.zip"
with zipfile.ZipFile(archive, "x", compression=zipfile.ZIP_DEFLATED) as z:
    z.writestr("smooth.exe", smooth)
    z.write("LICENSE")
    z.write("docs/airdrop.md", "README-AirDrop.md")
    z.writestr("AirDrop/airdrop-send.exe", daemon)
    z.writestr("AirDrop/Install-SmoothAirDrop.ps1", installer)
    for name in ["NOTICE.md", "LICENSE", "crates/airdrop-proto/LICENSE.owly"]:
        z.write(add / name, "AirDrop/" + Path(name).name)
    # Include the complete corresponding source for the separate GPLv2 executable.
    for name in ["Cargo.toml", "Cargo.lock", "Install-SmoothAirDrop.ps1.in", "NOTICE.md", "LICENSE"]:
        z.write(add / name, "AirDrop/source/" + name)
    for f in sorted((add / "crates").rglob("*")):
        if f.is_file():
            name = f.relative_to(add).as_posix()
            if f.is_symlink() or (f.suffix != ".rs" and f.name not in ["Cargo.toml", "LICENSE.owly", "apple_root_ca.der"]):
                raise ValueError(f"Unexpected input {name}")
            if f.suffix == ".der" and hashlib.sha256(f.read_bytes()).hexdigest() != "b0b1730ecbc7ff4505142c49f1295e6eda6bcaed7e2c68c5be91b5a11001f024":
                raise ValueError("Unexpected trust anchor")
            z.write(f, "AirDrop/source/" + name)
with zipfile.ZipFile(archive) as z:
    if z.testzip() or z.read("smooth.exe") != smooth or z.read("AirDrop/airdrop-send.exe") != daemon:
        raise ValueError("Archive validation failed")
print(archive, hashlib.sha256(archive.read_bytes()).hexdigest())

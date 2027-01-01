#!/bin/bash
# Build an FHS-compliant .deb package for the unofficial Smooth Linux port.
# Requires `make package` artifacts in linux/target/package/ (never bundles .dev/ OCR).
set -euo pipefail

cd "$(dirname "$0")/.."
ROOT_DIR="$PWD"
PKG_SRC="$ROOT_DIR/target/package"

if [[ ! -x "$PKG_SRC/smoothd" || ! -x "$PKG_SRC/smooth-guard" || ! -f "$PKG_SRC/libsmooth_motion_gi.so" || ! -f "$PKG_SRC/Smooth-1.0.typelib" ]]; then
    echo "Run 'make package' first to build target/package/." >&2
    exit 1
fi

VERSION="$(awk -F'"' '/^version = /{print $2; exit}' Cargo.toml)"
REV="${DEB_REVISION:-1}"
ARCH="$(dpkg --print-architecture)"
PKG_NAME="smooth-linux"
DEB_FILE="${PKG_NAME}_${VERSION}-${REV}_${ARCH}.deb"
OUT_DIR="$ROOT_DIR/target/deb"
STAGE="$(mktemp -d "$ROOT_DIR/target/deb-stage.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT

mkdir -p "$OUT_DIR"
mkdir -p \
    "$STAGE/DEBIAN" \
    "$STAGE/usr/bin" \
    "$STAGE/usr/lib/$PKG_NAME" \
    "$STAGE/usr/share/applications" \
    "$STAGE/usr/share/doc/$PKG_NAME" \
    "$STAGE/usr/share/gnome-shell/extensions/smooth@fursonek.linux"

EXT_DIR="$STAGE/usr/share/gnome-shell/extensions/smooth@fursonek.linux"
LIB_DIR="$STAGE/usr/lib/$PKG_NAME"

# Architecture-dependent ELF binaries live under /usr/lib/smooth-linux.
install -m 0755 "$PKG_SRC/smoothd" "$LIB_DIR/smoothd"
install -m 0755 "$PKG_SRC/smooth-guard" "$LIB_DIR/smooth-guard"
install -m 0755 "$PKG_SRC/libsmooth_motion_gi.so" "$LIB_DIR/libsmooth_motion_gi.so"

# Extension static data, scripts, fonts, licenses, and GIR typelib live under /usr/share.
install -m 0644 "$ROOT_DIR/extension/metadata.json" "$EXT_DIR/metadata.json"
install -m 0644 "$ROOT_DIR/extension/"*.js "$EXT_DIR/"
install -m 0644 "$ROOT_DIR/extension/"*.ttf "$EXT_DIR/"
install -m 0644 "$ROOT_DIR/extension/"*.txt "$EXT_DIR/"
install -m 0644 "$PKG_SRC/Smooth-1.0.typelib" "$EXT_DIR/Smooth-1.0.typelib"
install -m 0755 "$ROOT_DIR/smooth" "$EXT_DIR/smooth"
install -m 0755 "$ROOT_DIR/extension/annotate" "$EXT_DIR/annotate"
install -m 0755 "$ROOT_DIR/extension/ddc" "$EXT_DIR/ddc"
install -m 0755 "$ROOT_DIR/extension/drag-source" "$EXT_DIR/drag-source"
touch "$EXT_DIR/.smooth-linux"
chmod 0644 "$EXT_DIR/.smooth-linux"

# Symlink ELF binaries into extension path so extension JS resolves them via this.path.
ln -s "../../../../lib/$PKG_NAME/smoothd" "$EXT_DIR/smoothd"
ln -s "../../../../lib/$PKG_NAME/smooth-guard" "$EXT_DIR/smooth-guard"
ln -s "../../../../lib/$PKG_NAME/libsmooth_motion_gi.so" "$EXT_DIR/libsmooth_motion_gi.so"

# Symlink Selawik fonts beside smoothd so std::env::current_exe().with_file_name(...) finds them.
for font in selawk.ttf selawksb.ttf selawkb.ttf; do
    ln -s "../../share/gnome-shell/extensions/smooth@fursonek.linux/$font" "$LIB_DIR/$font"
done

# Public CLI launcher symlink.
ln -s "../share/gnome-shell/extensions/smooth@fursonek.linux/smooth" "$STAGE/usr/bin/smooth"

# Desktop entry for app launcher discovery.
cat > "$STAGE/usr/share/applications/smooth-linux.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Smooth
Comment=Unofficial Smooth desktop shell for GNOME Shell 50
Exec=/usr/bin/smooth
Icon=preferences-desktop
Categories=Utility;
DESKTOP
chmod 0644 "$STAGE/usr/share/applications/smooth-linux.desktop"
desktop-file-validate "$STAGE/usr/share/applications/smooth-linux.desktop"

# Documentation and licensing notices.
install -m 0644 README.md SECURITY.md THIRD_PARTY_NOTICES.md CHANGELOG.md "$STAGE/usr/share/doc/$PKG_NAME/"
cat > "$STAGE/usr/share/doc/$PKG_NAME/copyright" <<'COPYRIGHT'
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: Smooth
Upstream-Contact: https://github.com/fursonek/smooth
Source: https://github.com/TrijalBurman/smooth

Files: *
Copyright: Smooth contributors (upstream) and Smooth Linux port contributors
License: GPL-3.0-only
 On Debian/Ubuntu systems, the complete text of the GNU General Public
 License version 3 can be found in /usr/share/common-licenses/GPL-3.

Files: crates/motion/* crates/shapes/* crates/compose/*
Copyright: Smooth contributors
License: MIT or Apache-2.0

Files: extension/selawk*.ttf
Copyright: 2015 Microsoft Corporation
License: OFL-1.1
 See /usr/share/gnome-shell/extensions/smooth@fursonek.linux/Selawik-LICENSE.txt.

Files: extension/SmoothSymbols.ttf
Copyright: 2020 Microsoft Corporation (derived from Fluent UI System Icons)
License: MIT
 See /usr/share/gnome-shell/extensions/smooth@fursonek.linux/Fluent-LICENSE.txt.
COPYRIGHT
chmod 0644 "$STAGE/usr/share/doc/$PKG_NAME/copyright"

# Compute shared library dependencies automatically via dpkg-shlibdeps.
mkdir -p "$STAGE/debian"
printf 'Source: %s\n\nPackage: %s\nArchitecture: %s\n' "$PKG_NAME" "$PKG_NAME" "$ARCH" > "$STAGE/debian/control"
SHLIBS_RAW="$(cd "$STAGE" && dpkg-shlibdeps -O \
    "usr/lib/$PKG_NAME/smoothd" \
    "usr/lib/$PKG_NAME/smooth-guard" \
    "usr/lib/$PKG_NAME/libsmooth_motion_gi.so")"
rm -rf "$STAGE/debian"
SHLIBS="${SHLIBS_RAW#shlibs:Depends=}"

INSTALLED_KB="$(du -sk "$STAGE/usr" | awk '{print $1}')"

DEPENDS="gnome-shell (>= 50), gnome-shell (<< 51), python3, python3-gi, python3-cairo, gir1.2-gtk-4.0, gir1.2-nm-1.0, gir1.2-upowerglib-1.0, libicu78 | libicu77 | libicu76 | libicu74"
if [[ -n "$SHLIBS" ]]; then
    DEPENDS="$SHLIBS, $DEPENDS"
fi

cat > "$STAGE/DEBIAN/control" <<CONTROL
Package: $PKG_NAME
Version: ${VERSION}-${REV}
Section: gnome
Priority: optional
Architecture: $ARCH
Installed-Size: $INSTALLED_KB
Maintainer: Smooth Linux Port Contributors <62022917+TrijalBurman@users.noreply.github.com>
Homepage: https://github.com/TrijalBurman/smooth
Depends: $DEPENDS
Recommends: curl, network-manager, power-profiles-daemon, bluez, tesseract-ocr, tesseract-ocr-eng, ddcutil, localsearch, zenity
Description: Unofficial community port of Smooth for GNOME Shell 50 (Wayland)
 Smooth replaces the Ubuntu Dock, Start menu, Alt+Tab switcher, and quick
 settings with a floating bar of glass islands and a dynamic pill panel.
 .
 This package is an unofficial community Linux port of fursonek/smooth
 targeting Ubuntu 26.04, GNOME Shell 50, and Mutter on Wayland. It reuses
 upstream smooth-core, smooth-motion, and smooth-shapes crates with a native
 smoothd daemon, GNOME Shell 50 extension, XChaCha20-Poly1305 clipboard
 encryption, and a pidfd-based crash recovery guard.
CONTROL
chmod 0644 "$STAGE/DEBIAN/control"

cat > "$STAGE/DEBIAN/postinst" <<'POSTINST'
#!/bin/sh
set -e
if [ "$1" = "configure" ]; then
    echo "Smooth for GNOME Shell 50 has been installed."
    echo "  - If migrating from a local source install, run: ~/.local/bin/smooth --uninstall"
    echo "  - Sign out and back in once so GNOME Shell 50 discovers the extension."
    echo "  - Then enable login startup: smooth --autostart on"
    echo "  - Test alongside Ubuntu Dock first: smooth --try"
    echo "  - Emergency dock restore: smooth --restore"
fi
exit 0
POSTINST
chmod 0755 "$STAGE/DEBIAN/postinst"

cat > "$STAGE/DEBIAN/prerm" <<'PRERM'
#!/bin/sh
set -e
if [ "$1" = "remove" ]; then
    echo "If Smooth is active in your desktop session, run 'smooth --quit' first"
    echo "to restore Ubuntu Dock cleanly, and 'smooth --autostart off' to clear login startup."
fi
exit 0
PRERM
chmod 0755 "$STAGE/DEBIAN/prerm"

# Generate checksums for installed regular files.
(cd "$STAGE" && find usr -type f | sort | xargs md5sum > DEBIAN/md5sums)
chmod 0644 "$STAGE/DEBIAN/md5sums"

# Normalize all directory permissions so unpacking never alters / or /usr modes.
find "$STAGE" -type d -exec chmod 0755 {} +

# Normalize timestamps if SOURCE_DATE_EPOCH is provided (or default to latest git commit time).
if [[ -z "${SOURCE_DATE_EPOCH:-}" ]] && command -v git >/dev/null 2>&1; then
    SOURCE_DATE_EPOCH="$(git log -1 --format=%ct 2>/dev/null || date +%s)"
fi
if [[ -n "${SOURCE_DATE_EPOCH:-}" ]]; then
    find "$STAGE" -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +
fi

dpkg-deb --root-owner-group --build "$STAGE" "$OUT_DIR/$DEB_FILE"
(cd "$OUT_DIR" && sha256sum "$DEB_FILE" > "${DEB_FILE}.sha256")
echo "Built $OUT_DIR/$DEB_FILE"
cat "$OUT_DIR/${DEB_FILE}.sha256"

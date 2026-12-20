#!/usr/bin/env bash
# Build chummer-rs and install it for the current user.
#   ./install.sh                     the dev channel: chummer-rs-dev, "chummer-rs (dev)"
#   CHANNEL=delta ./install.sh       chummer-rs-delta, "chummer-rs (delta)"
#   CHANNEL=stable ./install.sh      chummer-rs
#   PREFIX=/usr/local sudo -E ./install.sh
# The channels install side by side: each has its own programs, folders
# and launcher (see crates/chummer-brand). The GUI is never installed as
# `chummer`, so it never replaces another launcher (for example one that
# runs Chummer5a under Wine).
set -euo pipefail
PREFIX="${PREFIX:-$HOME/.local}"
CHANNEL="${CHANNEL:-dev}"
cd "$(dirname "$0")"

case "$CHANNEL" in
    stable) suffix="";       name="chummer-rs" ;;
    delta)  suffix="-delta"; name="chummer-rs (delta)" ;;
    dev)    suffix="-dev";   name="chummer-rs (dev)" ;;
    *) echo "CHANNEL must be stable, delta or dev" >&2; exit 1 ;;
esac
app="chummer-rs$suffix"

CHUMMER_CHANNEL="$CHANNEL" cargo build --release -p chummer-gui -p chummer-cli -p chummer-authority

for p in chummer-rs chummer-cli chummer-authority; do
    install -Dm755 "target/release/$p" "$PREFIX/bin/$p$suffix"
done

# The program's resources go in share/<app>/resources. In ~/.local,
# share/<app> is also the user's own data folder (custom data, sheets,
# kits, backups...), so only the resources folder is replaced.
share="$PREFIX/share/$app"
res="$share/resources"
if [ -d "$share/data" ]; then
    # An older install.sh put the resources directly in $share. Remove
    # what it installed; files the user added to sheets/ or customdata/
    # stay.
    rm -rf "$share/data" "$share/lang" "$share/export" "$share/xml_license.txt"
    for d in sheets customdata; do
        [ -d "$share/$d" ] || continue
        for f in resources/"$d"/*; do
            rm -rf "$share/$d/$(basename "$f")"
        done
    done
fi
rm -rf "$res"
mkdir -p "$res"
cp -r resources/data resources/lang resources/sheets resources/customdata resources/export "$res/"
# The book viewer's pdfium, when fetched (tools/fetch-pdfium).
if [ -d resources/pdfium ]; then
    rm -rf "$res/pdfium"
    cp -r resources/pdfium "$res/"
else
    echo "No pdfium: books open in your PDF viewer. Run tools/fetch-pdfium for the app's own viewer."
fi
install -Dm644 resources/xml_license.txt "$res/xml_license.txt"

desktop="$PREFIX/share/applications/$app.desktop"
install -Dm644 packaging/chummer-rs.desktop "$desktop"
# Launchers may not have $PREFIX/bin on PATH.
sed -i -e "s|^Exec=chummer-rs |Exec=$PREFIX/bin/$app |" \
       -e "s|^Name=.*|Name=$name|" \
       -e "s|^StartupWMClass=.*|StartupWMClass=$app|" "$desktop"
if [ "$CHANNEL" != stable ]; then
    # Invite links and file types belong to the stable app.
    sed -i -e "s|x-scheme-handler/chummer-rs;||" "$desktop"
fi
install -Dm644 packaging/chummer-rs-mime.xml "$PREFIX/share/mime/packages/chummer-rs.xml"
install -Dm644 packaging/chummer-rs.svg "$PREFIX/share/icons/hicolor/scalable/apps/chummer-rs.svg"
if [ "$CHANNEL" = dev ]; then
    # Dev builds wear a red logo, to tell them apart.
    install -Dm644 packaging/chummer-rs-dev.svg "$PREFIX/share/icons/hicolor/scalable/apps/chummer-rs-dev.svg"
    sed -i -e "s|^Icon=.*|Icon=chummer-rs-dev|" "$desktop"
fi
command -v update-mime-database >/dev/null && update-mime-database "$PREFIX/share/mime" || true
command -v update-desktop-database >/dev/null && update-desktop-database "$PREFIX/share/applications" || true
if [ "$CHANNEL" = stable ]; then
    # Open invite links (chummer-rs://join/...) with chummer-rs.
    command -v xdg-mime >/dev/null && xdg-mime default chummer-rs.desktop x-scheme-handler/chummer-rs || true
fi

echo "Installed $name: chummer-rs$suffix, chummer-cli$suffix and chummer-authority$suffix in $PREFIX/bin"

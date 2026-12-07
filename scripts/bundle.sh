#!/bin/sh
# Build the app as a macOS bundle, and optionally sign it, have Apple
# notarize it, and make the files a release consists of.
#
#   scripts/bundle.sh                 the bundle, signed for this Mac only
#   SIGN_IDENTITY="Developer ID Application" scripts/bundle.sh
#                                     signed for distribution
#   SIGN_IDENTITY=... NOTARY_PROFILE=name scripts/bundle.sh
#                                     and notarized, using credentials
#                                     saved with
#                                     `xcrun notarytool store-credentials name`
#                                     (NOTARY_KEYCHAIN: the keychain they are
#                                     in, if not the usual one)
#
# Everything lands in target/bundle/:
#   <Name>.app               the app
#   <Name>-<version>.zip     what the app downloads to update itself
#   <Name>-<version>.dmg     what a person downloads to install it
#   <Name>.dmg               the same, under a name that does not change
#                            (so that one link always gets the newest)
#   latest.json              the update feed naming that version
#
# What the app is called, its identifier and where it looks for updates are
# in packaging/app.env.
set -eu

cd "$(dirname "$0")/.."
. packaging/app.env

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
[ -n "$version" ] || { echo "no version in Cargo.toml" >&2; exit 1; }
identity=${SIGN_IDENTITY:--}
if [ -n "${RELEASE_REPO:-}" ]; then
    : "${UPDATE_FEED:=https://github.com/$RELEASE_REPO/releases/latest/download/latest.json}"
    : "${DOWNLOAD_BASE:=https://github.com/$RELEASE_REPO/releases/download}"
fi
# One submission to the notary service, ended if it has not finished in
# ten minutes: it takes one or two when it works, and has hung on
# connecting, with nothing sent, for as long as it was left. (perl's alarm
# outlasts the exec, and xcrun becomes the tool, so the signal reaches
# notarytool itself.)
notary_once() {
    if [ -n "${NOTARY_KEYCHAIN:-}" ]; then
        perl -e 'alarm shift; exec @ARGV or die "$!\n"' 600 \
            xcrun notarytool submit "$1" --keychain-profile "$NOTARY_PROFILE" \
            --keychain "$NOTARY_KEYCHAIN" --wait
    else
        perl -e 'alarm shift; exec @ARGV or die "$!\n"' 600 \
            xcrun notarytool submit "$1" --keychain-profile "$NOTARY_PROFILE" --wait
    fi
}
# Tried three times before giving up, since a submission that hangs or
# fails once has gone through when sent again.
notary() {
    tries=1
    until notary_once "$1"; do
        if [ "$tries" -ge 3 ]; then
            echo "notarizing $1 failed $tries times" >&2
            return 1
        fi
        tries=$((tries + 1))
        echo "== notarizing again (try $tries of 3)"
    done
}
out=target/bundle
app="$out/$APP_NAME.app"
file=$(printf '%s' "$APP_NAME" | tr ' ' '-')
zip="$out/$file-$version.zip"
dmg="$out/$file-$version.dmg"

echo "== building $APP_NAME $version"
# The updater is told at build time where to look and what it is part of.
# The compiler leaves the paths of the sources it read in the program (in
# what a panic prints), and those under the home folder name whoever built
# it: they are written as ~ instead.
HEXCODE_UPDATE_FEED="$UPDATE_FEED" HEXCODE_BUNDLE_ID="$BUNDLE_ID" \
    RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$HOME=~" \
    cargo build --release --locked

rm -rf "$out"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/hexcode "$app/Contents/MacOS/hexcode"
# The agent for other machines is the same program. The app's own copy is
# signed as part of the bundle and will not run outside it, so a second copy
# goes in, signed to stand alone.
cp target/release/hexcode "$app/Contents/MacOS/hexcode-agent"
cp packaging/icon.icns "$app/Contents/Resources/icon.icns"
# The licence of what is in the app that others made (the terminal themes).
cp THIRD-PARTY-NOTICES.md "$app/Contents/Resources/THIRD-PARTY-NOTICES.md"
sed -e "s/@APP_NAME@/$APP_NAME/g" \
    -e "s/@BUNDLE_ID@/$BUNDLE_ID/g" \
    -e "s/@VERSION@/$version/g" \
    -e "s/@MIN_MACOS@/$MIN_MACOS/g" \
    packaging/Info.plist.in > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist" > /dev/null

echo "== signing as: $identity"
if [ "$identity" = "-" ]; then
    # For this Mac only: no hardened runtime, no timestamp.
    codesign --force --identifier "$BUNDLE_ID.agent" --sign - "$app/Contents/MacOS/hexcode-agent"
    codesign --force --sign - "$app"
else
    # Inside first: the bundle's signature seals what is in it.
    codesign --force --options runtime --timestamp \
        --identifier "$BUNDLE_ID.agent" \
        --sign "$identity" "$app/Contents/MacOS/hexcode-agent"
    codesign --force --options runtime --timestamp \
        --entitlements packaging/entitlements.plist \
        --sign "$identity" "$app"
fi
codesign --verify --deep --strict "$app"

archive() {
    rm -f "$zip"
    ditto -c -k --keepParent "$app" "$zip"
}
archive

if [ -n "${NOTARY_PROFILE:-}" ]; then
    [ "$identity" != "-" ] || { echo "notarizing needs a Developer ID signature" >&2; exit 1; }
    echo "== notarizing the app"
    notary "$zip"
    xcrun stapler staple "$app"
    # The archive again, now that the app carries its ticket.
    archive
fi

echo "== disk image"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
ditto "$app" "$stage/$APP_NAME.app"
ln -s /Applications "$stage/Applications"
rm -f "$dmg"
hdiutil create -quiet -volname "$APP_NAME" -srcfolder "$stage" -ov -format UDZO "$dmg"
if [ "$identity" != "-" ]; then
    codesign --force --timestamp --sign "$identity" "$dmg"
fi
if [ -n "${NOTARY_PROFILE:-}" ]; then
    echo "== notarizing the disk image"
    notary "$dmg"
    xcrun stapler staple "$dmg"
fi

cp "$dmg" "$out/$file.dmg"

# The update feed: the newest version and where its archive will be.
if [ -n "$DOWNLOAD_BASE" ]; then
    # Its size lets the app show how far a download has got. A feed that
    # is not JSON would stop every installed copy updating, so the size is
    # checked to be a number before it is written.
    size=$(wc -c < "$zip" | tr -d '[:space:]')
    case "$size" in
        ''|*[!0-9]*) echo "cannot tell the size of $zip" >&2; exit 1 ;;
    esac
    printf '{"version":"%s","url":"%s/v%s/%s","size":%s}\n' \
        "$version" "$DOWNLOAD_BASE" "$version" "$(basename "$zip")" \
        "$size" > "$out/latest.json"
fi

echo "== done"
ls -lh "$out"

#!/bin/sh
# Publish a release from this Mac: build, sign and notarize the app, then
# put its files in a GitHub release that installed copies update from.
# (Pushing a tag does the same on GitHub, once the secrets it needs are
# there: see .github/workflows/release.yml.)
#
#   scripts/release.sh
#
# The version is the one in Cargo.toml: raise it first, and say what changed
# in changelog.txt, whose entry becomes the release's notes. Needs the Developer
# ID certificate in the keychain, notary credentials saved once with
#   xcrun notarytool store-credentials hexcode-notary
# (or another name, given as NOTARY_PROFILE), and `gh` signed in.
set -eu

cd "$(dirname "$0")/.."
. packaging/app.env
[ -n "${RELEASE_REPO:-}" ] || { echo "packaging/app.env names no RELEASE_REPO" >&2; exit 1; }
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
tag="v$version"
notes=$(scripts/notes.sh "$version")
if gh release view "$tag" --repo "$RELEASE_REPO" > /dev/null 2>&1; then
    echo "$RELEASE_REPO already has a release $tag: raise the version in Cargo.toml" >&2
    exit 1
fi

cargo test --locked
SIGN_IDENTITY="${SIGN_IDENTITY:-Developer ID Application}" \
    NOTARY_PROFILE="${NOTARY_PROFILE:-hexcode-notary}" scripts/bundle.sh

# What Gatekeeper will make of it on someone else's Mac.
spctl --assess --type execute "target/bundle/$APP_NAME.app"

gh release create "$tag" --repo "$RELEASE_REPO" --title "$tag" \
    --notes "$notes" \
    target/bundle/*.dmg target/bundle/*.zip target/bundle/latest.json
echo "published: https://github.com/$RELEASE_REPO/releases/tag/$tag"

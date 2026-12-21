#!/bin/bash
# Builds the Mac app for both processors. Signs and notarises it if the credentials are there; without them the
# package is not signed by anybody, says so in its name, and other Macs refuse to open it on a double click.
#
# usage: scripts/build-mac.sh [--app-only]
#
# Credentials come from the environment only. Never put them into a file in this repository.
#   APPLE_SIGNING_IDENTITY       "Developer ID Application: Name (TEAMID)"
# where the certificate is not in the keychain already (on a build server):
#   APPLE_CERTIFICATE            the exported .p12, base64
#   APPLE_CERTIFICATE_PASSWORD
# to notarise, an App Store Connect key:
#   APPLE_API_ISSUER  APPLE_API_KEY (its id)  APPLE_API_KEY_PATH (the .p8 file)
set -euo pipefail
cd "$(dirname "$0")/.."
target=universal-apple-darwin
out="${CARGO_TARGET_DIR:-target}/$target/release/bundle"
bundles=app,dmg
[ "${1:-}" = "--app-only" ] && bundles=app

# an empty variable means "not set", as build servers pass missing secrets
for v in APPLE_SIGNING_IDENTITY APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_API_ISSUER APPLE_API_KEY APPLE_API_KEY_PATH; do
  [ -n "${!v:-}" ] || unset "$v"
done
have() { local v; for v in "$@"; do [ -n "${!v:-}" ] || return 1; done; }

signed=no
if have APPLE_SIGNING_IDENTITY; then
  have APPLE_API_ISSUER APPLE_API_KEY APPLE_API_KEY_PATH || { echo "signing without notarising is of no use: set APPLE_API_ISSUER, APPLE_API_KEY and APPLE_API_KEY_PATH" >&2; exit 1; }
  signed=yes
elif have APPLE_CERTIFICATE || have APPLE_API_KEY; then
  echo "some credentials are set, but not APPLE_SIGNING_IDENTITY" >&2; exit 1
fi

rm -rf "$out"
npx tauri build --target "$target" --bundles "$bundles" -- --locked
app="$out/macos/Still Moves.app"
archs=$(lipo -archs "$app/Contents/MacOS/still-moves")
[[ $archs == *x86_64* && $archs == *arm64* ]] || { echo "not for both processors: $archs" >&2; exit 1; }
codesign --verify --deep --strict "$app"

if [ $signed = yes ]; then
  codesign -dv "$app" 2>&1 | grep -q "^TeamIdentifier=not set" && { echo "not signed with the developer identity" >&2; exit 1; }
  xcrun stapler validate "$app"
  spctl --assess --type execute --verbose=2 "$app"
  if [ $bundles = app,dmg ]; then
    dmg=$(ls "$out"/dmg/*.dmg)
    xcrun notarytool submit "$dmg" --wait --issuer "$APPLE_API_ISSUER" --key-id "$APPLE_API_KEY" --key "$APPLE_API_KEY_PATH"
    xcrun stapler staple "$dmg"
    spctl --assess --type open --context context:primary-signature --verbose=2 "$dmg"
  fi
  echo "signed and notarised: $out"
else
  if [ $bundles = app,dmg ]; then
    for dmg in "$out"/dmg/*.dmg; do mv "$dmg" "${dmg%.dmg}-unsigned.dmg"; done
  fi
  echo "NOT signed: $out"
fi

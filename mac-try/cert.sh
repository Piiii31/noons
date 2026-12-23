#!/bin/bash
# cert.sh: does a certificate of our own keep the permission when an app changes? With a certificate
# made here for this one run.
. "$(dirname "$0")/lib.sh"
certificate=$PWD/../.github/mac-certificate.sh

made() {
  bash "$certificate" make "$out/own" || return 1
  export MAC_CERTIFICATE="$(base64 < "$out/own/noon.p12")" MAC_CERTIFICATE_PASSWORD="$(cat "$out/own/password.txt")"
  bash "$certificate" use; cat "$GITHUB_ENV"
  security find-identity -p codesigning; security find-identity -v -p codesigning
}

# A small app that writes down whether it may control the computer: app VERSION
app() {
  local at=$out/Try.app
  rm -rf "$at"; mkdir -p "$at/Contents/MacOS"; cp "$bin/ax" "$at/Contents/MacOS/try"
  plutil -create xml1 "$at/Contents/Info.plist"
  plutil -insert CFBundleIdentifier -string dev.noon.try "$at/Contents/Info.plist"
  plutil -insert CFBundleExecutable -string try "$at/Contents/Info.plist"
  plutil -insert CFBundlePackageType -string APPL "$at/Contents/Info.plist"
  plutil -insert CFBundleShortVersionString -string "$1" "$at/Contents/Info.plist"
}
may() {
  rm -f "$out/may.txt"; open -n -W --stdout "$out/may.txt" "$out/Try.app" --args trusted
  echo "$1: $(cat "$out/may.txt")"; codesign -d -r- "$out/Try.app" 2>&1 | grep designated
}

signs() {
  local own; own=$(sed -n 's/^APPLE_SIGNING_IDENTITY=//p' "$GITHUB_ENV" | tail -1)
  app 1; codesign --force --sign "$own" --options runtime "$out/Try.app" && echo "signed by the fingerprint"
  app 1; codesign --force --sign Noon --options runtime "$out/Try.app" && echo "signed by the name"
  app 1; codesign --force --sign "$own" --options runtime "$out/Try.app" || {
    sudo security add-trusted-cert -d -r trustRoot -p codeSign -k /Library/Keychains/System.keychain "$out/own/noon.pem"
    codesign --force --sign "$own" --options runtime "$out/Try.app" && echo "signed once it is trusted"
  }
  codesign -dvvv "$out/Try.app"; codesign --verify --strict --verbose=2 "$out/Try.app"; spctl -a -vv "$out/Try.app"
  may "before it is allowed"
  allow "$out/Try.app" dev.noon.try; may "version 1, allowed"
  app 2; codesign --force --sign "$own" --options runtime "$out/Try.app"; may "version 2, by the same certificate"
  app 3; codesign --force --sign - "$out/Try.app"; may "version 3, by nobody"
}

part made
part signs
rm -rf "$out/own"
tell

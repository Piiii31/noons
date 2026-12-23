#!/bin/bash
# Starts Noon out of the installer that was just built, on a computer that is offline: everything
# it reads web pages and works in apps with has to come out of the installer.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(node -p "require('./app/src-tauri/tauri.conf.json').version")
work=$(mktemp -d)
app=$work/app data=$work/data parts="obscura playwright"
case "$(uname -s)" in
  *_NT-*)
    MSYS_NO_PATHCONV=1 msiexec /a "$(cygpath -w "target/release/bundle/msi/Noon_${version}_x64_en-US.msi")" \
      /qn "TARGETDIR=$(cygpath -w "$app")"
    tools=$app/PFiles/Noon/tools start=$app/PFiles/Noon/flowagent-desktop.exe
    data=$(cygpath -w "$data") parts="$parts freefall" ;;
  Darwin)
    app=target/universal-apple-darwin/release/bundle/macos/Noon.app/Contents
    tools=$app/Resources/tools start=$app/MacOS/flowagent-desktop ;;
  *)
    [ -n "${DISPLAY:-}" ] || exec xvfb-run -a bash .github/check-installer.sh
    dpkg-deb -x "target/release/bundle/deb/Noon_${version}_amd64.deb" "$app"
    tools=$app/usr/lib/Noon/tools start=$app/usr/bin/flowagent-desktop ;;
esac
ls -l "$tools"
# These computers have a Node.js, so Noon does not unpack its own.
ls "$tools"/node-*

FLOWAGENT_DATA=$data HTTPS_PROXY=http://127.0.0.1:9 $start &
trap "kill $!" EXIT
for _ in $(seq 120); do
  for part in $parts; do
    if compgen -G "$work/data/reach/$part-*" > /dev/null; then
      echo "Ready without the internet: $part"
      parts=${parts/$part/}
    fi
  done
  [ -n "${parts// /}" ] || exit 0
  sleep 2
done
echo "Not ready after four minutes: $parts"
exit 1

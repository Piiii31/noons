#!/bin/bash
# Noon's own certificate for the Mac. A Mac remembers that the person let Noon work in their apps
# only for as long as each version is signed by the same one. It is free, and the Mac still says
# that it does not know the maker.
#
#   bash .github/mac-certificate.sh new FOLDER    by the owner, once: makes it, keeps a copy in
#                                                 FOLDER, and gives it to the releases on GitHub
#   bash .github/mac-certificate.sh make FOLDER   only makes it
#   bash .github/mac-certificate.sh use           on GitHub's Mac: gets it ready to sign with
set -euo pipefail

make() {
  local folder=$1
  if [ -e "$folder/noon.p12" ]; then
    echo "$folder has one already. With another one each person would have to allow Noon again."
    exit 1
  fi
  mkdir -p "$folder"
  (
    umask 077
    cd "$folder"
    cat > about.txt <<END
[req]
distinguished_name = name
x509_extensions = use
prompt = no
[name]
CN = Noon
[use]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
END
    openssl rand -hex 24 | tr -d '\r\n' > password.txt
    openssl req -x509 -newkey rsa:2048 -nodes -days 7300 -config about.txt -keyout key.pem -out noon.pem 2> /dev/null
    # A Mac opens only files that are locked in this older way.
    openssl pkcs12 -export -in noon.pem -inkey key.pem -name Noon -out noon.p12 -passout file:password.txt \
      -certpbe PBE-SHA1-3DES -keypbe PBE-SHA1-3DES -macalg sha1
    rm key.pem about.txt
  )
  echo "The certificate is in $folder. Keep noon.p12 and password.txt in a safe place, such as your"
  echo "password manager: GitHub does not show them again."
}

send() {
  local folder=$1 repo
  repo=$(git remote get-url origin | sed -E 's#^.*github\.com[:/]##; s#\.git$##')
  GH_TOKEN=$(gh auth token --user "${repo%%/*}")
  export GH_TOKEN
  base64 < "$folder/noon.p12" | gh secret set MAC_CERTIFICATE --repo "$repo"
  gh secret set MAC_CERTIFICATE_PASSWORD --repo "$repo" < "$folder/password.txt"
  echo "The next release of $repo is signed with it."
}

use() {
  if [ -z "${MAC_CERTIFICATE:-}" ]; then
    echo "There is no certificate, so a Mac asks again after each update whether Noon may work in apps."
    return
  fi
  local keychain="$RUNNER_TEMP/noon.keychain-db" file="$RUNNER_TEMP/noon.p12" lock name
  lock=$(openssl rand -hex 24)
  base64 --decode <<< "$MAC_CERTIFICATE" > "$file"
  security create-keychain -p "$lock" "$keychain"
  security set-keychain-settings "$keychain"
  security unlock-keychain -p "$lock" "$keychain"
  security import "$file" -k "$keychain" -P "$MAC_CERTIFICATE_PASSWORD" -T /usr/bin/codesign
  rm "$file"
  # Else codesign waits for somebody to say yes in a window.
  security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$lock" "$keychain" > /dev/null
  security list-keychains -d user -s "$keychain" login.keychain-db
  # By its fingerprint: the Mac trusts no name that only we vouch for.
  name=$(security find-identity -p codesigning "$keychain" | sed -n 's/^ *1) \([0-9A-F]\{40\}\) .*/\1/p' | head -1)
  echo "APPLE_SIGNING_IDENTITY=${name:?The certificate cannot sign}" >> "$GITHUB_ENV"
}

case "${1:-}" in
  new) make "$2"; send "$2" ;;
  make) make "$2" ;;
  use) use ;;
  *) sed -n '2,10s/^# \{0,1\}//p' "$0" ;;
esac

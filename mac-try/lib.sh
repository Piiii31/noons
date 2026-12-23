# lib.sh: what the scripts here share. They run on GitHub's own Mac, never on a person's.
cd "$(dirname "$0")" || exit 1
out=$PWD/out bin=$PWD/../target/debug
mkdir -p "$out"
export NSUnbufferedIO=YES
# A Mac has no `timeout`.
t() { perl -e 'alarm shift; exec @ARGV' "$@"; }
ax() { t 60 "$bin/ax" "$@" 2>&1; }
# Uses Noon's own tools as a model would. The lines are piped in.
noon() { t 300 "$bin/probe" 2>&1; }
pid() { pgrep -x "$1" | head -1; }
shot() { t 15 screencapture -x "$out/$1.png"; }
front() { lsappinfo info -only name "$(lsappinfo front)"; }
# One part of the work: its words go to a file, and its name says when it was.
part() { echo "== $1 at $(date +%T)"; "$1" > "$out/$1.log" 2>&1; echo "   $(wc -l < "$out/$1.log") lines"; }
# At the end everything is in the job's own log too.
tell() { for one in "$out"/*.log; do echo "::group::$(basename "$one")"; cut -c1-600 "$one"; echo "::endgroup::"; done; }
# Lets a signed app control the computer, as a person does in the System Settings: allow APP ID
allow() {
  local db="/Library/Application Support/com.apple.TCC/TCC.db" req
  codesign -d -r- "$1" 2>&1 | sed -n 's/^.*designated => //p' > "$out/req.txt"
  csreq -r "$out/req.txt" -b "$out/req.bin" && req=$(xxd -p "$out/req.bin" | tr -d '\n')
  sudo sqlite3 "$db" "CREATE TEMP TABLE t AS SELECT * FROM access WHERE service='kTCCServiceAccessibility' AND client='/bin/bash' LIMIT 1;
    UPDATE t SET client='$2', client_type=0, auth_value=2, csreq=X'$req'; INSERT OR REPLACE INTO access SELECT * FROM t; SELECT changes();"
  sudo killall tccd; killall tccd; sleep 2
}

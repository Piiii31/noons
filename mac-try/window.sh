#!/bin/bash
# window.sh: Noon's own window on this Mac, with a stand-in for a model (hand.py). Pictures in out/.
. "$(dirname "$0")/lib.sh"
app=$PWD/../target/debug/bundle/macos/Noon.app
program=$app/Contents/MacOS/$(ls "$app/Contents/MacOS" | head -1)

# A folder of its own for Noon: data NAME APPS
data() {
  mkdir -p "$out/data-$1" "$HOME/work"
  cat > "$out/data-$1/settings.json" <<X
{"theme":"dark","welcomeDone":true,"notifyWhenDone":true,"defaultFolder":"$HOME/work","defaultModel":"lmstudio:hand","windowsApps":$2,"providerAddresses":{"lmstudio":"http://127.0.0.1:8190/v1"},"providerModels":{"lmstudio":["hand"]},"favoriteModels":["lmstudio:hand"]}
X
}
# Waits for the big window, which comes after the small one.
opened() {
  local i
  for i in $(seq 40); do
    ax top | tr -d '[],' | awk -v own="$1" '$4 == own && $(NF-1) > 900 { there = 1 } END { exit !there }' && break
    sleep 0.5
  done
  sleep 3
}
film() { local i; for i in 1 2 3 4 5 6 7 8 9 10; do shot "$1-$i"; sleep 0.5; done; }

signed() {
  codesign -dvvv "$app"; codesign -d -r- "$app"; codesign --verify --strict --verbose=2 "$app"
  plutil -p "$app/Contents/Info.plist"; system_profiler SPDisplaysDataType | grep -i -E "resolution|looks"
}

# Started from this shell it may use apps, as the shell may. Its pictures begin with $kind.
kind=
job() {
  defaults write com.apple.TextEdit NSShowAppCentricOpenPanelInsteadOfUntitledFile -bool false
  data "one$kind" true; cp plan-list.json "$out/plan.json"
  python3 hand.py 8190 "$out/plan.json" "$out/hand.txt" & hand=$!
  open -g -a TextEdit; "$out/form" > "$out/form-heard.txt" & form=$!
  FLOWAGENT_DATA=$out/data-one$kind "$program" > "$out/noon$kind.txt" 2>&1 & noon=$!
  opened $noon; ax flag $noon AXFrontmost true; sleep 1; ax top; shot "${kind}window"
  ax place "$(pid TextEdit)" 40 60 560 420; ax place $form 700 160 500 600
  ax focus $noon AXTextArea 15; sleep 0.5; ax type "Write my shopping list in TextEdit" 15; sleep 0.5; shot "${kind}written"
  ax key 36; ax press $noon Allow 10; shot "${kind}asked"; sleep 0.6; ax press $noon Allow 10; sleep 0.3
  ax flag $form AXFrontmost true; ax focus $form Diary; front
  ax person 11 & typist=$!
  film "${kind}job"; ax top; wait $typist; front
  ax value $form Diary > "$out/diary.txt"
  echo "lines whole: $(grep -c '^abcdefghij$' "$out/diary.txt") of $(grep -c . "$out/diary.txt")"
  ax value "$(pid TextEdit)" AXTextArea
  sleep 4; ax flag $noon AXFrontmost true; sleep 1; shot "${kind}answered"
}

# A second job, ended with a real click on the card.
stopped() {
  cp plan-long.json "$out/plan.json"
  ax focus $noon AXTextArea 5; ax type "Write a longer list" 15; ax key 36; sleep 1; ax press $noon Allow 4
  ax flag $form AXFrontmost true; ax focus $form Diary; sleep 2.5; shot "${kind}stop-1"; ax top
  # The card is Noon's own small window over the others: its Stop is at the right.
  local at; at=$(ax top | grep "pid $noon " | grep -v "layer 0 " | tr -d '[],' | awk '$NF < 200 { print int($(NF-3) + $(NF-1) - 46), int($(NF-2) + $NF / 2); exit }')
  echo "Stop is at $at"; ax click $at; sleep 0.4; shot "${kind}stop-2"; front; sleep 1.5; shot "${kind}stop-3"; ax type "typed" 10; sleep 8; front
  ax value "$(pid TextEdit)" AXTextArea
  ax value $form Diary | tail -1; ax flag $noon AXFrontmost true; sleep 1; shot "${kind}stopped"; ax top
}

# The names Noon's own page gives to a screen reader, and how it looks through its hands.
page() { ax dump $noon | cut -c1-260; ax menus $noon; }

# Opened as a person does, it is not allowed at first.
settings() {
  kill $noon; sleep 2; data two true
  open -n "$app" --env "FLOWAGENT_DATA=$out/data-two" --stdout "$out/noon-two.txt" --stderr "$out/noon-two-err.txt"; sleep 2
  noon=$(pgrep -f "Noon.app/Contents/MacOS" | head -1); opened "$noon"; ax flag "$noon" AXFrontmost true; sleep 1; shot settings-0
  ax press "$noon" Settings 5; sleep 1; ax press "$noon" "Web and apps" 5; sleep 2; shot settings-1
  ax every "$noon" "Open its settings"; ax press "$noon" "Open its settings" 3; sleep 6; shot settings-2; front
  killall "System Settings"; allow "$app" dev.flowagent.desktop
  ax flag "$noon" AXFrontmost true; sleep 3; shot settings-3; ax every "$noon" "Open its settings"
}

# The same on a screen like that of most Macs, which has two pixels for each point, if this one can.
sharp() {
  ax modes; local mode
  mode=$(ax modes | awk '/at 2$/ && $2 >= 1200 && $2 <= 1800 { print $1 + 0; exit }')
  [ -n "$mode" ] || { echo "no such mode"; return; }
  kill $hand $form $noon; killall TextEdit Noon; sleep 1; ax modes "$mode"
  kind=sharp-; job; stopped
}

swiftc -swift-version 5 -o "$out/form" form.swift || echo "THE FORM DID NOT COMPILE"
for one in signed job stopped page settings sharp; do part $one; done
kill $hand $form $noon
for one in noon noonsharp- form-heard noon-two noon-two-err hand; do [ -f "$out/$one.txt" ] && cp "$out/$one.txt" "$out/$one.log"; done
tell

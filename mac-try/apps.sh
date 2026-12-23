#!/bin/bash
# apps.sh PART...: tries Noon's hands in the apps of this Mac. What comes of it goes to out/.
. "$(dirname "$0")/lib.sh"

facts() {
  sw_vers; uname -m; csrutil status; system_profiler SPDisplaysDataType | grep -i -E "resolution|looks|display"
  ax modes; ax trusted; ax idle; ax key 56; ax idle; ax top; front
  sudo sqlite3 "/Library/Application Support/com.apple.TCC/TCC.db" "SELECT service, client, auth_value FROM access WHERE service LIKE '%Accessib%' OR service LIKE '%Screen%' OR service LIKE '%PostEvent%'"
  ls /Applications /System/Applications /System/Cryptexes/App/System/Applications
}

# TextEdit as it is on a new Mac.
textedit_new() {
  noon <<X
list
open textedit
see textedit
X
  shot textedit_new; ax dump "$(pid TextEdit)"; killall TextEdit; sleep 1
}

textedit() {
  defaults write com.apple.TextEdit NSShowAppCentricOpenPanelInsteadOfUntitledFile -bool false
  noon <<X
open textedit
see textedit
textedit type "<textbox" "First line é 你好 🎉"
textedit add "<textbox" " and more"
~textedit click "Edit"
~textedit click "Select All"
~textedit key - ctrl+b
~textedit click "Format"
textedit click "Font"
~textedit click "Italic"
~textedit key - ctrl+s
see textedit
~textedit click "Cancel"
~textedit key "<textbox" tab
textedit key - ctrl+j
~textedit key - ctrl+n
list
X
  ax value "$(pid TextEdit)" AXTextArea
  shot textedit; ax dump "$(pid TextEdit)"; ax stable "$(pid TextEdit)"
}

# What the menus say while the app is behind and while it is in front, and whether they work behind.
menus() {
  local one app
  for one in TextEdit Calculator Safari form; do
    app=$(pid "$one"); [ -n "$app" ] || { open -g -a "$one"; sleep 3; app=$(pid "$one"); }
    ax flag "$(pid form)" AXFrontmost true; sleep 1; echo "--- $one behind: $(front)"
    ax menus "$app" > "$out/menus-$one-behind.txt"
    ax flag "$app" AXFrontmost true; sleep 1; echo "--- $one in front: $(front)"
    ax menus "$app" > "$out/menus-$one-front.txt"
    echo "off behind $(grep -c ^OFF "$out/menus-$one-behind.txt"), off in front $(grep -c ^OFF "$out/menus-$one-front.txt"), all $(grep -c . "$out/menus-$one-front.txt")"
    diff "$out/menus-$one-behind.txt" "$out/menus-$one-front.txt" | head -80
  done
  ax flag "$(pid form)" AXFrontmost true; sleep 1; echo "--- pressed behind: $(front)"
  app=$(pid TextEdit)
  ax menu "$app" "Edit/Select All" press; ax menu "$app" "Format/Font/Bold" press; ax menu "$app" "Format/Font/Bold" press
  ax window "$app" AXMain true; ax menu "$app" "Format/Font/Bold" press; front
  app=$(pid Calculator); ax menu "$app" "View/Scientific" press; ax menu "$app" "View/Basic" press; front
}

calculator() {
  noon <<X
open calculator
see calculator
calculator click "7"
calculator click "Seven"
calculator click "Multiply"
calculator click "×"
calculator click "6"
calculator click "Six"
calculator click "Equals"
calculator click "="
see calculator
calculator key - enter
calculator key - escape
calculator key - ctrl+c
X
  shot calculator; ax dump "$(pid Calculator)"
}

# These stay closed, whatever a model says.
kept() {
  open -g -a Terminal; open -g -a "System Settings"; open -g -a "Script Editor"; sleep 4
  noon <<X
list
open terminal
see terminal
open "system settings"
see "system settings"
open finder
see finder
see "script editor"
open "keychain access"
open passwords
open "activity monitor"
see dock
X
  killall Terminal "System Settings" "Script Editor"
}

form_facts() {
  local app; app=$(pid form)
  ax dump "$app"; ax stable "$app"; ax idle
  ax flag "$(pid TextEdit)" AXFrontmost true; sleep 1; front
  ax popup "$app" Colour; front
  ax popup "$app" More; front
  ax write "$app" "Your name" value "by value"; ax write "$app" "Your name" typed "by typing"; ax write "$app" Diary typed "a diary"
  ax write "$app" "City" value "Oslo"; ax value "$app" Key
  ax press "$app" "Ask me"; ax press "$app" "Keep" 3
  ax press "$app" "Sheet"; ax press "$app" "Yes" 3
  ax press "$app" "Slow"; sleep 5; ax press "$app" "Tip"; sleep 1; ax dump "$app" | grep -A6 -i popover; ax press "$app" "Inside" 3; front
}

form_noon() {
  noon <<X
see form
~form type "Your name" "Ana é 你好"
~form type "<textbox" "Second"
~form type "City" "Lima"
~form type "Colour" "Red"
form click "Colour"
form click "White"
form type "Colour" "Purple"
form click "More"
~form click "Copy it"
~form click "I agree"
~form click "Large"
~form type "Loud" "8"
~form key "Loud" right
~form click "Week"
~form click "Town 3"
~form scroll "Town 3" down
see form
~form scroll "<option" down
~form click "Two"
form click "Ask me"
form click "Keep"
form click "Sheet"
form click "Cancel"
form click "Tip"
form click "Inside"
~form click "Slow"
wait 5000
~form click "View"
~form click "Big"
form click "View"
~form key - ctrl+s
~form key - ctrl+a
form type "Diary" "One line"
~form add "Diary" " and another"
~form key "Your name" tab
~form key "Your name" ctrl+j
see form
X
}

# Somebody types in one app the whole time while Noon works in others behind it.
typed() {
  "$out/form" front > "$out/front-heard.txt" & local own=$!; sleep 3; front
  ax person 45 > "$out/person.txt" & local typist=$!; sleep 1
  noon <<X
~see textedit
~textedit type "<textbox" "Written while somebody types"
~textedit add "<textbox" ", and more."
~textedit click "Edit"
~textedit click "Select All"
~textedit key - ctrl+b
~see calculator
~calculator click "Clear"
~calculator click "7"
~textedit key "<textbox" tab
~see textedit
X
  shot typed; front; wait $typist; cat "$out/person.txt"; sleep 1
  ax value "$(pid TextEdit)" AXTextArea
  ax value $own Diary > "$out/diary.txt"
  echo "lines whole: $(grep -c '^abcdefghij$' "$out/diary.txt") of $(grep -c . "$out/diary.txt")"; grep -v '^abcdefghij$' "$out/diary.txt" | head
  kill $own
}

# One browser with the garden shop, behind the form: web NAME PROCESS PORT, once it is open at the second page.
web() {
  local name=$1 app port=$3; app=$(pid "$2")
  front; ax count "$app"; sleep 2; ax count "$app"
  ax flag "$app" AXManualAccessibility true; ax count "$app"; sleep 2; ax count "$app"
  ax flag "$app" AXEnhancedUserInterface true; ax count "$app"; sleep 2; ax count "$app"
  sed "s/BROWSER/$name/g; s/PORT/$port/g" web.txt | noon
  shot "$name"
  ax write "$app" "Your name" value "raw value"; ax write "$app" "Your name" typed "raw typed"; ax write "$app" "Letter" typed "raw letter"
  ax popup "$app" Colour; front; ax stable "$app"; ax dump "$app"
  echo "--- the page heard:"; cat "$out/$name-heard.txt"
}
safari() {
  python3 serve.py 8101 "$out/safari-heard.txt" & local shop=$!; sleep 1
  open -g -a Safari http://localhost:8101/second.html; sleep 6; web safari Safari 8101; kill $shop
}
chrome() {
  python3 serve.py 8102 "$out/chrome-heard.txt" & local shop=$!; sleep 1
  open -g -a "Google Chrome" --args --no-first-run --no-default-browser-check --use-mock-keychain http://localhost:8102/second.html
  sleep 8; web chrome "Google Chrome" 8102; kill $shop
}
firefox() {
  python3 serve.py 8103 "$out/firefox-heard.txt" & local shop=$!; sleep 1
  local own; own=$(mktemp -d); cat > "$own/user.js" <<X
user_pref("browser.aboutwelcome.enabled", false); user_pref("browser.preonboarding.enabled", false); user_pref("termsofuse.bypassNotification", true);
user_pref("datareporting.policy.dataSubmissionPolicyBypassNotification", true); user_pref("browser.shell.checkDefaultBrowser", false); user_pref("app.update.auto", false);
X
  open -g -a Firefox --args --profile "$own" http://localhost:8103/second.html
  sleep 10; web firefox firefox 8103; kill $shop
}

# Windows that do not show, and apps with nothing open.
hidden() {
  local app; app=$(pid TextEdit)
  ax flag "$(pid form)" AXFrontmost true
  ax window "$app" AXMinimized true; sleep 1
  printf '%s\n' list '~see textedit' '~textedit type "<textbox" "While it was small"' | noon
  ax flag "$app" AXHidden true; sleep 1; ax top
  printf '%s\n' list '~see textedit' '~textedit add "<textbox" " and hidden"' | noon
  t 20 osascript -e 'tell application "TextEdit" to close every document saving no'; sleep 1
  printf '%s\n' '~see textedit' '~open textedit' '~see textedit' | noon
  front; shot hidden
}

# Other apps, only looked at.
others() {
  local one
  for one in Notes Reminders Calendar Preview; do
    echo "--- $one"; printf '%s\n' "open $one" "see $one" | noon | cut -c1-200 | head -90; shot "other-$one"; front
  done
}

swiftc -swift-version 5 -o "$out/form" form.swift || echo "THE FORM DID NOT COMPILE"
"$out/form" > "$out/form-heard.txt" & sleep 3
ax flag "$(pid form)" AXFrontmost true
for one in "$@"; do part "$one"; done
cp "$out/form-heard.txt" "$out/form-heard.log"; killall form
tell

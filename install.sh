#!/bin/sh
# Vellarium: install for the current user (Linux), from a release archive or by building this folder.
#
#   sh install.sh              (build,) add the menu entry and the `vellarium` command
#   sh install.sh --with-deps  first install the build libraries with apt (asks for your password)
#
# Nothing is installed system-wide except the optional build libraries and fonts, which come from
# your distribution's own signed software sources. Vellarium itself never connects to the network.
set -eu
cd "$(dirname "$0")"
DIR=$(pwd)
say(){ printf '\n==> %s\n' "$*"; }
die(){ printf '\n!!  %s\n' "$*"; exit 1; }

WITH_DEPS=0
for a in "$@"; do
  case "$a" in
    --with-deps) WITH_DEPS=1 ;;
    -h|--help) sed -n '2,9p' "$0"; exit 0 ;;
    *) die "Unknown option: $a" ;;
  esac
done

# A release archive carries the program already built (bin/vellarium); a source folder builds it.
# (A source folder has Cargo.toml and always builds, so `git pull` then `sh install.sh` updates.)
PROGRAM="$DIR/bin/vellarium"
if [ -x "$PROGRAM" ] && [ ! -f "$DIR/Cargo.toml" ]; then PREBUILT=1; else PREBUILT=0; fi

if [ "$PREBUILT" = 0 ]; then
# Rust: the version this code is tested with (rust-toolchain / MSRV 1.95 or newer).
command -v cargo >/dev/null 2>&1 || { [ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"; }
if ! command -v cargo >/dev/null 2>&1; then
  die "Rust isn't installed. Install it from https://rustup.rs (then open a new terminal and run this again)."
fi

# System libraries the window and fonts need.
MISSING=""
for lib in gtk+-3.0 fontconfig freetype2 xkbcommon wayland-client x11; do
  pkg-config --exists "$lib" 2>/dev/null || MISSING="$MISSING $lib"
done
if [ -n "$MISSING" ]; then
  if [ "$WITH_DEPS" = 1 ] && command -v apt-get >/dev/null 2>&1; then
    say "Installing build libraries (sudo)"
    sudo apt-get update
    sudo apt-get install -y build-essential pkg-config \
      libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxrandr-dev libxi-dev \
      libgtk-3-dev libfontconfig1-dev libfreetype-dev alsa-utils curl
  else
    echo "Missing build libraries:$MISSING"
    echo "Run:  sh install.sh --with-deps   (Debian, Ubuntu, Mint), or install them yourself:"
    echo "  sudo apt-get install -y build-essential pkg-config libxkbcommon-dev libwayland-dev \\"
    echo "    libx11-dev libxcursor-dev libxrandr-dev libxi-dev libgtk-3-dev libfontconfig1-dev libfreetype-dev"
    exit 1
  fi
fi

# Spelling dictionaries, hyphenation and interface translations: craft-i18n at the version this code is
# tested with (craft-i18n.rev), built into the program. Vellarium never downloads them later.
I18N="$DIR/target/craft-i18n"
I18N_REV=$(tr -d '[:space:]' < "$DIR/craft-i18n.rev")
if command -v git >/dev/null 2>&1; then
  say "Fetching spelling dictionaries and translations (craft-i18n ${I18N_REV%"${I18N_REV#???????}"})"
  if [ ! -d "$I18N/.git" ]; then
    rm -rf "$I18N"; git clone -q --filter=blob:none https://github.com/storytold/craft-i18n "$I18N" || true
  fi
  if [ -d "$I18N/.git" ] && { git -C "$I18N" checkout -q "$I18N_REV" 2>/dev/null || { git -C "$I18N" fetch -q origin && git -C "$I18N" checkout -q "$I18N_REV"; }; }; then
    export CRAFT_I18N_DIR="$I18N"
  else
    echo "    Couldn't fetch them; building with the basic English word list and no translations."
  fi
else
  echo "    git isn't installed: building with the basic English word list and no translations."
fi

# Build. Some C++ parts need about 1.8 GB of memory per parallel job, so the job count follows
# the free memory, and a build that runs out tries again one job at a time.
set +e
MEM=$(free -m | awk '/^Mem:/{print $7}'); CPUS=$(nproc); J=$(( ${MEM:-2000} / 1800 ))
[ "$J" -lt 1 ] && J=1; [ "$J" -gt "$CPUS" ] && J=$CPUS
LOG="$DIR/target/vellarium-build.log"; mkdir -p "$DIR/target"
# Two builds: the word processor (with the system-call filter tool), then Vellarium Sheets, which
# lives in sheets/ as its own workspace (it's built on a different version of the interface toolkit).
build(){ { cargo build --release -p wordcraft -p vellarium-seccomp -j "$1" 2>&1; echo $? > "$DIR/target/.vellarium-status"; } | tee "$LOG"; ST=$(cat "$DIR/target/.vellarium-status"); }
build_sheets(){ { (cd "$DIR/sheets" && CARGO_TARGET_DIR="$DIR/target/sheets" cargo build --release -p gridcraft -j "$1") 2>&1; echo $? > "$DIR/target/.vellarium-status"; } | tee "$LOG"; ST=$(cat "$DIR/target/.vellarium-status"); }
say "Building the word processor with $J job(s). The first build takes a while; the last step sits quiet for some minutes."
build "$J"
if [ "$ST" != 0 ] && [ "$J" -gt 1 ] && grep -qiE 'signal: 9|Killed|out of memory' "$LOG"; then
  say "Ran out of memory; trying again one job at a time"
  build 1
fi
if [ "$ST" = 0 ]; then
  say "Building Vellarium Sheets, the spreadsheet"
  build_sheets "$J"
  if [ "$ST" != 0 ] && [ "$J" -gt 1 ] && grep -qiE 'signal: 9|Killed|out of memory' "$LOG"; then
    say "Ran out of memory; trying again one job at a time"
    build_sheets 1
  fi
fi
if [ "$ST" != 0 ]; then
  echo
  echo "The build failed. The first errors, from $LOG:"
  grep -nE -A14 '^error|signal: 9|Killed' "$LOG" | head -80
  echo
  echo "If it says 'Killed', add swap space and run this again:"
  echo "  sudo fallocate -l 8G /swapfile && sudo chmod 600 /swapfile && sudo mkswap /swapfile && sudo swapon /swapfile"
  exit 1
fi
set -e

# Keep just the finished programs (in bin/, like a release archive). The build folder holds
# several gigabytes of intermediate files that only make the next build faster.
mkdir -p "$DIR/bin"
install -m 0755 "$DIR/target/release/wordcraft" "$DIR/bin/vellarium"
install -m 0755 "$DIR/target/release/vellarium-seccomp" "$DIR/bin/vellarium-seccomp"
install -m 0755 "$DIR/target/sheets/release/gridcraft" "$DIR/bin/vellarium-sheets"
BUILD_SIZE=$(du -sh "$DIR/target" 2>/dev/null | cut -f1)
ANS="${VELLARIUM_KEEP_BUILD:+n}"
if [ -z "$ANS" ] && [ -t 0 ]; then
  printf "\nDelete the build folder (%s of intermediate files; the next update rebuilds from scratch)? [Y/n] " "$BUILD_SIZE"
  read -r ANS || ANS=y
fi
case "${ANS:-y}" in
  n*|N*) echo "    Kept $DIR/target." ;;
  *) rm -rf -- "${DIR:?}/target"; echo "    Deleted the build folder ($BUILD_SIZE freed)." ;;
esac
fi

# Before the rename this app was called Vellum: move its vault across (nothing is re-encrypted;
# old .vellum documents still open) and take away the old menu entry and command.
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
if [ -d "$DATA/vellum" ] && [ ! -e "$DATA/vellarium" ]; then
  say "Moving your vault from $DATA/vellum to $DATA/vellarium"
  mv "$DATA/vellum" "$DATA/vellarium"
fi
rm -f "$HOME/.local/bin/vellum" "$HOME/.local/share/applications/vellum.desktop" \
      "$HOME/.local/share/icons/hicolor/scalable/apps/vellum.svg" "$HOME/.local/share/icons/hicolor/256x256/apps/vellum.png"

# The sandbox (bubblewrap): no network, and only the vault, settings and the folders you list.
LAUNCH="$DIR/sandbox/vellarium-sandbox"
SANDBOXED=1
if ! command -v bwrap >/dev/null 2>&1; then
  if command -v apt-get >/dev/null 2>&1; then
    say "Installing the sandbox tool, bubblewrap (sudo)"
    sudo apt-get install -y bubblewrap || true
  fi
fi
if ! command -v bwrap >/dev/null 2>&1; then
  SANDBOXED=0; WHY="bubblewrap isn't installed (sudo apt install bubblewrap)"
elif ! sh "$LAUNCH" --check >/dev/null 2>&1; then
  # Ubuntu 24.04 and systems built on it can stop programs from making the private "user namespace"
  # the sandbox needs, unless an AppArmor profile allows it. Ubuntu provides one for bubblewrap.
  EXTRA_PROFILE=/usr/share/apparmor/extra-profiles/bwrap-userns-restrict
  echo
  echo "This system blocks the sandbox from starting (AppArmor user-namespace restriction)."
  echo "Ubuntu's own fix is its 'bwrap-userns-restrict' AppArmor profile: it lets bubblewrap make a"
  echo "sandbox and takes every privilege away from what runs inside. It affects only bubblewrap."
  ANS=n
  if [ -t 0 ]; then printf "Install that profile now? (sudo) [y/N] "; read -r ANS || ANS=n; fi
  case "$ANS" in y*|Y*)
    [ -f "$EXTRA_PROFILE" ] || sudo apt-get install -y apparmor-profiles || true
    if [ -f "$EXTRA_PROFILE" ]; then
      sudo install -m 0644 "$EXTRA_PROFILE" /etc/apparmor.d/bwrap-userns-restrict
      sudo apparmor_parser -r /etc/apparmor.d/bwrap-userns-restrict || true
    fi ;;
  esac
  if ! sh "$LAUNCH" --check >/dev/null 2>&1; then
    SANDBOXED=0; WHY="this system doesn't allow the sandbox to start"
  fi
fi

# Menu entry and a `vellarium` command, in your own folders.
say "Adding Vellarium to your applications menu"
mkdir -p "$HOME/.local/bin" "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/scalable/apps"
if [ "$SANDBOXED" = 1 ]; then
  ln -sf "$LAUNCH" "$HOME/.local/bin/vellarium"
  SHEETS_EXEC="$HOME/.local/bin/vellarium --sheets"
else
  ln -sf "$PROGRAM" "$HOME/.local/bin/vellarium"
  SHEETS_EXEC="$DIR/bin/vellarium-sheets"
fi
cp -f "$DIR/assets/app-icon/vellarium.svg" "$HOME/.local/share/icons/hicolor/scalable/apps/vellarium.svg"
mkdir -p "$HOME/.local/share/icons/hicolor/256x256/apps"
cp -f "$DIR/assets/app-icon/vellarium-256.png" "$HOME/.local/share/icons/hicolor/256x256/apps/vellarium.png"
gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" >/dev/null 2>&1 || true
# The logo by its full path: menus, the desktop and the taskbar show it even before the icon
# theme notices the new file.
ICON="$HOME/.local/share/icons/hicolor/scalable/apps/vellarium.svg"
cat > "$HOME/.local/share/applications/vellarium.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Vellarium
GenericName=Documents and Spreadsheets
Comment=Offline, encrypted documents and spreadsheets
Exec=$HOME/.local/bin/vellarium %F
Icon=$ICON
Terminal=false
Categories=Office;WordProcessor;
MimeType=application/vnd.openxmlformats-officedocument.wordprocessingml.document;application/vnd.oasis.opendocument.text;application/rtf;text/markdown;
StartupWMClass=ai.storyteller.wordcraft
DESKTOP
# Not a second menu item: start everything from Vellarium (File › Home › Blank spreadsheet). This
# entry only lets a double-clicked workbook open in Vellarium Sheets.
cat > "$HOME/.local/share/applications/vellarium-sheets.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Vellarium Sheets
Comment=Offline, encrypted spreadsheets
Exec=$SHEETS_EXEC %F
Icon=$ICON
Terminal=false
NoDisplay=true
Categories=Office;Spreadsheet;
MimeType=application/vnd.openxmlformats-officedocument.spreadsheetml.sheet;application/vnd.oasis.opendocument.spreadsheet;text/csv;
StartupWMClass=ai.storyteller.gridcraft
DESKTOP
update-desktop-database "$HOME/.local/share/applications" >/dev/null 2>&1 || true

# A Vellarium icon on the desktop (VELLARIUM_DESKTOP_ICON=n to skip). Marked trusted, so Mint's
# desktop starts it on a double-click instead of asking whether to trust it.
DESK=$(xdg-user-dir DESKTOP 2>/dev/null || true)
[ -n "$DESK" ] && [ "$DESK" != "$HOME" ] || DESK="$HOME/Desktop"
ANS="${VELLARIUM_DESKTOP_ICON:-}"
if [ -z "$ANS" ] && [ -t 0 ] && [ -d "$DESK" ]; then printf "Put a Vellarium icon on your desktop? [Y/n] "; read -r ANS || ANS=y; fi
case "$ANS" in n*|N*) ;; *)
  if [ -d "$DESK" ]; then
    install -m 0755 "$HOME/.local/share/applications/vellarium.desktop" "$DESK/vellarium.desktop"
    gio set -t string "$DESK/vellarium.desktop" metadata::trusted true >/dev/null 2>&1 || true
    say "Desktop icon: $DESK/vellarium.desktop"
  fi ;;
esac

# Voice typing (Home › Voice › Dictate): OpenAI's Whisper base speech model, about 290 MB, once.
# It runs on this computer; Vellarium never goes online. Each file is checked against the
# SHA-256 fingerprint Vellarium pins before it's used. VELLARIUM_VOICE=n skips it.
MODELS="$HOME/.local/share/vellarium/models/whisper-base"
LIST="$DIR/crates/vellarium-voice/whisper-base.txt"; [ -f "$LIST" ] || LIST="$DIR/share/whisper-base.txt"
ANS="${VELLARIUM_VOICE:-}"
if [ -z "$ANS" ] && [ -t 0 ] && [ -f "$LIST" ]; then
  echo
  echo "Voice typing: speak and Vellarium types, tidies and formats. It needs a speech model (about 290 MB,"
  echo "downloaded once from Hugging Face) and lets Vellarium use your microphone while Dictate is on."
  printf "Set up voice typing? [Y/n] "; read -r ANS || ANS=n
fi
case "$ANS" in n*|N*) ;; *)
  if [ -f "$LIST" ] && command -v curl >/dev/null 2>&1 && command -v sha256sum >/dev/null 2>&1; then
    mkdir -p "$MODELS"; chmod 700 "$HOME/.local/share/vellarium" 2>/dev/null || true
    VOICE_OK=1
    while read -r name size sha url; do
      case "$name" in ''|'#'*) continue ;; esac
      if [ -f "$MODELS/$name" ] && [ "$(sha256sum "$MODELS/$name" | cut -d' ' -f1)" = "$sha" ]; then continue; fi
      say "Downloading the speech model: $name"
      if curl -fL --proto '=https' --tlsv1.2 --retry 3 -o "$MODELS/$name.part" "$url" \
         && [ "$(sha256sum "$MODELS/$name.part" | cut -d' ' -f1)" = "$sha" ]; then
        mv -f "$MODELS/$name.part" "$MODELS/$name"
      else
        rm -f "$MODELS/$name.part"; VOICE_OK=0
        echo "    $name didn't download or didn't match its fingerprint; run the installer again to retry."
      fi
    done < "$LIST"
    if [ "$VOICE_OK" = 1 ]; then
      mkdir -p "$HOME/.config/vellarium"; echo on > "$HOME/.config/vellarium/microphone"
      say "Voice typing is ready: Home › Dictate, or Alt then H then the Dictate key."
      command -v arecord >/dev/null 2>&1 || command -v parec >/dev/null 2>&1 || command -v pw-record >/dev/null 2>&1 \
        || echo "    No microphone recorder found: install one with  sudo apt install alsa-utils"
    fi
  else
    echo "    Voice typing needs curl and sha256sum; skipped."
  fi ;;
esac

# Fonts: free, openly licensed, from your distribution's signed sources (Debian, Ubuntu, Mint).
if command -v apt-get >/dev/null 2>&1; then
  FONTS="fonts-liberation2 fonts-crosextra-carlito fonts-crosextra-caladea fonts-croscore fonts-dejavu fonts-noto-core fonts-noto-mono fonts-noto-ui-core fonts-noto-color-emoji fonts-open-sans fonts-roboto fonts-lato fonts-ebgaramond fonts-ebgaramond-extra fonts-inter fonts-firacode fonts-jetbrains-mono fonts-ibm-plex fonts-cantarell fonts-urw-base35 fonts-linuxlibertine fonts-sil-gentiumplus fonts-sil-charis fonts-sil-andika fonts-cascadia-code fonts-hack fonts-montserrat fonts-texgyre fonts-lmodern fonts-stix fonts-ubuntu fonts-ubuntu-classic fonts-quicksand fonts-comfortaa fonts-dancingscript fonts-league-spartan fonts-oxygen fonts-courier-prime fonts-alegreya-sans fonts-atkinson-hyperlegible fonts-junicode fonts-go fonts-mononoki fonts-oldstandard fonts-gfs-didot fonts-sil-scheherazade fonts-sil-padauk"
  EXTRA="fonts-noto-extra fonts-noto-cjk"
  ANSWER="${VELLARIUM_FONTS:-}"
  if [ -z "$ANSWER" ] && [ -t 0 ]; then
    echo
    echo "Fonts: about 50 families (Times/Arial/Calibri/Cambria look-alikes, Garamond, Inter, Plex, Noto and more)."
    printf "Install them? [Y = yes, about 330 MB / f = full, adds every Noto script and Chinese/Japanese/Korean, about 760 MB / n = no] "
    read -r ANSWER || ANSWER=n
  fi
  case "$ANSWER" in n*|N*) echo "    Skipped fonts." ;; *)
    case "$ANSWER" in f*|F*) FONTS="$FONTS $EXTRA" ;; esac
    AVAIL=""; for p in $FONTS; do apt-cache show "$p" >/dev/null 2>&1 && AVAIL="$AVAIL $p"; done
    if sudo apt-get install -y $AVAIL; then fc-cache -f >/dev/null 2>&1; echo "    Fonts installed."; else echo "    Fonts didn't install (see above); Vellarium works without them."; fi ;;
  esac
fi

echo
if [ "$SANDBOXED" = 1 ]; then
  CONF="${XDG_CONFIG_HOME:-$HOME/.config}"
  echo "Done. Vellarium is in your applications menu (Office), or run:  vellarium"
  echo "It runs in a sandbox with no network. Besides its vault it sees only the folders you list in"
  echo "  $CONF/vellarium/folders"
  echo "That list is made the first time Vellarium starts: ~/Documents (read-write) and ~/Downloads (read-only)."
else
  echo "Done, but WITHOUT the sandbox: $WHY."
  echo "Vellarium still has no network code and still encrypts your vault; fix the above and run"
  echo "  sh install.sh   again to turn the sandbox on."
fi

#!/bin/sh
# Vellarium: build from this folder and install for the current user (Linux).
#
#   sh install.sh              build, add the menu entry and the `vellarium` command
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
      libgtk-3-dev libfontconfig1-dev libfreetype-dev
  else
    echo "Missing build libraries:$MISSING"
    echo "Run:  sh install.sh --with-deps   (Debian, Ubuntu, Mint), or install them yourself:"
    echo "  sudo apt-get install -y build-essential pkg-config libxkbcommon-dev libwayland-dev \\"
    echo "    libx11-dev libxcursor-dev libxrandr-dev libxi-dev libgtk-3-dev libfontconfig1-dev libfreetype-dev"
    exit 1
  fi
fi

# Build. Some C++ parts need about 1.8 GB of memory per parallel job, so the job count follows
# the free memory, and a build that runs out tries again one job at a time.
set +e
MEM=$(free -m | awk '/^Mem:/{print $7}'); CPUS=$(nproc); J=$(( ${MEM:-2000} / 1800 ))
[ "$J" -lt 1 ] && J=1; [ "$J" -gt "$CPUS" ] && J=$CPUS
LOG="$DIR/target/vellarium-build.log"; mkdir -p "$DIR/target"
build(){ { cargo build --release -p wordcraft -j "$1" 2>&1; echo $? > "$DIR/target/.vellarium-status"; } | tee "$LOG"; ST=$(cat "$DIR/target/.vellarium-status"); }
say "Building with $J job(s). The first build takes a while; the last step sits quiet for some minutes."
build "$J"
if [ "$ST" != 0 ] && [ "$J" -gt 1 ] && grep -qiE 'signal: 9|Killed|out of memory' "$LOG"; then
  say "Ran out of memory; trying again one job at a time"
  build 1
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

# Before the rename this app was called Vellum: move its vault across (nothing is re-encrypted;
# old .vellum documents still open) and take away the old menu entry and command.
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"
if [ -d "$DATA/vellum" ] && [ ! -e "$DATA/vellarium" ]; then
  say "Moving your vault from $DATA/vellum to $DATA/vellarium"
  mv "$DATA/vellum" "$DATA/vellarium"
fi
rm -f "$HOME/.local/bin/vellum" "$HOME/.local/share/applications/vellum.desktop" \
      "$HOME/.local/share/icons/hicolor/scalable/apps/vellum.svg" "$HOME/.local/share/icons/hicolor/256x256/apps/vellum.png"

# Menu entry and a `vellarium` command, in your own folders.
say "Adding Vellarium to your applications menu"
mkdir -p "$HOME/.local/bin" "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/scalable/apps"
ln -sf "$DIR/target/release/wordcraft" "$HOME/.local/bin/vellarium"
cp -f "$DIR/assets/app-icon/vellarium.svg" "$HOME/.local/share/icons/hicolor/scalable/apps/vellarium.svg"
cat > "$HOME/.local/share/applications/vellarium.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Vellarium
GenericName=Word Processor
Comment=Offline, encrypted word processor
Exec=$HOME/.local/bin/vellarium %F
Icon=vellarium
Terminal=false
Categories=Office;WordProcessor;
MimeType=application/vnd.openxmlformats-officedocument.wordprocessingml.document;application/vnd.oasis.opendocument.text;application/rtf;text/markdown;
StartupWMClass=ai.storyteller.wordcraft
DESKTOP
update-desktop-database "$HOME/.local/share/applications" >/dev/null 2>&1 || true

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
echo "Done. Vellarium is in your applications menu (Office), or run:  vellarium"

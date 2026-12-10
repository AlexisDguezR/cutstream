#!/usr/bin/env bash
# Puts the programs CutStream drives (FFmpeg, yt-dlp, whisper.cpp, llama.cpp)
# in src-tauri/binaries/, so the app ships them and nobody installs anything.
#
#   scripts/fetch-tools.sh            both platforms
#   scripts/fetch-tools.sh mac        Apple Silicon Mac only
#   scripts/fetch-tools.sh windows    64-bit Windows only
#
# Run it on a Mac (cmake and Xcode command line tools needed for the Mac
# part). Run it again after changing a version below.
#
# macOS: single self-contained files, bundled as Tauri sidecars
#   (tauri.macos.conf.json → CutStream.app/Contents/MacOS/).
#   whisper.cpp and llama.cpp are built here with static libraries and the
#   Metal shaders embedded; the build fails if any of them links a library
#   outside the system (e.g. from Homebrew).
# Windows: one folder per tool, bundled as resources
#   (tauri.windows.conf.json → <install dir>/tools/<tool>/). whisper.cpp and
#   llama.cpp each ship their own ggml.dll/llama.dll, in different versions,
#   so they can't share a folder. They need the Visual C++ runtime, which the
#   installer adds if missing (windows/hooks.nsh).
set -euo pipefail

WHISPER_TAG=b5907       # github.com/ggml-org/whisper.cpp releases (needs --vad)
LLAMA_TAG=b13132        # github.com/ggml-org/llama.cpp releases
YTDLP_TAG=2026.12.06    # github.com/yt-dlp/yt-dlp releases
# Static FFmpeg with libass (captions) and VideoToolbox, by Martin Riedl.
FFMPEG_MAC_URL=https://ffmpeg.martin-riedl.de/download/macos/arm64/1795207104_9.1/ffmpeg.zip
# Static FFmpeg (GPL: libass, libx264, NVENC/QSV/AMF) by BtbN, 9.1 branch.
FFMPEG_WIN_URL=https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-n9.1-latest-win64-gpl-9.1.zip
VCREDIST_URL=https://aka.ms/vs/17/release/vc_redist.x64.exe
MACOS_MIN=13.3          # keep in step with tauri.macos.conf.json

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="$ROOT/src-tauri/binaries"
WORK="$ROOT/src-tauri/target/fetch-tools"
MAC_TRIPLE=aarch64-apple-darwin
JOBS="$(sysctl -n hw.ncpu 2>/dev/null || echo 4)"

say() { printf '\n==> %s\n' "$*"; }
fail() { printf 'error: %s\n' "$*" >&2; exit 1; }
fetch() { curl -fL --retry 3 --progress-bar -o "$2" "$1"; }
gh_asset() { echo "https://github.com/$1/releases/download/$2/$3"; }
sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$@"
  else
    shasum -a 256 "$@"
  fi
}

# A Mac binary must only link system libraries, or it breaks on other Macs.
check_self_contained() {
  local bad
  # Library lines are indented; the others name the file (once per
  # architecture in a universal binary such as yt-dlp's).
  bad="$(otool -L "$1" | awk '/^[[:space:]]/ {print $1}' | grep -vE '^(/usr/lib/|/System/Library/)' || true)"
  [ -z "$bad" ] || fail "$(basename "$1") links libraries other Macs won't have:
$bad"
  [ "$(lipo -archs "$1")" != "x86_64" ] || fail "$(basename "$1") has no arm64 code"
  # Apple Silicon refuses to run unsigned code; Tauri re-signs when bundling.
  codesign -v "$1" 2>/dev/null || codesign -s - -f "$1"
}

# yt-dlp's unpacked build (the program plus _internal/): the single-file
# build unpacks itself on every run, about 7 s on a Mac. The program is
# renamed to yt-dlp(.exe), the name the app looks for.
fetch_ytdlp() { # asset program-in-zip out-dir work-dir
  local asset=$1 prog=$2 out=$3 w=$4
  fetch "$(gh_asset yt-dlp/yt-dlp "$YTDLP_TAG" "$asset")" "$w/$asset"
  fetch "$(gh_asset yt-dlp/yt-dlp "$YTDLP_TAG" SHA2-256SUMS)" "$w/SHA2-256SUMS"
  (cd "$w" && grep " $asset\$" SHA2-256SUMS | sha256 -c -) || fail "yt-dlp checksum mismatch"
  rm -rf "$out" && mkdir -p "$out"
  unzip -q -o "$w/$asset" -d "$out"
  local exe=yt-dlp
  case "$prog" in *.exe) exe=yt-dlp.exe ;; esac
  [ "$prog" = "$exe" ] || mv "$out/$prog" "$out/$exe"
  chmod 755 "$out/$exe"
}

build_ggml_tool() { # repo tag target out extra-cmake-args...
  local repo=$1 tag=$2 target=$3 out=$4; shift 4
  local src="$WORK/src/$(basename "$repo")-$tag"
  if [ ! -d "$src" ]; then
    git clone --quiet --depth 1 --branch "$tag" "https://github.com/$repo.git" "$src"
  fi
  cmake -S "$src" -B "$src/build" -DCMAKE_BUILD_TYPE=Release \
    -DBUILD_SHARED_LIBS=OFF -DGGML_NATIVE=OFF -DGGML_METAL=ON -DGGML_METAL_EMBED_LIBRARY=ON \
    -DGGML_OPENMP=OFF -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_OSX_DEPLOYMENT_TARGET="$MACOS_MIN" \
    "$@" > "$WORK/cmake-$target.log" || fail "cmake failed, see $WORK/cmake-$target.log"
  cmake --build "$src/build" --target "$target" -j "$JOBS" > "$WORK/build-$target.log" \
    || fail "build failed, see $WORK/build-$target.log"
  install -m 755 "$src/build/bin/$target" "$out"
}

mac() {
  [ "$(uname -s)" = Darwin ] || fail "the Mac tools must be built on a Mac"
  command -v cmake >/dev/null || fail "cmake is needed: brew install cmake"
  mkdir -p "$BIN" "$WORK/mac"

  say "FFmpeg (macOS)"
  fetch "$FFMPEG_MAC_URL" "$WORK/mac/ffmpeg.zip"
  rm -rf "$WORK/mac/ffmpeg" && unzip -q -o "$WORK/mac/ffmpeg.zip" -d "$WORK/mac/ffmpeg"
  install -m 755 "$(find "$WORK/mac/ffmpeg" -type f -name ffmpeg | head -1)" "$BIN/ffmpeg-$MAC_TRIPLE"

  say "yt-dlp (macOS)"
  rm -f "$BIN/yt-dlp-$MAC_TRIPLE" # the single-file build used before
  fetch_ytdlp yt-dlp_macos.zip yt-dlp_macos "$BIN/macos/yt-dlp" "$WORK/mac"
  # Apple Silicon refuses unsigned code; Tauri re-signs when bundling.
  codesign -v "$BIN/macos/yt-dlp/yt-dlp" 2>/dev/null || codesign -s - -f "$BIN/macos/yt-dlp/yt-dlp"

  say "whisper.cpp $WHISPER_TAG (building, a few minutes)"
  build_ggml_tool ggml-org/whisper.cpp "$WHISPER_TAG" whisper-cli "$BIN/whisper-cli-$MAC_TRIPLE" \
    -DWHISPER_SDL2=OFF -DWHISPER_BUILD_TESTS=OFF -DWHISPER_CURL=OFF

  say "llama.cpp $LLAMA_TAG (building, a few minutes)"
  build_ggml_tool ggml-org/llama.cpp "$LLAMA_TAG" llama-server "$BIN/llama-server-$MAC_TRIPLE" \
    -DLLAMA_BUILD_TESTS=OFF -DLLAMA_CURL=OFF -DLLAMA_OPENSSL=OFF

  for t in ffmpeg whisper-cli llama-server; do check_self_contained "$BIN/$t-$MAC_TRIPLE"; done
}

windows() {
  local out="$BIN/windows" w="$WORK/win"
  rm -rf "$out" "$w" && mkdir -p "$out"/{ffmpeg,yt-dlp,whisper-cli,llama-server} "$w"

  say "FFmpeg (Windows, ~200 MB download)"
  fetch "$FFMPEG_WIN_URL" "$w/ffmpeg.zip"
  unzip -q -o "$w/ffmpeg.zip" -d "$w/ffmpeg"
  cp "$(find "$w/ffmpeg" -path '*/bin/ffmpeg.exe' | head -1)" "$out/ffmpeg/"
  cp "$(find "$w/ffmpeg" -maxdepth 2 -name LICENSE.txt | head -1)" "$out/ffmpeg/LICENSE.txt"

  say "yt-dlp (Windows)"
  fetch_ytdlp yt-dlp_win.zip yt-dlp.exe "$out/yt-dlp" "$w"

  say "whisper.cpp $WHISPER_TAG (Windows CPU fallback; NVIDIA GPUs fetch CUDA on first run)"
  fetch "$(gh_asset ggml-org/whisper.cpp "$WHISPER_TAG" whisper-bin-x64.zip)" "$w/whisper.zip"
  unzip -q -o "$w/whisper.zip" -d "$w/whisper"
  # whisper-cli and the libraries it loads; not the other examples' DLLs.
  (cd "$w/whisper/Release" && cp whisper-cli.exe whisper.dll ggml*.dll "$out/whisper-cli/")

  say "llama.cpp $LLAMA_TAG (Windows Vulkan GPU + CPU fallback)"
  fetch "$(gh_asset ggml-org/llama.cpp "$LLAMA_TAG" "llama-$LLAMA_TAG-bin-win-vulkan-x64.zip")" "$w/llama.zip"
  unzip -q -o "$w/llama.zip" -d "$w/llama"
  # llama-server and its libraries; not the other tools' *-impl.dll.
  (cd "$w/llama" && cp llama-server.exe llama-server-impl.dll LICENSE* "$out/llama-server/" \
    && find . -maxdepth 1 -name '*.dll' ! -name '*-impl.dll' -exec cp {} "$out/llama-server/" \;)

  say "Visual C++ runtime installer (Windows)"
  fetch "$VCREDIST_URL" "$out/vc_redist.x64.exe"
}

case "${1:-all}" in
  mac) mac ;;
  windows) windows ;;
  all) mac; windows ;;
  *) fail "usage: $0 [mac|windows|all]" ;;
esac

{
  echo "whisper.cpp $WHISPER_TAG, llama.cpp $LLAMA_TAG, yt-dlp $YTDLP_TAG"
  echo "FFmpeg macOS: $FFMPEG_MAC_URL"
  echo "FFmpeg Windows: $FFMPEG_WIN_URL"
  echo
  (cd "$BIN" && find . -type f ! -name VERSIONS.txt ! -path '*/_internal/*' | sort | while IFS= read -r f; do sha256 "$f"; done)
} > "$BIN/VERSIONS.txt"
say "Done. Sizes:"
du -sh "$BIN"/* | sed "s|$BIN/||"

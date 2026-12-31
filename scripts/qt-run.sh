#!/usr/bin/env bash
# Build Chilpa's Qt frontend, publish a release artifact, then run the binary
# directly. Release is the default because this is also the owner's smoke-test
# entry point; DEBUG=1 is an explicit developer-only opt-in.
#
# Usage: ./scripts/qt-run.sh [application arguments]
#   NORUN=1    ./scripts/qt-run.sh  # build and publish, but do not launch
#   DEBUG=1    ./scripts/qt-run.sh  # unoptimized developer build; not published
#   NO_AUDIT=1 ./scripts/qt-run.sh  # skip tools/lint/fast
#   JOBS=4     ./scripts/qt-run.sh  # override Cargo's build-job count
#   FORCE=1    ./scripts/qt-run.sh  # ignore the box-wide build guard
#
# CHILPA_ARTIFACT_DIR overrides the release-artifact root. On this workstation
# it defaults to /mnt/build/artifacts/chilpa.
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${repo_root}"

say() { printf '[qt-run] %s\n' "$*"; }
warn() { printf '[qt-run] warning: %s\n' "$*" >&2; }
die() { printf '[qt-run] error: %s\n' "$*" >&2; exit 1; }

# Windows runs this from Git Bash, which has no pgrep: the process table is
# read through tasklist there, and the binary carries the .exe suffix.
is_windows=0
case "$(uname -s)" in MINGW*|MSYS*|CYGWIN*) is_windows=1 ;; esac
exe_suffix=""
[[ "${is_windows}" == 1 ]] && exe_suffix=".exe"

other_builds() {
  if [[ "${is_windows}" == 1 ]]; then
    tasklist //NH 2>/dev/null | grep -i -E '^(rustc|cargo)\.exe' || true
    return
  fi
  { pgrep -x rustc; pgrep -x cargo; } 2>/dev/null || true
}

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$1" | awk '{print $1}'
  else
    die "neither sha256sum nor shasum is available"
  fi
}

# Homebrew does not normally put Qt's qmake on PATH.
if [[ "$(uname -s)" == Darwin ]]; then
  for qt_dir in /opt/homebrew/opt/qt /usr/local/opt/qt; do
    if [[ -x "${qt_dir}/bin/qmake" ]]; then
      export PATH="${qt_dir}/bin:${PATH}"
      export CMAKE_PREFIX_PATH="${qt_dir}${CMAKE_PREFIX_PATH:+:${CMAKE_PREFIX_PATH}}"
      break
    fi
  done
fi

if [[ "${DEBUG:-0}" == 1 ]]; then
  profile=debug
  profile_args=()
  warn "DEBUG=1 is unoptimized and is not a valid owner smoke artifact"
else
  profile=release
  profile_args=(--release)
fi

# A single Cargo/rustc build is allowed across the workstation. The guard runs
# before cargo metadata so a refused invocation does not start Cargo at all.
if [[ "${FORCE:-0}" != 1 ]]; then
  running_builds="$(other_builds)"
  if [[ -n "${running_builds}" ]]; then
    build_count="$(printf '%s\n' "${running_builds}" | wc -l | tr -d ' ')"
    die "another cargo/rustc is running (${build_count}); wait for it to finish"
  fi
fi

if [[ "${NO_AUDIT:-0}" != 1 ]]; then
  say "running the fast repository checks"
  tools/lint/fast
fi

if [[ -n "${JOBS:-}" ]]; then
  [[ "${JOBS}" =~ ^[1-9][0-9]*$ ]] || die "JOBS must be a positive integer"
  export CARGO_BUILD_JOBS="${JOBS}"
fi

# The key that signs requests to Chilpa's own services
# (crates/chilpa-api/src/service_signature.rs). CHILPA_SERVICE_KEY wins;
# otherwise the CHILPA_SERVICE_KEY_DEV line of the file CHILPA_SECRETS_FILE
# names. Its value is never printed, only where it came from.
service_key=none
if [[ -n "${CHILPA_SERVICE_KEY:-}" ]]; then
  service_key=environment
elif [[ -n "${CHILPA_SECRETS_FILE:-}" && -r "${CHILPA_SECRETS_FILE}" ]]; then
  CHILPA_SERVICE_KEY="$(sed -n 's/^[[:space:]]*\(export[[:space:]]\{1,\}\)\{0,1\}CHILPA_SERVICE_KEY_DEV=//p' "${CHILPA_SECRETS_FILE}" |
    tail -n 1 | tr -d "\r\"' ")"
  [[ -n "${CHILPA_SERVICE_KEY}" ]] && service_key=secrets-file
fi
if [[ "${service_key}" == none ]]; then
  unset CHILPA_SERVICE_KEY
  warn "no service key: this build sends its requests to Chilpa's services unsigned"
else
  [[ "${CHILPA_SERVICE_KEY}" =~ ^[0-9a-fA-F]{64}$ ]] || die "the service key (${service_key}) is not 64 hex characters"
  export CHILPA_SERVICE_KEY
  say "service key: ${service_key}"
fi

target_dir="$(
  cargo metadata --format-version 1 --no-deps |
    python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])'
)"
binary="${target_dir}/${profile}/chilpa-qt${exe_suffix}"

say "building chilpa-qt profile=${profile}"
say "target=${target_dir}"
build_started="$(date +%s)"
cargo build -p chilpa-qt "${profile_args[@]}"
[[ -x "${binary}" ]] || die "Cargo succeeded but ${binary} is missing"
# The binary carries the service key masked; its text must not be in it.
if [[ "${service_key}" != none ]] && LC_ALL=C grep -q -a -i -F -f <(printf '%s\n' "${CHILPA_SERVICE_KEY}") "${binary}"; then
  die "the binary carries the service key's text; it must carry it masked"
fi
# The sign-in window for plugins whose browser sign-in ends on an address only
# their own application receives (crates/chilpa-web-sign-in). It is built only
# where Qt WebEngine 6.9 or later is installed; without it the link opens the
# browser. Its build finds Qt through pkg-config on Linux and on macOS, where
# Homebrew's Qt installs the `.pc` files; on macOS the engine's helper process
# and resources stay inside Qt's QtWebEngineCore.framework, where Qt finds them.
sign_in="${target_dir}/${profile}/chilpa-web-sign-in"
rm -f "${sign_in}"
if [[ "$(uname -s)" =~ ^(Linux|Darwin)$ ]] && pkg-config --atleast-version=6.9 Qt6WebEngineWidgets 2>/dev/null; then
  say "building chilpa-web-sign-in"
  cargo build -p chilpa-web-sign-in --features webengine "${profile_args[@]}"
else
  warn "Qt6WebEngineWidgets 6.9 or later not found: plugin sign-in pages open in the browser"
fi
# The program that plays the video covers of the immersive view
# (crates/chilpa-cover-film), on Linux only and where libva is installed;
# without it the setting is not offered and the cover stays still.
film="${target_dir}/${profile}/chilpa-cover-film"
rm -f "${film}"
if [[ "$(uname -s)" == Linux ]] && pkg-config --exists libva libva-drm gbm 2>/dev/null; then
  say "building chilpa-cover-film"
  cargo build -p chilpa-cover-film --features video "${profile_args[@]}"
else
  warn "libva or gbm not found: the immersive view shows no video covers"
fi
# The ASIO host (crates/chilpa-asio-host), on Windows only: a driver loads
# into a process of its own width and most ship for 32 bits, so the host is
# built for both and each is put beside Chilpa under its width's name.
asio_hosts=()
if [[ "${is_windows}" == 1 ]]; then
  say "building chilpa-asio-host, 64-bit"
  cargo build -p chilpa-asio-host "${profile_args[@]}"
  install -m 0755 "${target_dir}/${profile}/chilpa-asio-host.exe" "${target_dir}/${profile}/chilpa-asio-host64.exe"
  asio_hosts+=(chilpa-asio-host64.exe)
  if rustup target list --installed 2>/dev/null | grep -qx i686-pc-windows-msvc; then
    say "building chilpa-asio-host, 32-bit"
    # The x64 linker's sibling links for x86.
    x86_linker="${CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER:-}"
    x86_linker="${x86_linker//'Hostx64\x64'/'Hostx64\x86'}"
    x86_linker="${x86_linker//'Hostx64/x64'/'Hostx64/x86'}"
    # Without it the link.exe Git Bash carries takes the linker's place.
    [[ -n "${x86_linker}" ]] || die "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER is not set: it names MSVC's link.exe, whose x86 sibling links the 32-bit ASIO host"
    export CARGO_TARGET_I686_PC_WINDOWS_MSVC_LINKER="${x86_linker}"
    # RUSTFLAGS in the environment takes the place of .cargo/config.toml's.
    RUSTFLAGS="${RUSTFLAGS:-} -C target-feature=+crt-static" \
      cargo build -p chilpa-asio-host --target i686-pc-windows-msvc "${profile_args[@]}"
    install -m 0755 "${target_dir}/i686-pc-windows-msvc/${profile}/chilpa-asio-host.exe" "${target_dir}/${profile}/chilpa-asio-host32.exe"
    asio_hosts+=(chilpa-asio-host32.exe)
  else
    warn "the i686-pc-windows-msvc target is not installed: 32-bit ASIO drivers will not load (rustup target add i686-pc-windows-msvc)"
  fi
fi
build_seconds="$(( $(date +%s) - build_started ))"
say "build finished in ${build_seconds}s"
say "binary=${binary}"

if [[ "${profile}" == release ]]; then
  source_commit="$(git rev-parse HEAD)"
  short_commit="$(git rev-parse --short=9 HEAD)"
  source_state=clean
  if [[ -n "$(git status --porcelain --untracked-files=no)" ]]; then
    source_state=dirty
    warn "tracked files differ from ${source_commit}; artifact is marked dirty"
  fi

  if [[ -n "${CHILPA_ARTIFACT_DIR:-}" ]]; then
    artifact_root="${CHILPA_ARTIFACT_DIR}"
  elif [[ -d /mnt/build ]]; then
    artifact_root=/mnt/build/artifacts/chilpa
  elif [[ "${is_windows}" == 1 && -d C:/dev ]]; then
    artifact_root=C:/dev/artifacts/chilpa
  else
    artifact_root="${repo_root}/target/smoke-artifacts/chilpa"
  fi

  artifact_dir="${artifact_root}/$(date +%Y%m%d)-${short_commit}"
  [[ "${source_state}" == clean ]] || artifact_dir="${artifact_dir}-dirty"
  artifact="${artifact_dir}/chilpa-qt${exe_suffix}"
  mkdir -p "${artifact_dir}"
  install -m 0755 "${binary}" "${artifact}"
  # A Windows binary links Qt dynamically: windeployqt copies the Qt
  # libraries, plugins and QML modules it imports next to it, so the folder
  # runs on its own. The imports are read from each crate's qml folder and
  # not from its tests, which would bring the test library along.
  if [[ "${is_windows}" == 1 ]]; then
    command -v windeployqt >/dev/null 2>&1 || die "windeployqt is not on PATH (Qt's bin directory)"
    say "deploying Qt next to the binary"
    qml_dirs=()
    for dir in "${repo_root}"/crates/*/qml; do qml_dirs+=(--qmldir "${dir}"); done
    windeployqt --release --no-translations --no-compiler-runtime \
      "${qml_dirs[@]}" "${artifact}" > "${artifact_dir}/windeployqt.log" 2>&1 ||
      die "windeployqt failed; see ${artifact_dir}/windeployqt.log"
  fi
  [[ -x "${sign_in}" ]] && install -m 0755 "${sign_in}" "${artifact_dir}/chilpa-web-sign-in"
  [[ -x "${film}" ]] && install -m 0755 "${film}" "${artifact_dir}/chilpa-cover-film"
  for host in ${asio_hosts[@]+"${asio_hosts[@]}"}; do
    install -m 0755 "${target_dir}/${profile}/${host}" "${artifact_dir}/${host}"
  done
  if [[ -d "${repo_root}/target/compat-runtime" ]]; then
    "${repo_root}/scripts/package-compat.sh" "${repo_root}/target/compat-runtime" "${artifact_dir}"
    "${repo_root}/scripts/package-compat.sh" "${repo_root}/target/compat-runtime" "$(dirname "${binary}")"
  fi
  artifact_sha256="$(sha256_file "${artifact}")"
  printf '%s  %s\n' "${artifact_sha256}" chilpa-qt > "${artifact_dir}/SHA256SUMS"
  if [[ -x "${artifact_dir}/chilpa-web-sign-in" ]]; then
    printf '%s  %s\n' "$(sha256_file "${artifact_dir}/chilpa-web-sign-in")" chilpa-web-sign-in >> "${artifact_dir}/SHA256SUMS"
  fi
  if [[ -x "${artifact_dir}/chilpa-cover-film" ]]; then
    printf '%s  %s\n' "$(sha256_file "${artifact_dir}/chilpa-cover-film")" chilpa-cover-film >> "${artifact_dir}/SHA256SUMS"
  fi
  for host in ${asio_hosts[@]+"${asio_hosts[@]}"}; do
    printf '%s  %s\n' "$(sha256_file "${artifact_dir}/${host}")" "${host}" >> "${artifact_dir}/SHA256SUMS"
  done
  printf 'source_commit=%s\nsource_state=%s\nprofile=%s\nservice_key=%s\nbuilt_at=%s\n' \
    "${source_commit}" "${source_state}" "${profile}" "${service_key}" "$(date --iso-8601=seconds 2>/dev/null || date '+%Y-%m-%dT%H:%M:%S%z')" \
    > "${artifact_dir}/MANIFEST.txt"

  say "artifact=${artifact}"
  say "sha256=${artifact_sha256}"
  say "source_commit=${source_commit} (${source_state})"
fi

if [[ "${NORUN:-0}" == 1 ]]; then
  say "NORUN=1; not launching Chilpa"
  exit 0
fi

exec "${binary}" "$@"

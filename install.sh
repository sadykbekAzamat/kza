#!/bin/sh
# Installs kzrunb, the KZA command-line tool, on macOS or Linux from a GitHub release:
#
#   curl -fsSL https://raw.githubusercontent.com/sadykbekAzamat/kza/main/install.sh | sh
#
# Environment variables:
#   KZA_VERSION           a release such as v0.3.0 (default: the latest)
#   KZA_INSTALL_DIR       where kzrunb goes (default: ~/.kza/bin)
#   KZA_NO_MODIFY_PATH=1  do not add that directory to PATH in the shell's profile
#   KZA_DOWNLOAD_URL      where the archives are, instead of GitHub (for testing)
#
# Windows: install.ps1.

set -eu

repo="sadykbekAzamat/kza"

say() {
    printf '%s\n' "$*"
}

fail() {
    printf 'қате: %s\n' "$*" >&2
    exit 1
}

case "$(uname -s)" in
    Darwin) os=macos ;;
    Linux) os=linux ;;
    *) fail "бұл жүйеге орнату скрипті жоқ: $(uname -s). Windows-та install.ps1 қолданыңыз." ;;
esac
case "$(uname -m)" in
    x86_64 | amd64) arch=x64 ;;
    arm64 | aarch64) arch=arm64 ;;
    *) fail "бұл процессорға kzrunb жоқ: $(uname -m)" ;;
esac
# A shell running under Rosetta says x86_64 on an Apple Silicon Mac: take the native build.
if [ "$os" = macos ] && [ "$arch" = x64 ] &&
    [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || echo 0)" = 1 ]; then
    arch=arm64
fi

name="kzrunb-$os-$arch"
if [ -n "${KZA_DOWNLOAD_URL:-}" ]; then
    base="$KZA_DOWNLOAD_URL"
elif [ -n "${KZA_VERSION:-}" ]; then
    base="https://github.com/$repo/releases/download/$KZA_VERSION"
else
    base="https://github.com/$repo/releases/latest/download"
fi
dir="${KZA_INSTALL_DIR:-$HOME/.kza/bin}"

download() {
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL --retry 3 -o "$2" "$1"
    elif command -v wget >/dev/null 2>&1; then
        wget -q -O "$2" "$1"
    else
        fail "жүктеу үшін curl немесе wget қажет"
    fi
}

sha256() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d ' ' -f 1
    else
        shasum -a 256 "$1" | cut -d ' ' -f 1
    fi
}

tmp=$(mktemp -d 2>/dev/null || mktemp -d -t kza)
trap 'rm -rf "$tmp"' EXIT

say "… $name жүктелуде ($base)"
download "$base/$name.tar.gz" "$tmp/$name.tar.gz" || fail "жүктеу сәтсіз: $base/$name.tar.gz"
download "$base/SHA256SUMS" "$tmp/SHA256SUMS" || fail "жүктеу сәтсіз: $base/SHA256SUMS"

expected=$(grep " \*\{0,1\}$name.tar.gz\$" "$tmp/SHA256SUMS" | cut -d ' ' -f 1)
[ -n "$expected" ] || fail "SHA256SUMS ішінде $name.tar.gz жоқ"
[ "$(sha256 "$tmp/$name.tar.gz")" = "$expected" ] ||
    fail "$name.tar.gz бақылау сомасы сәйкес емес: файл бүлінген, қайта көріңіз"

tar -xzf "$tmp/$name.tar.gz" -C "$tmp"
mkdir -p "$dir"
# Replace the file rather than write into it: an old kzrunb may be running.
cp "$tmp/$name/kzrunb" "$dir/kzrunb.new"
chmod +x "$dir/kzrunb.new"
mv -f "$dir/kzrunb.new" "$dir/kzrunb"
say "✓ $("$dir/kzrunb" --version) орнатылды: $dir/kzrunb"

case ":$PATH:" in
    *":$dir:"*) ;;
    *)
        line="export PATH=\"$dir:\$PATH\""
        case "${SHELL:-}" in
            */zsh) profile="$HOME/.zshrc" ;;
            */bash)
                if [ "$os" = macos ]; then
                    profile="$HOME/.bash_profile"
                else
                    profile="$HOME/.bashrc"
                fi
                ;;
            */fish)
                profile="$HOME/.config/fish/config.fish"
                line="fish_add_path \"$dir\""
                ;;
            *) profile="$HOME/.profile" ;;
        esac
        if [ "${KZA_NO_MODIFY_PATH:-}" = 1 ]; then
            say "kzrunb іске қосылуы үшін PATH-қа қосыңыз:  $line"
        else
            if ! grep -qsF "$dir" "$profile"; then
                mkdir -p "$(dirname "$profile")"
                printf '\n# KZA (kzrunb)\n%s\n' "$line" >>"$profile"
            fi
            say "$dir PATH-қа қосылды ($profile)."
            say "Жаңа терминал ашыңыз немесе мына жолды орындаңыз:  $line"
        fi
        ;;
esac

say ""
say "Бастау:            kzrunb new salem && cd salem && kzrunb run"
say "Басқа жүйеге .exe: kzrunb setup  (бір рет), содан кейін kzrunb build main.kza --target windows"

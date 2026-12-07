#!/bin/sh
set -eu

install_hook=true
case "${1-}" in
-h | --help)
	printf '%s\n' 'Usage: scripts/install.sh [--no-hooks]' \
		'Install the pinned Rust toolchain, sccache, dprint, and the Crosswinds pre-commit hook.' \
		'Use --no-hooks to install tools only, for example in CI.'
	exit 0
	;;
--no-hooks)
	install_hook=false; shift
	;;
esac
if [ "$#" -ne 0 ]; then
	printf '%s\n' 'Unknown argument. See scripts/install.sh --help.' >&2
	exit 2
fi

cd "$(dirname "$0")/.."
root=$(pwd -P)
. ./scripts/tool-versions.env
bin=${CARGO_HOME:-"$HOME/.cargo"}/bin
mkdir -p "$bin"
PATH="$bin:$PATH"
export PATH

case "$(uname -m)" in
x86_64 | amd64) arch=x86_64 ;;
arm64 | aarch64) arch=aarch64 ;;
*)
	printf '%s\n' 'Crosswinds supports x86-64 and ARM64 tool installs.' >&2; exit 1
	;;
esac
case "$(uname -s)" in
Linux) platform=unknown-linux-musl ;;
Darwin) platform=apple-darwin ;;
*)
	printf '%s\n' 'Use scripts/install.ps1 on Windows.' >&2; exit 1
	;;
esac

scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
fetch() {
	curl --fail --silent --show-error --location --retry 3 "$1" --output "$2"
}
verify() {
	if command -v sha256sum >/dev/null 2>&1; then
		digest=$(sha256sum "$1")
	else
		digest=$(shasum -a 256 "$1")
	fi
	if [ -z "$2" ] || [ "${digest%% *}" != "$2" ]; then
		printf 'Checksum mismatch for %s\n' "$1" >&2
		exit 1
	fi
}

if ! command -v rustup >/dev/null 2>&1; then
	fetch https://sh.rustup.rs "$scratch/rustup-init.sh"
	sh "$scratch/rustup-init.sh" -y --profile minimal --default-toolchain none --no-modify-path
fi
rustup install --no-update --no-self-update
rustfmt --version
cargo clippy --version

if [ "$(sccache --version 2>/dev/null || true)" != "sccache $SCCACHE_VERSION" ]; then
	bundle="sccache-v$SCCACHE_VERSION-$arch-$platform"
	release="https://github.com/mozilla/sccache/releases/download/v$SCCACHE_VERSION"
	fetch "$release/$bundle.tar.gz" "$scratch/sccache.tar.gz"
	fetch "$release/$bundle.tar.gz.sha256" "$scratch/sccache.sha256"
	verify "$scratch/sccache.tar.gz" "$(awk 'NR == 1 {print $1}' "$scratch/sccache.sha256")"
	tar -xzf "$scratch/sccache.tar.gz" -C "$scratch"
	install -m 755 "$scratch/$bundle/sccache" "$bin/sccache"
fi
if [ "$(dprint --version 2>/dev/null || true)" != "dprint $DPRINT_VERSION" ]; then
	archive="dprint-$arch-$platform.zip"
	release="https://github.com/dprint/dprint/releases/download/$DPRINT_VERSION"
	fetch "$release/$archive" "$scratch/dprint.zip"
	fetch "$release/SHASUMS256.txt" "$scratch/dprint.sha256"
	verify "$scratch/dprint.zip" "$(awk -v file="$archive" '$2 == file || $2 == "*" file {print $1}' "$scratch/dprint.sha256")"
	unzip -q "$scratch/dprint.zip" -d "$scratch/dprint"
	install -m 755 "$scratch/dprint/dprint" "$bin/dprint"
fi

if [ -n "${GITHUB_PATH:-}" ]; then
	printf '%s\n' "$bin" >>"$GITHUB_PATH"
fi
if "$install_hook"; then
	git submodule update --init -- deps/dprint-pre-commit
	custom_hooks=$(git config --get core.hooksPath || true)
	case "$custom_hooks" in
	git-hooks) ;;
	'')
		hook_dir=$(git rev-parse --path-format=absolute --git-path hooks)
		mkdir -p "$hook_dir"
		hook="$hook_dir/pre-commit"
		if [ -L "$hook" ] && [ "$(readlink "$hook")" = "$root/git-hooks/pre-commit" ]; then
			:
		elif [ -e "$hook" ] || [ -L "$hook" ]; then
			printf 'Existing hook at %s. Call git-hooks/pre-commit from it.\n' "$hook" >&2
			exit 1
		else
			ln -s "$root/git-hooks/pre-commit" "$hook"
		fi
		;;
	*)
		printf 'Existing core.hooksPath %s. Call git-hooks/pre-commit from its pre-commit hook.\n' "$custom_hooks" >&2; exit 1
		;;
	esac
fi
sccache --version
dprint --version
printf 'Use %s on PATH for new shells.\n' "$bin"

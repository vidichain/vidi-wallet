#!/usr/bin/env sh
# Build the Linux release package (.deb) for the VIDI wallet.
#
# Produces build/release/vidi-wallet_<version>-1_amd64.deb from a release
# build of crates/vidi-wallet (no GPU/CUDA faces). Requires on PATH: cargo,
# rustc, dpkg-deb; and a checkout of the full monorepo, since the wallet
# depends on sibling repos via relative paths.
#
# The glibc floor of the binary equals the build host's glibc; BUILD-INFO.txt
# records it so release pages can state the requirement honestly.
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"

VERSION=$(sed -n 's/^version = "\(.*\)"$/\1/p' crates/vidi-wallet/Cargo.toml | head -1)
[ -n "$VERSION" ] || { echo "cannot read crate version" >&2; exit 1; }
DEB_VERSION="$VERSION-1"

# 1. plain release build (offline keygen/show; no GPU anywhere)
# Dedicated build dir: never a target dir whose binary a live process may be
# executing (Linux holds ETXTBSY on running executables). Seed it with
# `cp -al target target-relpkg` first to reuse dep artifacts via hardlinks.
export CARGO_TARGET_DIR="$ROOT/target-relpkg"
cargo build --release -p vidi-wallet
BIN=target-relpkg/release/vidi-wallet
[ -x "$BIN" ] || { echo "build did not produce $BIN" >&2; exit 1; }

# 2. staging tree
PKG=build/pkg-deb
rm -rf "$PKG"
mkdir -p "$PKG/usr/bin" "$PKG/usr/share/doc/vidi-wallet" "$PKG/DEBIAN"
install -m 0755 "$BIN" "$PKG/usr/bin/vidi-wallet"
install -m 0644 README.md LICENSE NOTICE "$PKG/usr/share/doc/vidi-wallet/"

# 3. build provenance record shipped inside the package
GIT_SHA=$(git rev-parse HEAD)
RUSTC_V=$(rustc --version)
GLIBC_V=$(ldd --version | head -1 | sed 's/^ldd //')
# The honest dependency floor: the highest glibc symbol version the binary
# actually references. A hand-written floor invites install-then-segfault.
GLIBC_FLOOR=$(objdump -T "$BIN" | grep -o 'GLIBC_[0-9.]*' | sort -uV | tail -1 | cut -d_ -f2)
[ -n "$GLIBC_FLOOR" ] || { echo "cannot derive glibc floor" >&2; exit 1; }
INSTALLED_SIZE=$(du -sk --exclude=DEBIAN "$PKG" | cut -f1)
{
    echo "VIDI wallet release package (Linux)"
    echo "version: $VERSION"
    echo "git commit: $GIT_SHA"
    echo "built: $(date -Is)"
    echo "host: linux/amd64, deb"
    echo "rustc: $RUSTC_V"
    echo "glibc: built against $GLIBC_V - the deb requires at least glibc $GLIBC_FLOOR"
    echo "faces: keygen and show are fully offline; balance/send/lock/unlock/governance need a node >= v0.3 (vidi-node, not bundled)"
} > "$PKG/usr/share/doc/vidi-wallet/BUILD-INFO.txt"

# 4. debian control file from the template
sed -e "s|@DEB_VERSION@|$DEB_VERSION|" \
    -e "s|@GLIBC_FLOOR@|$GLIBC_FLOOR|" \
    -e "s|@INSTALLED_SIZE@|$INSTALLED_SIZE|" \
    packaging/deb/control > "$PKG/DEBIAN/control"
install -m 0644 packaging/deb/copyright "$PKG/usr/share/doc/vidi-wallet/copyright"

# 5. build the archive (--root-owner-group keeps uid/gid sane when built unprivileged)
mkdir -p build/release
dpkg-deb --build --root-owner-group "$PKG" "build/release/vidi-wallet_${DEB_VERSION}_amd64.deb"
echo "OK build/release/vidi-wallet_${DEB_VERSION}_amd64.deb"

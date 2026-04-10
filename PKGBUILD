pkgname=anyscope
pkgver=0.1.0
pkgrel=1
pkgdesc="Userspace bridge for AnyScope and supercamera USB otoscopes"
arch=("x86_64" "aarch64")
license=("unknown")
depends=("libusb" "kmod" "systemd")
makedepends=("cargo" "pkgconf")
optdepends=(
    "v4l2loopback-dkms: create /dev/video10 for webcam-style streaming"
    "v4l-utils: inspect and test the V4L2 loopback device"
)
provides=("anyscoped")
install="$pkgname.install"
options=("!lto" "!debug")

build() {
    cd "$startdir"
    export CARGO_TARGET_DIR="$srcdir/target"
    cargo build --locked --release -p anyscoped
}

check() {
    cd "$startdir"
    export CARGO_TARGET_DIR="$srcdir/target"
    cargo test --locked --workspace
}

package() {
    install -Dm755 "$srcdir/target/release/anyscoped" \
        "$pkgdir/usr/bin/anyscoped"

    install -Dm644 "$startdir/linux/anyscoped.service" \
        "$pkgdir/usr/lib/systemd/system/anyscoped.service"
    install -Dm644 "$startdir/linux/99-anyscope.rules" \
        "$pkgdir/usr/lib/udev/rules.d/99-anyscope.rules"
    install -Dm644 "$startdir/linux/anyscope-v4l2loopback.conf" \
        "$pkgdir/usr/lib/modprobe.d/anyscope-v4l2loopback.conf"

    install -Dm644 "$startdir/README.md" \
        "$pkgdir/usr/share/doc/$pkgname/README.md"
    install -Dm644 "$startdir/docs/protocol-analysis.md" \
        "$pkgdir/usr/share/doc/$pkgname/protocol-analysis.md"
}

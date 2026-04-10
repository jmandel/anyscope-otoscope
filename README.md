# AnyScope USB Otoscope

Rust userspace support for the AnyScope / Geek szitman / "supercamera" USB
otoscope (`2ce3:3828`, variant `0329:2022`).

The device is not UVC, so Linux does not create `/dev/video*` on its own. This
repository provides:

- a greenfield Rust USB implementation
- a CLI to capture JPEG frames
- a V4L2 loopback bridge for normal webcam apps
- Arch packaging so install and uninstall are pacman-managed
- the original offline research bundle used to reverse-engineer the device

## Status

Working today on Linux desktop:

- enumerate supported scopes
- initialize the proprietary USB protocol
- save JPEG frames to disk
- stream MJPEG to `v4l2loopback`
- install as a local Arch package with udev and systemd integration

Working today on Android:

- standalone USB Host viewer app
- auto-launch and permission flow for the known USB IDs
- live JPEG preview
- capture to gallery
- full-screen preview with pinch zoom and pan

Not supported on stock Android:

- appearing as a system camera in other apps

## Workspace

The Rust code lives in `crates/`:

- `anyscope-protocol` — packet parsing and JPEG frame reassembly
- `anyscope-usb` — Linux USB bring-up via `rusb`
- `anyscope-v4l2` — MJPEG sink for `v4l2loopback`
- `anyscoped` — CLI entrypoint

## Build From Source

You need:

- Rust toolchain
- `libusb` runtime and development files
- `pkg-config` / `pkgconf`
- `clang` and a normal C build toolchain

Quick build and test:

```bash
cargo test --locked --workspace
cargo build --release -p anyscoped
```

Useful local commands:

```bash
cargo run -p anyscoped -- --help
cargo run -p anyscoped -- --list
cargo run -p anyscoped -- --frames 5 --output-dir captures
```

## Manual Linux Test

To expose the scope as a webcam for desktop apps:

```bash
sudo modprobe v4l2loopback video_nr=10 card_label="AnyScope" exclusive_caps=1
cargo run -p anyscoped -- --video-device /dev/video10 --forever
```

In another terminal:

```bash
v4l2-ctl --list-devices
ffplay -f video4linux2 -input_format mjpeg /dev/video10
```

## Arch Package

On Arch or an Arch-derived system, the preferred install path is the local
package in [`PKGBUILD`](PKGBUILD).

Build and install:

```bash
makepkg -si
```

That installs:

- `/usr/bin/anyscoped`
- `/usr/lib/systemd/system/anyscoped.service`
- `/usr/lib/udev/rules.d/99-anyscope.rules`
- `/usr/lib/modprobe.d/anyscope-v4l2loopback.conf`

Package management commands:

```bash
pacman -Ql anyscope
sudo pacman -Rns anyscope
```

Operational details live in [`linux/README.md`](linux/README.md).

## Android App

The Android viewer lives in [`android/`](android/).

Build and install:

```bash
cd android
./gradlew assembleDebug
./gradlew installDebug
adb shell am start -n org.anyscope.viewer/.MainActivity
```

The app is a standalone viewer built on the Android USB Host API. On a normal,
non-root phone it cannot register this otoscope as a system Camera2 device for
other apps, because this hardware is vendor-protocol USB rather than UVC and
Android only exposes external cameras to other apps through system-level camera
HAL integration.

## Service Verification

After package install, replug the scope and check:

```bash
sudo systemctl status anyscoped.service --no-pager -l
sudo journalctl -u anyscoped.service -n 50 --no-pager
ls -l /dev/video10
```

You should see `anyscoped.service` running and `/dev/video10` present.

## Permissions

If you run the binary directly, raw USB access usually fails until the bundled
udev rule is installed and the scope is replugged.

Temporary one-shot validation:

```bash
sudo -E cargo run -p anyscoped -- --frames 5 --output-dir captures
```

Persistent rule install without packaging:

```bash
sudo install -Dm644 linux/99-anyscope.rules /etc/udev/rules.d/99-anyscope.rules
sudo udevadm control --reload-rules
sudo udevadm trigger
```

The rule keeps `uaccess` and also forces `MODE="0666"` for the known device IDs
because some systems do not reliably apply the expected ACLs.

## Research Bundle

This repository still includes the original research package:

1. `design/DESIGN-BRIEF.md` — project goals and architecture
2. `docs/protocol-analysis.md` — the USB protocol spec
3. `repos/` — independent reference implementations

These materials are useful if you need to inspect protocol behavior or extend
the implementation.

The reference repositories are intentionally vendored as plain directories so
the project stays self-contained and does not depend on submodule fetches.
The GPL kernel-driver snapshot is intentionally omitted from the committed tree;
see `docs/licenses.md` for the rationale.

## Repository Layout

```text
anyscope-project/
├── README.md
├── PKGBUILD
├── anyscope.install
├── crates/
│   ├── anyscope-protocol/
│   ├── anyscope-usb/
│   ├── anyscope-v4l2/
│   └── anyscoped/
├── linux/
│   ├── README.md
│   ├── 99-anyscope.rules
│   ├── anyscope-v4l2loopback.conf
│   └── anyscoped.service
├── design/
├── docs/
└── repos/
```

## Licensing Note

The repository contains a mix of original Rust code and bundled third-party
reference materials under their own licenses. See `docs/licenses.md` before
redistributing the whole tree.

## Contents

```
anyscope-project/
├── README.md                  ← you are here
├── design/
│   ├── DESIGN-BRIEF.md        ← project goals, architecture, decisions
│   └── DEVICE-BRIEFING.md     ← device identity and initial findings
├── docs/
│   ├── protocol-analysis.md   ← full protocol spec (packet layouts, init, shutdown)
│   ├── usb-descriptor-dump.txt← lsusb -v from the actual device
│   ├── licenses.md            ← license compatibility summary
│   ├── readme-*.md            ← selected upstream READMEs
│   ├── supercamera-pypi-metadata.md
│   ├── libusb-api-overview.md
│   └── forum-*.md             ← relevant forum threads
└── repos/
    ├── geek-szitman-supercamera/  ← C++ PoC (CC0) — best reference
    ├── supercamera-pypi/          ← Python driver (MIT)
    └── ros1-fantronics-endoscope/ ← ROS1 wrapper
```

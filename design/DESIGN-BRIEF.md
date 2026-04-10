# AnyScope USB Otoscope — Userspace Driver Project
# Design Brief

## Problem

The AnyScope / "supercamera" USB otoscope (VID `2ce3` PID `3828`) uses a
proprietary bulk-transfer protocol instead of USB Video Class. Linux
enumerates the device but no `/dev/video*` node is created. Standard video
tools (ffmpeg, OBS, Chrome WebRTC, Cheese, mpv) cannot see it. On Android,
only the vendor's closed-source "Usee Plus" app can talk to it.

The protocol is trivial and fully reverse-engineered. What's missing is
open tooling that bridges this device to standard platform video stacks.

## Goals

### Goal 1: Linux — V4L2 loopback bridge
**A zero-config userspace daemon that makes this otoscope appear as a
normal V4L2 camera.**

Plug it in → `/dev/videoN` appears → every Linux video tool just works.

### Goal 2: Android — viewer app (and system camera if feasible)
**An Android app that displays the otoscope feed via USB OTG**, and
ideally makes it available as a system camera to other apps.

Reality check (see `docs/android-research.md` for full analysis):
- **Standalone viewer: fully feasible, no root.** Android's USB Host API
  supports `claimInterface()` + `bulkTransfer()` — everything needed.
  The original "Usee Plus" app took exactly this approach.
- **System-wide virtual camera: not feasible without root.** Camera
  sources must be registered at the Camera HAL layer (system partition).
  Android 14's VirtualDeviceManager is scoped to virtual displays and
  requires privileged permissions. There is no v4l2loopback equivalent.
- **Best workaround for other apps:** screen-share the viewer in video
  calls. Functional but ugly.

Minimum viable Android target: a standalone viewer app using USB Host API.
System camera integration is a non-goal until Android provides a
non-root virtual camera API.

## Architecture

```
┌─────────────────────────────────────────┐
│  Any V4L2 consumer                      │
│  (ffmpeg, OBS, Chrome, Cheese, mpv ...) │
├─────────────────────────────────────────┤
│  /dev/videoN                            │
│  (v4l2loopback kernel module)           │
├─────────────────────────────────────────┤
│  anyscoped  (THIS PROJECT)              │
│  Userspace daemon:                      │
│   1. Open device via libusb             │
│   2. Init protocol (5+5 bytes)          │
│   3. Bulk-read JPEG frames from EP 0x81 │
│   4. Write JPEG frames to v4l2loopback  │
├─────────────────────────────────────────┤
│  libusb-1.0                             │
├─────────────────────────────────────────┤
│  USB HCD (kernel)                       │
├─────────────────────────────────────────┤
│  Hardware: 2ce3:3828 otoscope           │
└─────────────────────────────────────────┘
```

## Design Goals

### 1. V4L2 output via v4l2loopback
Write JPEG frames to a v4l2loopback device using standard V4L2 ioctls
(`VIDIOC_S_FMT` with `V4L2_PIX_FMT_MJPEG`, then `write()`). Every V4L2
consumer sees a real camera.

### 2. Zero-config plug-and-play
- **udev rule** detects device insertion, starts daemon
- **udev rule** detects device removal, daemon exits cleanly
- User never runs a command manually

### 3. Non-root operation
- udev rule sets device permissions: `MODE="0666"`
- Daemon runs as the logged-in user (or a dedicated unprivileged user)
- v4l2loopback device permissions set via udev

### 4. Minimal dependencies
- **Build**: C compiler, libusb-1.0-dev, linux-headers (for v4l2 ioctls)
- **Runtime**: libusb-1.0.so, v4l2loopback (kernel module, widely packaged)
- No OpenCV, no Python, no heavy frameworks

### 5. Robust lifecycle
- Clean shutdown on USB disconnect (LIBUSB_ERROR_NO_DEVICE)
- Skip first corrupt frame after init
- Handle partial/malformed packets gracefully
- Log to journald (stderr when run from udev/systemd)

## Non-Goals (for v1)

- Kernel driver / mainline submission
- Camera parameter control (device has none)
- Audio (device has no audio interface)
- Windows / macOS
- Multi-camera multiplexing (single device → single loopback)
- GUI on Linux (the V4L2 loopback IS the interface)
- Android system-wide virtual camera (requires root / HAL access)

---

## Part 2: Android Viewer App

### Architecture

```
┌─────────────────────────────────────────┐
│  Android UI (SurfaceView / TextureView) │
├─────────────────────────────────────────┤
│  JPEG decode (BitmapFactory or MediaCodec)│
├─────────────────────────────────────────┤
│  Protocol layer (same logic as Linux)   │
│   1. claimInterface(0), claimInterface(1)│
│   2. setInterface(1, altSetting=1)      │
│   3. bulkTransfer(EP_OUT, magic init)   │
│   4. bulkTransfer(EP_IN) → JPEG frames  │
├─────────────────────────────────────────┤
│  Android USB Host API                   │
│  (UsbManager → UsbDeviceConnection)     │
├─────────────────────────────────────────┤
│  USB OTG / USB-C                        │
├─────────────────────────────────────────┤
│  Hardware: 2ce3:3828 otoscope           │
└─────────────────────────────────────────┘
```

### Android Design Goals

1. **USB Host API for device I/O** — no NDK/JNI needed. Java/Kotlin
   `UsbDeviceConnection.bulkTransfer()` is sufficient for 640x480 JPEG
   at 15-30 fps.

2. **Permission via intent filter** — declare USB device filter in
   AndroidManifest.xml so the app auto-launches when the otoscope is
   plugged in, and the user gets the standard "allow USB access" dialog.

3. **Live preview** — decode JPEG frames via `BitmapFactory` and render
   to a `SurfaceView`. No OpenCV or native code required.

4. **Capture to gallery** — save individual frames as JPEG to
   MediaStore.

5. **Minimal APK** — pure Kotlin, no native libraries, no heavy deps.
   Target API 26+ (Android 8.0+, covers >95% of devices).

### Android Non-Goals

- System camera registration (not possible without root)
- Video recording (can be added later by writing MJPEG or re-encoding)
- Dual-camera switching (can be added later)

### Key Android APIs

| API | Purpose |
|-----|---------|
| `UsbManager.getDeviceList()` | Enumerate USB devices |
| `UsbDeviceConnection.claimInterface()` | Claim vendor-specific interfaces |
| `UsbDeviceConnection.setInterface()` | Set alt setting 1 on interface 1 |
| `UsbDeviceConnection.bulkTransfer()` | Send init commands, read JPEG stream |
| `BitmapFactory.decodeByteArray()` | Decode JPEG → Bitmap |
| `SurfaceView` / `TextureView` | Render frames |
| `MediaStore` | Save captures to gallery |

## Protocol Summary

See `docs/protocol-analysis.md` for full details. The short version:

```
INIT:
  claim interfaces 0 and 1
  set interface 1 alt setting 1
  clear halt on EP 0x01
  write EP 0x02: FF 55 FF 55 EE 10     (magic)
  write EP 0x01: BB AA 05 00 00         (start stream)
  sleep 300ms

STREAM:
  loop:
    bulk_read(EP 0x81, 64KB)
    strip 12-byte header (5 USB + 7 camera)
    accumulate payload until frame_id changes or EOI (FF D9) found
    → complete JPEG frame (640x480, ~20-60KB)

SHUTDOWN:
  set interface 1 alt setting 0
  release interfaces
  reset device
```

## File Layout (proposed)

```
anyscope/
├── linux/
│   ├── anyscoped.c          # daemon: libusb → v4l2loopback bridge
│   ├── Makefile
│   ├── 99-anyscope.rules    # udev rule for permissions + auto-start
│   └── anyscoped.service    # systemd unit (optional, alternative to udev)
├── android/
│   ├── app/src/main/
│   │   ├── java/.../
│   │   │   ├── MainActivity.kt
│   │   │   ├── UsbCameraService.kt   # USB host protocol impl
│   │   │   └── FrameDecoder.kt       # JPEG reassembly
│   │   ├── res/xml/
│   │   │   └── usb_device_filter.xml  # VID/PID intent filter
│   │   └── AndroidManifest.xml
│   ├── build.gradle.kts
│   └── ...
├── protocol/                # shared protocol docs (cross-platform)
│   └── (symlink or copy of docs/protocol-analysis.md)
└── README.md
```

## Key Implementation Decisions

### Language: C
- Matches libusb and V4L2 APIs natively (both are C)
- No runtime dependencies beyond libc + libusb
- The CC0-licensed C++ PoC is the best reference; trivial to port to C

### Frame delimiting: frame_id change (primary), EOI scan (fallback)
- The C++ PoC uses frame_id change — simpler and faster
- EOI scan as fallback handles edge cases with device 0329:2022
- First frame after init is always discarded

### v4l2loopback interaction
- Open `/dev/videoN` (user-configurable or auto-detected)
- `VIDIOC_S_FMT`: set `V4L2_PIX_FMT_MJPEG`, 640x480
- `write()` each complete JPEG frame
- v4l2loopback handles timing/buffering for consumers

### Hot-plug via udev
```
# /etc/udev/rules.d/99-anyscope.rules
ACTION=="add", \
  SUBSYSTEM=="usb", \
  ATTR{idVendor}=="2ce3", \
  ATTR{idProduct}=="3828", \
  MODE="0666", \
  RUN+="/usr/local/bin/anyscoped --daemon"

ACTION=="remove", \
  SUBSYSTEM=="usb", \
  ENV{ID_VENDOR_ID}=="2ce3", \
  ENV{ID_MODEL_ID}=="3828", \
  RUN+="/usr/bin/pkill -f anyscoped"
```

## Source Materials Index

Included materials in this repository:

### Reference Implementations (repos/)
| Directory | Description | License | Key file |
|-----------|-------------|---------|----------|
| `repos/geek-szitman-supercamera/` | C++ PoC with OpenCV GUI | CC0 | `supercamera_poc.cpp` |
| `repos/supercamera-pypi/` | Python userspace driver (pip) | MIT | `supercamera-whl/supercamera/camera.py` |
| `repos/ros1-fantronics-endoscope/` | ROS1 node wrapper | Unspecified | — |

### Documentation (docs/)
| File | Description |
|------|-------------|
| `protocol-analysis.md` | Full protocol spec with packet layouts |
| `usb-descriptor-dump.txt` | Raw `lsusb -v` output from this device |
| `licenses.md` | License summary and compatibility notes |
| `readme-geek-szitman-supercamera.md` | C++ PoC README |
| `readme-v4l2loopback.md` | v4l2loopback README |
| `supercamera-pypi-metadata.md` | PyPI package page |
| `libusb-api-overview.md` | libusb 1.0 API reference |
| `forum-opensuse-endoscope.md` | openSUSE thread (diagnostics) |
| `forum-linuxmint-endoscope.md` | Linux Mint thread (attempted) |
| `android-research.md` | Android virtual camera feasibility analysis |

The GPL-3.0 kernel-driver reference is discussed in `docs/licenses.md` but is
not bundled in this committed tree.

### This Device (docs/)
| File | Description |
|------|-------------|
| `usb-descriptor-dump.txt` | `lsusb -v` for the actual plugged-in device |

## Getting Started (for the implementer)

### Linux track
1. Read `docs/protocol-analysis.md` — the full protocol in ~100 lines
2. Read `repos/geek-szitman-supercamera/supercamera_poc.cpp` — cleanest
   implementation, CC0 licensed, ~430 lines total
3. Read `repos/supercamera-pypi/supercamera-whl/supercamera/camera.py` —
   most complete init/shutdown sequence with edge case handling
4. Read `docs/readme-v4l2loopback.md` — how to create and write to a
   virtual V4L2 device
5. Build the C++ PoC first to verify the device works:
   ```
   cd repos/geek-szitman-supercamera
   make
   sudo ./out     # or set udev rule first
   ```
6. Then start writing `anyscoped.c`

### Android track
1. Read `docs/protocol-analysis.md` — same protocol, different transport
2. Read `docs/android-research.md` — platform constraints and API mapping
3. Read `repos/supercamera-pypi/supercamera-whl/supercamera/camera.py` —
   the init/stream/shutdown logic translates directly to Kotlin using
   `UsbDeviceConnection.bulkTransfer()`
4. Key mapping: libusb → Android USB Host API
   - `libusb_claim_interface()` → `UsbDeviceConnection.claimInterface()`
   - `libusb_set_interface_alt_setting()` → `UsbDeviceConnection.setInterface()`
   - `libusb_bulk_transfer()` → `UsbDeviceConnection.bulkTransfer()`
   - `libusb_clear_halt()` → `UsbRequest` with control transfer
5. Start with a single-activity app: USB permission → init → bulk read
   loop on background thread → `BitmapFactory.decodeByteArray()` →
   `ImageView` or `SurfaceView`

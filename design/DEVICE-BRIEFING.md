# AnyScope USB Otoscope — Linux Support Briefing

## Device Identity

| Field | Value |
|-------|-------|
| USB ID | `2ce3:3828` |
| Manufacturer | Geek szitman |
| Product | AKE39 / "supercamera" |
| Official app | "Usee Plus" (iOS/Android only) |
| USB speed | High Speed (480 Mbps) |
| Actual resolution | 640x480 |
| Protocol | Proprietary (`com.useeplus.protocol`), **not UVC** |

## Why It Doesn't Just Work

The device advertises `bInterfaceClass 255` (Vendor Specific) on both interfaces
instead of USB Video Class. The Linux `uvcvideo` driver ignores it entirely — no
`/dev/video*` node is created. Power is delivered (the LED lights up), and the
kernel enumerates the device, but no standard video tool can talk to it.

## Reverse-Engineered Protocol (known)

The protocol has already been fully reverse-engineered from the Android APK:

1. **Init**: select interface 1 / alt-setting 1, then send `BB AA 05 00 00` to
   bulk OUT endpoint `0x01`.
2. **Stream**: read bulk IN endpoint `0x81`. Each USB packet has a 12-byte header
   starting `AA BB 07`.
3. **Frames**: payload is JPEG. Frames are delimited by SOI (`FF D8`) / EOI
   (`FF D9`) markers and may span multiple USB packets.

That's it — there is no complex negotiation, no encryption, no authentication.

## Existing Prior Art

| Project | Language | Approach | Status |
|---------|----------|----------|--------|
| `supercamera` (PyPI) | Python + libusb | Userspace, pip-installable | Works, live preview via OpenCV |
| `hbens/geek-szitman-supercamera` | C++ | Userspace, libusb + OpenCV GUI | PoC, CC0 license |
| `MAkcanca/useeplus-linux-driver` | C | Kernel module, `/dev/supercamera` char device | Works, but no V4L2 |
| `SMSL-Project/ros1-fantronics-endoscope` | Python/ROS | ROS1 node publishing image topics | Niche |

None of these expose the camera as a standard V4L2 device, so tools like
`ffmpeg -f v4l2`, OBS, Cheese, or guvcview cannot use it.

## What Does NOT Work

- Any V4L2 / UVC tool (no device node exists)
- `usb_modeswitch` (device is not a mode-switching modem)
- Forcing UVC via `uvcvideo` `new_id` (descriptors are incompatible)

---

# Design Goals for a Userspace Support Tool

## Scope

A minimal userspace daemon/library that bridges this proprietary camera to the
standard Linux video stack.

## Goals

1. **Stream JPEG frames from the device via libusb.** Implement the known
   init → bulk-read → JPEG-extract pipeline. No kernel module required.

2. **Expose a virtual V4L2 device** (via `v4l2loopback` or similar) so that
   every standard Linux video tool — ffmpeg, OBS, mpv, Cheese, browser
   WebRTC — sees the otoscope as a normal camera at `/dev/videoN`.

3. **Zero-config plug-and-play.** A udev rule should trigger the daemon
   automatically on device insertion and tear it down on removal. The user
   should never have to run a command manually.

4. **Non-root operation.** Ship a udev rule that sets device permissions so the
   daemon runs unprivileged:
   ```
   SUBSYSTEMS=="usb", ATTRS{idVendor}=="2ce3", ATTRS{idProduct}=="3828", MODE="0666"
   ```

5. **Minimal dependencies.** Target: libusb-1.0 + v4l2loopback (kernel module,
   widely packaged). Avoid OpenCV or heavy frameworks in the core path.

## Non-Goals (for now)

- Kernel driver / mainline submission
- Camera parameter control (focus, exposure) — device doesn't support it
- Audio (device has no audio interface)
- Windows / macOS support
- Multi-camera multiplexing (can be added later)

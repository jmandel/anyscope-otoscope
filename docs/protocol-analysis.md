# USB Protocol Analysis: com.useeplus.protocol

Reverse-engineered from Android APK and confirmed by three independent
implementations (C++, Python, kernel module).

## USB Topology

```
Device: 2ce3:3828  (alt: 0329:2022)
USB 2.0 High Speed (480 Mbps)
Bus Powered, MaxPower 100mA

Interface 0  "iAP" (heartbeat/control)
  bInterfaceClass    255  Vendor Specific
  bInterfaceSubClass 240
  bInterfaceProtocol   0
  EP 0x82 IN   Bulk  512 bytes   ← heartbeat reads
  EP 0x02 OUT  Bulk  512 bytes   → magic init command

Interface 1  "com.useeplus.protocol" (video stream)
  bInterfaceClass    255  Vendor Specific
  bInterfaceSubClass 240
  bInterfaceProtocol   1
  Alt Setting 0: no endpoints (idle)
  Alt Setting 1: (active streaming)
    EP 0x81 IN   Bulk  512 bytes   ← video data
    EP 0x01 OUT  Bulk  512 bytes   → connect command
```

## Initialization Sequence

### Step 1: Claim interfaces
```
claim_interface(0)     # iAP
claim_interface(1)     # video
```

### Step 2: Drain heartbeat data from Interface 0
```
repeat up to 30 times:
    bulk_read(EP 0x82, 512 bytes, timeout=100ms)
    break on timeout/error
```

### Step 3: Activate video endpoints
```
set_interface_alt_setting(interface=1, alt_setting=1)
clear_halt(EP 0x01)
```

### Step 4: Send magic init on Interface 0
```
bulk_write(EP 0x02):  FF 55 FF 55 EE 10
```

### Step 5: Send connect/start-stream on Interface 1
```
bulk_write(EP 0x01):  BB AA 05 00 00
```

### Step 6: Wait ~300ms for camera to begin streaming

## Packet Format

All data arrives on EP 0x81 IN via bulk reads (max 1024 bytes per transfer,
though implementations typically request 512-65536).

### USB-level frame header (5 bytes, little-endian)

```
Offset  Size  Field        Value/Meaning
─────────────────────────────────────────
0x00    2     magic        0xBBAA (constant)
0x02    1     camera_id    7 or 11
0x03    2     length       payload length (excludes this 5-byte header)
```

### Camera-level frame header (7 bytes, follows USB header)

```
Offset  Size  Field        Value/Meaning
─────────────────────────────────────────
0x00    1     frame_id     increments per JPEG frame (wraps at 256)
0x01    1     camera_num   0 or 1 (dual-camera devices)
0x02    1     flags        bit 0: has_g_sensor
                           bit 1: button_press
                           bits 2-7: reserved (0)
0x03    4     g_sensor     accelerometer data (if has_g set)
```

**Total header: 12 bytes** (5 USB + 7 camera)

### Payload

Raw JPEG data follows the 12-byte header. A single JPEG frame spans
multiple USB packets. Frames are delimited by:
- **SOI** (Start of Image): `FF D8`
- **EOI** (End of Image): `FF D9`

Frame reassembly: accumulate payload bytes across packets sharing the
same `frame_id`. When `frame_id` changes, the previous frame is complete.
Alternatively, scan for EOI marker.

## Frame Properties

- Resolution: 640x480 (fixed, not negotiable)
- Format: JPEG (baseline DCT, 8-bit)
- Framerate: ~15-30 fps (device-dependent, not controllable)
- Typical JPEG size: 20-60 KB per frame

## Shutdown

```
set_interface_alt_setting(interface=1, alt_setting=0)   # deactivate endpoints
release_interface(1)
release_interface(0)
device_reset()   # ensures clean state for next session
```

## Known Device Variants

| USB ID      | Name               | Notes                              |
|-------------|--------------------|------------------------------------|
| 2ce3:3828   | Geek szitman AKE39 | Most common, confirmed working     |
| 0329:2022   | supercamera        | Same protocol, minor packet quirks |

## Button Events

The physical button on the device sets bit 1 of the flags byte.
Implementations detect this per-packet and fire a callback.
Short press = save frame, long press = switch camera (on dual models).

## Quirks and Edge Cases

1. **First frame after init is always corrupt** — skip it.
2. **Device 0329:2022** may include bytes from the next frame at the end
   of a packet — length field may undercount; handle gracefully.
3. **No error recovery** — if the stream stalls, the only fix is to
   reset the device and re-init.
4. **No parameter control** — focus, exposure, white balance are all
   fixed in hardware.

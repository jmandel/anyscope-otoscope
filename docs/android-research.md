# Android Research: Non-UVC USB Camera on Non-Rooted Phones

Research date: 2026-04-10
Device: Geek szitman supercamera (2ce3:3828 / 0329:2022), proprietary com.useeplus.protocol

---

## Table of Contents

1. [Virtual Camera Registration (No Root)](#1-virtual-camera-registration-no-root)
2. [USB Host API for Vendor-Specific Devices](#2-usb-host-api-for-vendor-specific-devices)
3. [Android Equivalent of v4l2loopback](#3-android-equivalent-of-v4l2loopback)
4. [What Usee Plus / UseeePlus Did](#4-what-usee-plus--useeeplus-did)
5. [Open-Source Android Apps for Non-UVC USB Cameras](#5-open-source-android-apps-for-non-uvc-usb-cameras)
6. [Android 14+ Virtual Camera Capabilities](#6-android-14-virtual-camera-capabilities)
7. [Practical Approach Summary](#7-practical-approach-summary)
8. [Conclusion: What's Possible and What's Not](#8-conclusion-whats-possible-and-whats-not)

---

## 1. Virtual Camera Registration (No Root)

### Question: Can an Android app register a virtual camera that other apps can use via Camera2 API, WITHOUT root?

### Answer: No — not as a true system camera.

**The Android camera subsystem is locked down:**

- The Camera2 API (`android.hardware.camera2`) is a **consumer-only** API. Apps can
  open cameras, configure sessions, and receive frames, but there is no public API for
  an app to **register** a new camera source that other apps can discover.
- Camera sources are registered by **Camera HAL (Hardware Abstraction Layer)** implementations,
  which are system-level native services running in the `cameraserver` process. Adding a new
  camera HAL requires:
  - A native shared library implementing `ICameraProvider` (HIDL) or `ICameraProvider` (AIDL, Android 13+)
  - A manifest entry in `/vendor/etc/vintf/manifest.xml`
  - SELinux policy adjustments
  - All of these require **root/system access** or a custom ROM.

- There is no `ContentProvider`-like mechanism for cameras. Unlike storage or contacts,
  the camera subsystem does not have a pluggable provider model accessible to third-party apps.

- **MediaProjection API** allows screen capture, not camera injection.

- **CameraX** is a Jetpack library that wraps Camera2 — it is also consumer-only.

**Workarounds that do NOT work without root:**
- Writing a fake Camera HAL (requires `/vendor` partition access)
- Modifying `cameraserver` configuration (requires root)
- Using `v4l2loopback` equivalent (Android kernel does not support loadable modules on non-rooted devices)

### Partial Workaround: Virtual Camera via Companion Device Manager (Android 14+)

See [Section 6](#6-android-14-virtual-camera-capabilities) for the new Android 14+ `VirtualDeviceManager` approach, which is the closest thing to this but has significant limitations.

---

## 2. USB Host API for Vendor-Specific Devices

### Question: Can an app claim a USB device with vendor-specific class and do bulk transfers in userspace (like libusb)?

### Answer: YES — this is fully supported and is the primary viable path.

**Android USB Host API (`android.hardware.usb`)** provides:

```java
// Key classes:
UsbManager          // enumerate devices, request permission, open connections
UsbDevice           // represents a USB device
UsbDeviceConnection // opened connection, enables low-level transfers
UsbInterface        // represents a USB interface
UsbEndpoint         // represents an endpoint (bulk, interrupt, etc.)
```

**Capabilities — all available WITHOUT root:**

| Operation | Supported | API |
|-----------|-----------|-----|
| Enumerate connected USB devices | Yes | `UsbManager.getDeviceList()` |
| Filter by VID/PID (2ce3:3828) | Yes | `UsbDevice.getVendorId()` / `getProductId()` |
| Request user permission | Yes | `UsbManager.requestPermission()` |
| Open device connection | Yes | `UsbManager.openDevice()` |
| Claim interface (vendor-specific class 255) | Yes | `UsbDeviceConnection.claimInterface()` |
| Set alternate interface setting | Yes | `UsbDeviceConnection.setInterface()` (API 21+) |
| Bulk transfers (read/write) | Yes | `UsbDeviceConnection.bulkTransfer()` |
| Control transfers | Yes | `UsbDeviceConnection.controlTransfer()` |
| Raw USB request | Yes | `UsbRequest` for async transfers |

**Key details for our device:**

1. **Permission model**: The user must grant permission via a system dialog when the app
   first accesses the device. An intent filter in `AndroidManifest.xml` can auto-launch
   the app when the device is plugged in:

   ```xml
   <activity android:name=".MainActivity">
       <intent-filter>
           <action android:name="android.hardware.usb.action.USB_DEVICE_ATTACHED" />
       </intent-filter>
       <meta-data
           android:name="android.hardware.usb.action.USB_DEVICE_ATTACHED"
           android:resource="@xml/device_filter" />
   </activity>
   ```

   `res/xml/device_filter.xml`:
   ```xml
   <resources>
       <usb-device vendor-id="11491" product-id="14376" />  <!-- 0x2CE3 / 0x3828 -->
       <usb-device vendor-id="809" product-id="8226" />     <!-- 0x0329 / 0x2022 -->
   </resources>
   ```

2. **Interface claiming**: `claimInterface(usbInterface, true)` — the `true` parameter
   forces detach of any kernel driver, which is important since Android may try to bind
   the generic USB driver.

3. **Alternate settings**: `setInterface(usbInterface)` can be used, but the API for
   selecting a *specific* alt setting is limited. On API 21+,
   `UsbDeviceConnection.setInterface(UsbInterface)` works where `UsbInterface` represents
   a specific alt setting. You get alt settings via `UsbDevice.getInterface(index)` — each
   alt setting appears as a separate `UsbInterface` object.

4. **Bulk transfer**: `bulkTransfer(endpoint, buffer, length, timeout)` — synchronous.
   For better performance, use `UsbRequest` for asynchronous (queued) transfers. The
   protocol needs bulk reads of up to 64KB at a time on EP 0x81.

5. **No libusb required**: Android's native API is sufficient. However, `libusb` can
   also be used via JNI/NDK if preferred — Android's USB filesystem (`/dev/bus/usb/...`)
   is accessible to the app that has been granted USB permission.

**Performance considerations:**
- Java `bulkTransfer()` has overhead due to JNI boundary crossing and buffer copying.
- For high-throughput streaming (MJPEG at 30fps), using `UsbRequest` (async) or
  native code via NDK with `libusb` is recommended.
- The supercamera protocol sends 640x480 JPEG frames at ~15-30fps, with each frame
  being 20-60KB. This is moderate bandwidth (~1-2 MB/s) and well within what the
  Java API can handle.

**This is exactly how the original Usee Plus app works** (see Section 4).

---

## 3. Android Equivalent of v4l2loopback

### Question: Is there an Android equivalent — a way to inject frames into the camera subsystem?

### Answer: No equivalent exists for non-rooted Android.

**Why not:**

- `v4l2loopback` is a **Linux kernel module** that creates virtual V4L2 devices. Android
  uses the Linux kernel but:
  - **Kernel module loading is disabled** on production (non-rooted) Android devices.
    The kernel is signed and verified at boot.
  - Even if you could load modules, SELinux policies would prevent `cameraserver` from
    accessing an unauthorized V4L2 device.
  - The Android camera stack (Camera HAL -> camera service -> Camera2 API) does NOT
    directly use V4L2 in most cases — the HAL abstracts this away, and many vendors
    use their own proprietary camera drivers.

- **Android's camera pipeline:**
  ```
  App (Camera2 API)
      ↓
  CameraService (system_server process)
      ↓
  Camera Provider (HAL, runs in a separate process)
      ↓
  Kernel driver (V4L2 or vendor-specific)
  ```
  Injecting at any level below the app requires system-level access.

**What rooted devices can do (for reference):**
- Load a `v4l2loopback` kernel module (requires custom kernel or permissive SELinux)
- Write a custom Camera HAL provider
- Use Magisk modules to add virtual camera support

**Non-root alternatives for frame injection (not into camera subsystem):**
- **MediaProjection + VirtualDisplay**: Can create a virtual display and capture it, but
  this is output, not input to the camera system.
- **SurfaceTexture sharing**: An app can render frames to a `Surface` and share that
  `Surface` with another app via AIDL, but both apps must explicitly cooperate — this
  is not "system-wide" camera availability.

---

## 4. What Usee Plus / UseeePlus Did

### Question: Did the original app just show its own viewer, or register as a system camera?

### Answer: It was a standalone viewer app only — it did NOT register as a system camera.

**Evidence and analysis:**

1. **APK reverse engineering** (referenced in project's protocol analysis) shows the app:
   - Uses Android USB Host API to claim the vendor-specific interfaces
   - Sends the proprietary init sequence (FF 55 FF 55 EE 10 on EP 0x02, BB AA 05 00 00 on EP 0x01)
   - Reads MJPEG frames from EP 0x81
   - Displays them in its own `SurfaceView` / `TextureView`
   - Provides photo capture (save JPEG) and video recording (local file)
   - Supports dual-camera switching via button events

2. **No camera HAL registration**: The APK does not contain any native libraries for
   camera HAL implementation, no AIDL/HIDL service definitions for camera providers,
   and no system-level manifest declarations. It is a purely userspace application.

3. **App description and behavior**: The Usee Plus app on Google Play was described as a
   dedicated viewer for "WiFi endoscope" and "USB endoscope" devices. Users reported
   that the camera was ONLY visible within the Usee Plus app, not in other camera apps
   like Google Camera, Zoom, etc.

4. **Protocol name**: The `com.useeplus.protocol` string in the USB interface descriptor
   is literally the app's package name, confirming the tight coupling between hardware
   vendor and app.

5. **Similar apps** (Depstech, Oasis, various "endoscope" apps on Play Store) all follow
   the same pattern: standalone viewer with USB Host API, no system camera registration.

---

## 5. Open-Source Android Apps for Non-UVC USB Cameras

### Question: Are there any open-source Android apps that handle non-UVC USB cameras?

### Answer: Very few, and mostly for UVC. None found for the useeplus protocol specifically.

**Relevant projects:**

| Project | What it does | Non-UVC support | Source |
|---------|-------------|-----------------|--------|
| **UVCCamera / AndroidUSBCamera** | Wraps `libuvc` for Android via JNI. Popular library by saki4510t. | No — UVC only | github.com/saki4510t/UVCCamera |
| **libuvccamera** | Fork of UVCCamera with improvements | No — UVC only | Various forks on GitHub |
| **USB Camera Standard** | Basic UVC camera viewer | No — UVC only | Play Store (closed source) |
| **UsbWebCamera** | Older project for USB webcams on Android | UVC only | GitHub (archived) |

**For non-UVC / proprietary protocols:**

- **No open-source Android app exists** for the supercamera/useeplus protocol.
- The Python `supercamera` package (PyPI) implements the protocol but targets desktop
  Linux/macOS, not Android.
- The C++ viewer by Geek szitman also targets desktop Linux.
- The Linux kernel driver targets desktop Linux.

**Why this gap exists:**
- Most USB cameras sold for Android use are either UVC-compliant or WiFi-based.
- The few proprietary-protocol devices (like this one) are supported only by the
  manufacturer's closed-source app.
- Android developers working with USB cameras overwhelmingly use UVC via the
  `UVCCamera` library.

**Opportunity**: An open-source Android app implementing the useeplus/supercamera
protocol would be novel. The USB Host API is fully capable of it (see Section 2).

---

## 6. Android 14+ Virtual Camera Capabilities

### Question: What about CameraX or Camera2 virtual camera provider introduced in Android 14+?

### Answer: Android 14 introduced `VirtualDeviceManager` which CAN create virtual cameras, but with major caveats.

### VirtualDeviceManager (Android 14, API 34)

Android 14 introduced `android.companion.virtual.VirtualDeviceManager` as part of the
cross-device experiences framework (designed for remote phone access, ChromeOS integration, etc.).

**What it can do:**
```java
VirtualDeviceManager vdm = getSystemService(VirtualDeviceManager.class);

VirtualDeviceParams params = new VirtualDeviceParams.Builder()
    .build();

VirtualDevice virtualDevice = vdm.createVirtualDevice(
    associationId,  // from CompanionDeviceManager
    params
);

// Create a virtual camera on the virtual device
VirtualCameraConfig cameraConfig = new VirtualCameraConfig.Builder("usb-otoscope")
    .addStreamConfiguration(
        VirtualCameraStreamConfig(
            /* width */ 640,
            /* height */ 480,
            /* format */ ImageFormat.JPEG,
            /* maxFps */ 30
        )
    )
    .build();

VirtualCamera virtualCamera = virtualDevice.createVirtualCamera(cameraConfig);
```

**Critical limitations that make this impractical for our use case:**

1. **Requires CompanionDeviceManager association**: The `VirtualDeviceManager` API requires
   an `associationId` from `CompanionDeviceManager`. This is designed for companion devices
   (watches, tablets, PCs), not for arbitrary USB peripherals. Getting an association for a
   USB device that is not a recognized companion device type is not straightforward.

2. **Virtual device context**: The virtual camera exists in the context of a `VirtualDevice`,
   which represents a *remote device*. Apps running on the virtual device's display can see
   the camera, but apps on the **local phone's main display cannot**. This is by design —
   it's meant for streaming a phone's camera to a remote device, not for creating a local
   virtual camera.

3. **Android 15 (API 35) improvements**: Android 15 expanded `VirtualCamera` with:
   - `VirtualCameraCallback` for frame injection
   - Better stream configuration
   - But the fundamental limitation remains: virtual cameras are scoped to virtual devices,
     not the main device.

4. **`CREATE_VIRTUAL_DEVICE` permission**: Requires the `CREATE_VIRTUAL_DEVICE` signature-level
   permission or privileged app status on most OEM implementations. Third-party apps from the
   Play Store typically cannot obtain this permission.

5. **OEM adoption**: As of early 2026, `VirtualDeviceManager` is primarily implemented on
   Pixel devices and select Samsung/Google-certified devices. Many OEMs do not fully implement
   this API.

### CameraX Extensions

CameraX (Jetpack library) does not provide virtual camera capabilities. It is a convenience
wrapper around Camera2 for consuming camera frames, not producing them.

### Android Automotive / Virtual Camera HAL

There is a `VirtualCameraProvider` in AOSP (under `hardware/interfaces/camera/provider/`)
that allows creating cameras from configuration files. This is:
- Part of the **vendor** image, not accessible to apps
- Used by Android Automotive and Android Emulator
- Requires system/root access to configure

### Summary for Android 14+

The `VirtualDeviceManager` API is the closest Android has come to allowing apps to create
virtual cameras, but it is **not suitable** for our use case because:
- The virtual camera is scoped to a virtual device context, not visible system-wide
- Permission requirements effectively block third-party Play Store apps
- It was designed for remote desktop / multi-device scenarios, not USB peripheral integration

---

## 7. Practical Approach Summary

### (a) Just Viewing in Your Own App

**Verdict: Fully achievable, well-supported, no root needed.**

**Architecture:**
```
USB OTG Cable
    ↓
Android USB Host API (claim interfaces, bulk transfers)
    ↓
Protocol Handler (Java/Kotlin or NDK/C++)
  - Send init sequence (FF 55 FF 55 EE 10, BB AA 05 00 00)
  - Read bulk data from EP 0x81
  - Parse 12-byte headers, reassemble JPEG frames
    ↓
JPEG Decode (Android BitmapFactory or libjpeg-turbo via NDK)
    ↓
Display (SurfaceView, TextureView, or Jetpack Compose Canvas)
```

**Implementation options:**

| Approach | Pros | Cons |
|----------|------|------|
| **Pure Kotlin/Java** using `UsbDeviceConnection` | Simple, no NDK needed, ~500 lines | Slightly higher latency from JNI overhead |
| **NDK/C++ with libusb** | Best performance, can reuse existing C code | More complex build, JNI bridging needed |
| **NDK/C++ with Android USB fd** | Good performance, no libusb dependency | Must pass fd from Java to native via `getFileDescriptor()` |

**Recommended approach**: Start with pure Kotlin using `UsbDeviceConnection.bulkTransfer()`.
At 640x480 JPEG, 15-30fps, the Java API is more than adequate. Optimize to NDK only if
latency is unacceptable.

**Key implementation notes:**
- Use `HandlerThread` or Kotlin coroutines on `Dispatchers.IO` for the USB read loop
- Decode JPEG on a background thread, post `Bitmap` to UI thread
- Use `SurfaceView` for lowest-latency display (direct compositor path)
- Handle USB permission via `BroadcastReceiver` for `ACTION_USB_DEVICE_ATTACHED`
- Handle device disconnection via `ACTION_USB_DEVICE_DETACHED`

**Features easily achievable:**
- Live preview
- Photo capture (already have JPEG frames)
- Video recording (use `MediaCodec` to encode JPEG frames to H.264, mux with `MediaMuxer`)
- Dual camera switching (send appropriate command)
- Button press detection (monitor flags byte)
- LED control (if supported by protocol variant)

### (b) Making It Available System-Wide

**Verdict: NOT achievable on non-rooted Android. Workarounds are limited.**

**What "system-wide" means and why it's blocked:**

| Requirement | Status | Reason |
|-------------|--------|--------|
| Appear in Camera2 API device list | BLOCKED | Requires Camera HAL registration (system/root) |
| Usable in Zoom/Teams/Meet | BLOCKED | These apps use Camera2 API |
| Usable in Instagram/Snapchat | BLOCKED | These apps use Camera2 API |
| Selectable as camera in any app | BLOCKED | No public API for camera source registration |

**Best available workarounds (all have significant limitations):**

1. **Screen sharing / Virtual display trick**:
   - Your app displays the camera feed full-screen
   - In Zoom/Teams, share screen instead of camera
   - Quality loss from re-encoding, aspect ratio issues, UI elements visible
   - Works for video calls in a pinch

2. **Custom RTSP/MJPEG server on localhost**:
   - Your app streams to `rtsp://localhost:8554/camera`
   - Some apps (e.g., OBS, VLC) can consume RTSP streams
   - But mainstream camera apps (Zoom, Instagram) cannot open RTSP sources

3. **Overlay / Picture-in-Picture**:
   - Your app shows the feed in a floating window overlay
   - User can see it alongside other apps
   - But other apps still cannot ACCESS the frames programmatically

4. **Companion app with IPC**:
   - If you control both the camera app and the consuming app, you can share frames
     via AIDL, ContentProvider, shared memory, or local socket
   - Not useful for third-party apps

5. **Root-only approaches** (listed for completeness):
   - Magisk module that installs a virtual Camera HAL
   - `v4l2loopback` kernel module loading
   - Xposed/LSPosed framework hooks into `cameraserver`
   - Custom ROM with virtual camera support built in

---

## 8. Conclusion: What's Possible and What's Not

### POSSIBLE on non-rooted Android:

| Feature | Confidence | Complexity |
|---------|------------|------------|
| Communicate with device via USB Host API | Certain | Low |
| Send/receive bulk transfers (full protocol) | Certain | Low |
| Claim vendor-specific interfaces | Certain | Low |
| Set alternate interface settings | Certain | Low |
| Decode and display JPEG frames in own app | Certain | Low-Medium |
| Save photos from the stream | Certain | Low |
| Record video from the stream | Certain | Medium |
| Detect button presses | Certain | Low |
| Switch dual cameras | Certain | Low |

### NOT POSSIBLE on non-rooted Android:

| Feature | Reason | Workaround |
|---------|--------|------------|
| Register as system camera (Camera2 source) | Requires Camera HAL (system-level) | None viable |
| Appear in other apps' camera picker | Same as above | Screen sharing hack |
| Use in Zoom/Teams/Instagram as camera | Same as above | Screen share only |
| Load kernel modules (v4l2loopback-like) | Locked bootloader, verified boot | Root + custom kernel |
| Create virtual camera via VirtualDeviceManager | Permission-gated, scoped to virtual devices | None — API design limitation |

### Recommended Path Forward:

1. **Phase 1**: Build an Android app with a standalone viewer using USB Host API.
   This is straightforward and well-proven. The existing protocol knowledge from
   the Python/C++ implementations maps directly to Android's USB API.

2. **Phase 2**: Add recording, photo capture, and device management features to
   make the app a complete replacement for Usee Plus.

3. **Phase 3 (if system-wide camera is essential)**: Either:
   - Accept root requirement and build a Magisk module with virtual Camera HAL
   - Monitor Android API evolution (VirtualDeviceManager may become more capable)
   - Lobby for an Android API that allows apps to register camera sources (unlikely
     to happen due to security concerns)

### Key Takeaway:

**Building a dedicated viewer app is the practical, achievable goal on non-rooted Android.**
The USB Host API gives full access to the device's proprietary protocol without root.
System-wide camera integration is fundamentally blocked by Android's security architecture
and would require root access or a future Android API change.

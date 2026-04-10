# Android Viewer

This directory contains the Android app for the AnyScope / supercamera USB
otoscope.

## Scope

On stock non-root Android, this app can provide a standalone viewer and capture
experience. It cannot register the scope as a true system camera for other apps.
That would require Camera HAL integration or root-level changes outside the
scope of a normal application.

## Build

The project uses:

- Android Gradle Plugin `8.7.3`
- Gradle `8.9`
- Kotlin `1.9.24`
- `compileSdk = 35`
- `minSdk = 26`

From this directory:

```bash
./gradlew assembleDebug
```

## Install

Once `adb devices` shows the phone:

```bash
./gradlew installDebug
adb shell am start -n org.anyscope.viewer/.MainActivity
```

The app also declares a USB device filter so Android can offer to open it when
the scope is attached.

## Wireless Debugging Note

`adb pair` only exchanges keys. You still need a live debugging transport:

```bash
adb connect PHONE_IP:DEBUG_PORT
adb devices -l
```

Use the `IP address & Port` entry shown on the Android Wireless debugging page,
not the pairing port.

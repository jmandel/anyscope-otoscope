# External USB Camera in Endoscope - openSUSE Forum Thread

Source: https://forums.opensuse.org/t/external-usb-camera-in-endoscope/175342

## Original Post (Giorgio_os, May 29, 2024)

A user with a Geek szitman supercamera endoscope reported that while the device works on Android via the Usee app, it won't function on their openSUSE notebook. Despite installing Guvcview, Cheese, and Webcamoid, "the external camera isn't recognized as an available device." The system identified it via `lsusb` (ID 2ce3:3828).

## Key Discussion Points

### Initial Problem Recognition (cmix, June 15)

Another user confirmed the same issue, noting the camera "is not recognized as UVC device." Attempts to create custom udev rules were unsuccessful.

### Diagnosis (ConcentratedCancer, July 25)

The critical finding emerged: while the device is technically UVC-based, "the UVC Driver does not register with the device." When forced registration was attempted, dmesg showed: "No valid video chain found."

### Potential Solution (malcolmlewis, July 26)

A moderator suggested the error indicates "missing firmware" and recommended placing firmware files in `/lib/firmware`, comparing it to isight firmware installation on MacBooks.

## Conclusion

The thread suggests these endoscopes require proprietary firmware unavailable on Linux systems, explaining why Android apps work but Linux tools don't -- the devices lack proper video chain initialization without manufacturer-specific firmware.

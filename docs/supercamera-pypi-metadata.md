# Supercamera PyPI Package Metadata

Source: https://pypi.org/project/supercamera/

**Package Name:** supercamera
**Version:** 0.1.0
**Author:** g
**License:** MIT

## Summary

Python driver enabling control of USB endoscopes utilizing the supercamera/useeplus protocol, including devices marketed as Oasis and Depstech models that lack standard UVC support.

## Key Details

**Home Page:** https://github.com/Revise-Robotics/supercamera-endoscope
**Issues Tracker:** https://github.com/Revise-Robotics/supercamera-endoscope/issues
**Python Requirement:** >=3.8

## Dependencies

**Core:**
- pyusb>=1.2.0

**Optional:**
- opencv: numpy, opencv-python
- validate: pillow
- all: numpy, opencv-python, pillow

## Classifiers

- Development Status: Alpha
- Intended Audience: Developers, Science/Research
- Operating System: macOS, POSIX/Linux
- Programming Language: Python 3
- Topics: Video capture, Scientific engineering

## Supported Devices

| USB ID | Device | Chip |
|--------|--------|------|
| 2ce3:3828 | supercamera (Geek szitman) | Common |
| 0329:2022 | supercamera (variant) | Common |

**Output:** 640x480 JPEG frames via USB bulk transfer

## Keywords

borescope, camera, endoscope, oasis, opencv, supercamera, usb, useeplus

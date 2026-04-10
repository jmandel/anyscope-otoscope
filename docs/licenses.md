# License Summary for Source Materials

## hbens/geek-szitman-supercamera (C++ PoC)
- **License**: CC0-1.0 (public domain)
- **SPDX**: `SPDX-License-Identifier: CC0-1.0`
- **Implication**: No restrictions. Can be freely used, modified, and
  incorporated into any project regardless of license.
- No LICENSE file in repo; license declared in source file header.

## MAkcanca/useeplus-linux-driver (kernel module)
- **License**: GPL-3.0
- **Implication**: Derivative works must also be GPL-3.0. Code from this
  repo CANNOT be used in a non-GPL project without rewriting.
- This repository snapshot intentionally omits that code from version control.

## supercamera (Python/PyPI)
- **License**: MIT
- **Author**: Revise Robotics
- **Implication**: Permissive. Can be used in any project with attribution.
- Source: https://github.com/Revise-Robotics/supercamera-endoscope

## SMSL-Project/ros1-fantronics-endoscope (ROS driver)
- **License**: Not specified in repo (no LICENSE file found)
- **Implication**: Treat as all-rights-reserved unless clarified.

## v4l2loopback (kernel module, runtime dependency)
- **License**: GPL-2.0+
- **Implication**: Runtime dependency only (loaded separately). No license
  contamination for a userspace tool that writes to /dev/videoN.

## Recommendation for new project
Use the **CC0 (C++) and MIT (Python)** codebases as primary references.
Avoid copying from the GPL kernel module directly — the protocol is
publicly documented and can be independently implemented.

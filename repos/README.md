# Reference Repositories

This directory contains local snapshots of upstream reference implementations
used during protocol analysis and bring-up.

They are intentionally committed as plain directories rather than git
submodules. The project is easier to clone, archive, and inspect when the
reference material is present in-tree and does not require extra network fetches
or `git submodule update --init`.

Current snapshots:

- `geek-szitman-supercamera/` — C++ proof of concept, CC0
- `supercamera-pypi/` — Python userspace driver, MIT
- `ros1-fantronics-endoscope/` — ROS1 wrapper

See `docs/licenses.md` before copying code from these directories into a new
project. The GPL kernel-driver reference is intentionally not vendored in this
git repository snapshot.

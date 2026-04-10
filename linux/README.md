# Linux Packaging And Runtime

This directory contains the desktop integration pieces for the Rust
`anyscoped` binary:

- `99-anyscope.rules` — grants USB access to the known device IDs and asks
  systemd to start `anyscoped.service` on hotplug
- `anyscope-v4l2loopback.conf` — configures `v4l2loopback` to create
  `/dev/video10` with the card label `AnyScope`
- `anyscoped.service` — loads `v4l2loopback` and streams the scope to the
  loopback node forever

## Arch Install

From the repository root:

```bash
makepkg -si
```

That installs:

- `/usr/bin/anyscoped`
- `/usr/lib/systemd/system/anyscoped.service`
- `/usr/lib/udev/rules.d/99-anyscope.rules`
- `/usr/lib/modprobe.d/anyscope-v4l2loopback.conf`

Remove later with:

```bash
sudo pacman -Rns anyscope
```

## Verification

After package install, replug the scope and check:

```bash
sudo systemctl status anyscoped.service --no-pager -l
sudo journalctl -u anyscoped.service -n 50 --no-pager
ls -l /dev/video10
v4l2-ctl --list-devices
```

You should see:

- `anyscoped.service` active and running
- log lines showing `streaming MJPEG to /dev/video10`
- `/dev/video10` present
- a V4L2 device named `AnyScope`

To view the feed:

```bash
ffplay -f video4linux2 -input_format mjpeg /dev/video10
```

## Notes

- The friendly name is the V4L2 card label `AnyScope`; the underlying device
  node is still `/dev/video10`.
- The package intentionally places the service, udev rule, and modprobe config
  under `/usr/lib/...` so pacman owns them cleanly.
- If you have older manual copies in `/usr/local/bin` or `/etc`, remove them so
  they do not override the packaged files.

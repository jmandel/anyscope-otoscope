# libusb 1.0 API Documentation Overview

Source: https://libusb.sourceforge.io/api-1.0/

## Overview

libusb is an open source library that allows you to communicate with USB devices from user space. The library supports cross-platform USB device access from user applications.

## Core Features

The library supports:
- All transfer types (control, bulk, interrupt, isochronous)
- Dual interface modes: synchronous (straightforward) and asynchronous (complex but powerful)
- Thread-safe operations
- Lightweight API design
- Backward compatibility via libusb-compat-0.1 translation layer
- Hotplug support on select platforms

## Key Documentation Areas

**Getting Started**: The Topics page provides categorized functionality links. Developers must choose between synchronous and asynchronous I/O approaches, with guidance available in dedicated documentation.

**Error Handling**: Functions return 0 for success or negative error codes for failures, correlating to LIBUSB_ERROR constants.

**Debug Logging**: The library uses stderr for output. Logging defaults to NONE but can be enabled via `libusb_set_option()`, `libusb_init_context()`, or the LIBUSB_DEBUG environment variable.

## Important Notes

Logging messages are unstructured and not intended for end-user display. Developers should interpret actual error codes returned by functions rather than parsing log output.

The library includes documented caveats and limitations detailed on a separate reference page.

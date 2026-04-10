use std::collections::VecDeque;
use std::fmt;
use std::thread;
use std::time::{Duration, Instant};

use anyscope_protocol::{Frame, FrameAssembler, KNOWN_USB_IDS, PacketParseError, parse_packet};
use rusb::{Context, Device, DeviceDescriptor, DeviceHandle, UsbContext};

const INTERFACE_IAP: u8 = 0;
const INTERFACE_VIDEO: u8 = 1;
const VIDEO_ALT_SETTING: u8 = 1;
const EP_VIDEO_OUT: u8 = 0x01;
const EP_VIDEO_IN: u8 = 0x81;
const EP_IAP_OUT: u8 = 0x02;
const EP_IAP_IN: u8 = 0x82;
const MAGIC_INIT: [u8; 6] = [0xff, 0x55, 0xff, 0x55, 0xee, 0x10];
const CONNECT_CMD: [u8; 5] = [0xbb, 0xaa, 0x05, 0x00, 0x00];
const DEFAULT_USB_TIMEOUT: Duration = Duration::from_millis(1_000);
const HEARTBEAT_DRAIN_TIMEOUT: Duration = Duration::from_millis(100);
const HEARTBEAT_DRAIN_LIMIT: usize = 30;
const READ_BUFFER_SIZE: usize = 64 * 1024;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeviceSelector {
    pub bus: Option<u8>,
    pub address: Option<u8>,
}

impl DeviceSelector {
    pub fn is_explicit(self) -> bool {
        self.bus.is_some() || self.address.is_some()
    }

    pub fn matches(self, bus: u8, address: u8) -> bool {
        match (self.bus, self.address) {
            (Some(expected_bus), Some(expected_address)) => {
                bus == expected_bus && address == expected_address
            }
            (None, None) => true,
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraInfo {
    pub bus_number: u8,
    pub address: u8,
    pub vendor_id: u16,
    pub product_id: u16,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub serial_number: Option<String>,
}

impl fmt::Display for CameraInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "bus {:03} device {:03} {:04x}:{:04x}",
            self.bus_number, self.address, self.vendor_id, self.product_id
        )?;

        if let Some(product) = &self.product {
            write!(f, " {product}")?;
        }

        if let Some(serial) = &self.serial_number {
            write!(f, " serial={serial}")?;
        }

        Ok(())
    }
}

#[derive(Debug)]
pub enum Error {
    Usb(rusb::Error),
    InvalidSelection,
    NoDeviceFound,
    MultipleDevicesFound(Vec<CameraInfo>),
    DeviceDisconnected,
    PermissionDenied {
        bus_number: u8,
        address: u8,
        node_path: String,
    },
    FrameTimeout(Duration),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usb(err) => write!(f, "{err}"),
            Self::InvalidSelection => {
                write!(f, "device selection requires both --bus and --address")
            }
            Self::NoDeviceFound => write!(f, "no supported AnyScope device found"),
            Self::MultipleDevicesFound(devices) => {
                writeln!(
                    f,
                    "multiple supported devices found; select one with --bus and --address:"
                )?;
                for device in devices {
                    writeln!(f, "  {device}")?;
                }
                Ok(())
            }
            Self::DeviceDisconnected => write!(f, "device disconnected"),
            Self::PermissionDenied {
                bus_number,
                address,
                node_path,
            } => write!(
                f,
                "access denied opening AnyScope on bus {:03} device {:03} ({}); install a udev rule or retry once with sudo",
                bus_number, address, node_path
            ),
            Self::FrameTimeout(timeout) => {
                write!(f, "timed out waiting {}ms for a frame", timeout.as_millis())
            }
        }
    }
}

impl std::error::Error for Error {}

impl From<rusb::Error> for Error {
    fn from(value: rusb::Error) -> Self {
        Self::Usb(value)
    }
}

pub fn list_devices() -> Result<Vec<CameraInfo>> {
    let context = Context::new()?;
    let devices = context.devices()?;
    let mut cameras = Vec::new();

    for device in devices.iter() {
        let descriptor = device.device_descriptor()?;
        if !is_supported_device(&descriptor) {
            continue;
        }

        cameras.push(camera_info(&device, &descriptor));
    }

    Ok(cameras)
}

pub struct AnyScopeCamera {
    handle: DeviceHandle<Context>,
    bus_number: u8,
    address: u8,
    assembler: FrameAssembler,
    pending_frames: VecDeque<Frame>,
    read_buffer: Vec<u8>,
    read_timeout: Duration,
}

impl AnyScopeCamera {
    pub fn open(selector: DeviceSelector) -> Result<Self> {
        if selector.bus.is_some() ^ selector.address.is_some() {
            return Err(Error::InvalidSelection);
        }

        let context = Context::new()?;
        let devices = context.devices()?;
        let mut matches = Vec::new();

        for device in devices.iter() {
            let descriptor = device.device_descriptor()?;
            if !is_supported_device(&descriptor) {
                continue;
            }

            if selector.matches(device.bus_number(), device.address()) {
                matches.push((device, descriptor));
            }
        }

        let (device, _descriptor) = match matches.len() {
            0 => return Err(Error::NoDeviceFound),
            1 => matches.remove(0),
            _ if selector.is_explicit() => return Err(Error::NoDeviceFound),
            _ => {
                let devices = matches
                    .iter()
                    .map(|(device, descriptor)| camera_info(device, descriptor))
                    .collect();
                return Err(Error::MultipleDevicesFound(devices));
            }
        };

        let bus_number = device.bus_number();
        let address = device.address();
        let mut handle = device
            .open()
            .map_err(|err| map_usb_error(err, bus_number, address))?;
        configure_device(&mut handle, bus_number, address)?;

        Ok(Self {
            handle,
            bus_number,
            address,
            assembler: FrameAssembler::new(),
            pending_frames: VecDeque::new(),
            read_buffer: vec![0; READ_BUFFER_SIZE],
            read_timeout: DEFAULT_USB_TIMEOUT,
        })
    }

    pub fn read_next_frame(&mut self, frame_timeout: Duration) -> Result<Frame> {
        if let Some(frame) = self.pending_frames.pop_front() {
            return Ok(frame);
        }

        let deadline = Instant::now() + frame_timeout;

        loop {
            if let Some(frame) = self.pending_frames.pop_front() {
                return Ok(frame);
            }

            let now = Instant::now();
            if now >= deadline {
                return Err(Error::FrameTimeout(frame_timeout));
            }

            let timeout = (deadline - now).min(self.read_timeout);
            match self
                .handle
                .read_bulk(EP_VIDEO_IN, &mut self.read_buffer, timeout)
            {
                Ok(bytes_read) => {
                    if bytes_read == 0 {
                        continue;
                    }

                    match parse_packet(&self.read_buffer[..bytes_read]) {
                        Ok(packet) => {
                            self.pending_frames
                                .extend(self.assembler.push_packet(packet));
                        }
                        Err(PacketParseError::TooShort { .. })
                        | Err(PacketParseError::BadMagic { .. })
                        | Err(PacketParseError::UnknownCameraId { .. })
                        | Err(PacketParseError::BadLength { .. }) => {}
                    }
                }
                Err(rusb::Error::Timeout) => continue,
                Err(err) => return Err(map_usb_error(err, self.bus_number, self.address)),
            }
        }
    }
}

impl Drop for AnyScopeCamera {
    fn drop(&mut self) {
        let _ = self.assembler.finish();
        let _ = self.handle.set_alternate_setting(INTERFACE_VIDEO, 0);
        let _ = self.handle.release_interface(INTERFACE_VIDEO);
        let _ = self.handle.release_interface(INTERFACE_IAP);
        let _ = self.handle.reset();
    }
}

fn configure_device(handle: &mut DeviceHandle<Context>, bus_number: u8, address: u8) -> Result<()> {
    for interface in [INTERFACE_IAP, INTERFACE_VIDEO] {
        detach_kernel_driver(handle, interface);
        handle
            .claim_interface(interface)
            .map_err(|err| map_usb_error(err, bus_number, address))?;
    }

    let mut heartbeat_buf = [0_u8; 512];
    for _ in 0..HEARTBEAT_DRAIN_LIMIT {
        match handle.read_bulk(EP_IAP_IN, &mut heartbeat_buf, HEARTBEAT_DRAIN_TIMEOUT) {
            Ok(_) => {}
            Err(rusb::Error::Timeout) => break,
            Err(_) => break,
        }
    }

    handle
        .set_alternate_setting(INTERFACE_VIDEO, VIDEO_ALT_SETTING)
        .map_err(|err| map_usb_error(err, bus_number, address))?;
    handle
        .clear_halt(EP_VIDEO_OUT)
        .map_err(|err| map_usb_error(err, bus_number, address))?;
    handle
        .write_bulk(EP_IAP_OUT, &MAGIC_INIT, DEFAULT_USB_TIMEOUT)
        .map_err(|err| map_usb_error(err, bus_number, address))?;
    handle
        .write_bulk(EP_VIDEO_OUT, &CONNECT_CMD, DEFAULT_USB_TIMEOUT)
        .map_err(|err| map_usb_error(err, bus_number, address))?;
    thread::sleep(Duration::from_millis(300));

    Ok(())
}

fn detach_kernel_driver(handle: &mut DeviceHandle<Context>, interface: u8) {
    match handle.kernel_driver_active(interface) {
        Ok(true) => {
            let _ = handle.detach_kernel_driver(interface);
        }
        Ok(false) | Err(_) => {}
    }
}

fn is_supported_device(descriptor: &DeviceDescriptor) -> bool {
    KNOWN_USB_IDS
        .iter()
        .any(|(vid, pid)| descriptor.vendor_id() == *vid && descriptor.product_id() == *pid)
}

fn camera_info(device: &Device<Context>, descriptor: &DeviceDescriptor) -> CameraInfo {
    let mut manufacturer = None;
    let mut product = None;
    let mut serial_number = None;

    if let Ok(handle) = device.open() {
        manufacturer = handle.read_manufacturer_string_ascii(descriptor).ok();
        product = handle.read_product_string_ascii(descriptor).ok();
        serial_number = handle.read_serial_number_string_ascii(descriptor).ok();
    }

    CameraInfo {
        bus_number: device.bus_number(),
        address: device.address(),
        vendor_id: descriptor.vendor_id(),
        product_id: descriptor.product_id(),
        manufacturer,
        product,
        serial_number,
    }
}

fn map_usb_error(err: rusb::Error, bus_number: u8, address: u8) -> Error {
    match err {
        rusb::Error::Access => Error::PermissionDenied {
            bus_number,
            address,
            node_path: usbfs_node_path(bus_number, address),
        },
        rusb::Error::NoDevice => Error::DeviceDisconnected,
        other => Error::Usb(other),
    }
}

fn usbfs_node_path(bus_number: u8, address: u8) -> String {
    format!("/dev/bus/usb/{bus_number:03}/{address:03}")
}

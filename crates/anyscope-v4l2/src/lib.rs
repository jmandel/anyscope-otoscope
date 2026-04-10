use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use v4l::capability::Flags as CapabilityFlags;
use v4l::device::Device;
use v4l::video::output::Parameters as OutputParameters;
use v4l::video::traits::Output;
use v4l::{Format, FourCC};

pub const DEFAULT_WIDTH: u32 = 640;
pub const DEFAULT_HEIGHT: u32 = 480;
pub const DEFAULT_FPS: u32 = 30;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone)]
pub struct LoopbackConfig {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
}

impl Default for LoopbackConfig {
    fn default() -> Self {
        Self {
            path: PathBuf::from("/dev/video10"),
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            fps: DEFAULT_FPS,
        }
    }
}

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    MissingVideoOutputCapability(CapabilityFlags),
    UnexpectedFormat {
        requested_width: u32,
        requested_height: u32,
        actual_width: u32,
        actual_height: u32,
    },
    UnexpectedFourCc(FourCC),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "{err}"),
            Self::MissingVideoOutputCapability(actual) => write!(
                f,
                "device is not a V4L2 video-output sink (capabilities: {actual})"
            ),
            Self::UnexpectedFormat {
                requested_width,
                requested_height,
                actual_width,
                actual_height,
            } => write!(
                f,
                "device did not keep requested size {}x{} (got {}x{})",
                requested_width, requested_height, actual_width, actual_height
            ),
            Self::UnexpectedFourCc(actual) => {
                write!(f, "device did not accept MJPG pixel format (got {actual})")
            }
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(value: io::Error) -> Self {
        Self::Io(value)
    }
}

pub struct MjpegLoopbackSink {
    device: Device,
    config: LoopbackConfig,
}

impl MjpegLoopbackSink {
    pub fn open<P: AsRef<Path>>(path: P, width: u32, height: u32, fps: u32) -> Result<Self> {
        let config = LoopbackConfig {
            path: path.as_ref().to_path_buf(),
            width,
            height,
            fps,
        };
        let device = Device::with_path(&config.path)?;
        configure_device(&device, &config)?;
        Ok(Self { device, config })
    }

    pub fn config(&self) -> &LoopbackConfig {
        &self.config
    }

    pub fn write_frame(&mut self, jpeg: &[u8]) -> Result<()> {
        let mut written = 0;
        while written < jpeg.len() {
            match io::Write::write(&mut self.device, &jpeg[written..]) {
                Ok(0) => {
                    return Err(Error::Io(io::Error::new(
                        io::ErrorKind::WriteZero,
                        "v4l2 sink accepted zero bytes",
                    )));
                }
                Ok(bytes) => written += bytes,
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(err) => return Err(Error::Io(err)),
            }
        }
        Ok(())
    }
}

fn configure_device(device: &Device, config: &LoopbackConfig) -> Result<()> {
    let caps = device.query_caps()?;
    if !caps.capabilities.contains(CapabilityFlags::VIDEO_OUTPUT) {
        return Err(Error::MissingVideoOutputCapability(caps.capabilities));
    }

    let requested = Format::new(config.width, config.height, FourCC::new(b"MJPG"));
    let actual = device.set_format(&requested)?;

    if actual.width != config.width || actual.height != config.height {
        return Err(Error::UnexpectedFormat {
            requested_width: config.width,
            requested_height: config.height,
            actual_width: actual.width,
            actual_height: actual.height,
        });
    }

    if actual.fourcc != FourCC::new(b"MJPG") {
        return Err(Error::UnexpectedFourCc(actual.fourcc));
    }

    let params = device.set_params(&OutputParameters::with_fps(config.fps))?;
    if params.interval.numerator == 0 || params.interval.denominator == 0 {
        return Ok(());
    }

    let current = device.format()?;
    if current.fourcc != FourCC::new(b"MJPG") {
        return Err(Error::UnexpectedFourCc(current.fourcc));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_uses_video10_and_mjpeg_size() {
        let config = LoopbackConfig::default();
        assert_eq!(config.path, PathBuf::from("/dev/video10"));
        assert_eq!(config.width, DEFAULT_WIDTH);
        assert_eq!(config.height, DEFAULT_HEIGHT);
        assert_eq!(config.fps, DEFAULT_FPS);
    }
}

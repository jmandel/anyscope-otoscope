use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyscope_usb::{AnyScopeCamera, DeviceSelector, Error as UsbError, list_devices};
use anyscope_v4l2::{DEFAULT_FPS, DEFAULT_HEIGHT, DEFAULT_WIDTH, MjpegLoopbackSink};

const DEFAULT_FRAME_COUNT: usize = 1;
const DEFAULT_SAVE_DIR: &str = "captures";
const DEFAULT_PREFIX: &str = "frame";
const DEFAULT_FRAME_TIMEOUT_MS: u64 = 5_000;
const STREAM_LOG_INTERVAL: usize = 30;

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    match parse_args(env::args().skip(1))? {
        Command::Help => {
            print_usage();
            Ok(())
        }
        Command::List => {
            let devices = list_devices().map_err(|err| err.to_string())?;
            if devices.is_empty() {
                println!("No supported AnyScope devices found.");
                return Ok(());
            }

            for device in devices {
                println!("{device}");
            }

            Ok(())
        }
        Command::Capture(options) => capture(options),
    }
}

fn capture(options: CaptureOptions) -> Result<(), String> {
    if options.save_dir.is_none() && options.video_device.is_none() {
        return Err("no output configured".to_string());
    }

    if let Some(save_dir) = &options.save_dir {
        fs::create_dir_all(save_dir).map_err(|err| err.to_string())?;
    }

    let mut camera = AnyScopeCamera::open(options.selector).map_err(|err| err.to_string())?;
    let mut loopback_sink = if let Some(path) = &options.video_device {
        let sink = MjpegLoopbackSink::open(path, options.width, options.height, options.fps)
            .map_err(|err| err.to_string())?;
        println!(
            "streaming MJPEG to {} at {}x{} {}fps",
            sink.config().path.display(),
            sink.config().width,
            sink.config().height,
            sink.config().fps
        );
        Some(sink)
    } else {
        None
    };

    let mut index = 0usize;
    while options.forever || index < options.frames {
        let frame = match camera.read_next_frame(Duration::from_millis(options.frame_timeout_ms)) {
            Ok(frame) => frame,
            Err(UsbError::DeviceDisconnected) if options.forever => {
                println!("device disconnected, stopping stream");
                break;
            }
            Err(err) => return Err(err.to_string()),
        };

        if let Some(save_dir) = &options.save_dir {
            let path = output_path(
                save_dir,
                &options.prefix,
                options.forever,
                options.frames,
                index,
            );
            fs::write(&path, &frame.jpeg).map_err(|err| err.to_string())?;
            println!(
                "saved {} (frame_id={} camera={} bytes={} button={})",
                path.display(),
                frame.frame_id,
                frame.camera_num,
                frame.jpeg.len(),
                frame.button_pressed
            );
        }

        if let Some(sink) = loopback_sink.as_mut() {
            sink.write_frame(&frame.jpeg)
                .map_err(|err| err.to_string())?;
            if !options.forever || index.is_multiple_of(STREAM_LOG_INTERVAL) {
                println!(
                    "streamed frame_id={} camera={} bytes={} button={}",
                    frame.frame_id,
                    frame.camera_num,
                    frame.jpeg.len(),
                    frame.button_pressed
                );
            }
        }

        index += 1;
    }

    Ok(())
}

fn output_path(
    save_dir: &Path,
    prefix: &str,
    forever: bool,
    frames: usize,
    index: usize,
) -> PathBuf {
    if !forever && frames == 1 {
        return save_dir.join(format!("{prefix}.jpg"));
    }

    save_dir.join(format!("{prefix}_{:03}.jpg", index + 1))
}

#[derive(Debug)]
enum Command {
    Help,
    List,
    Capture(CaptureOptions),
}

#[derive(Debug)]
struct CaptureOptions {
    selector: DeviceSelector,
    frames: usize,
    forever: bool,
    save_dir: Option<PathBuf>,
    prefix: String,
    frame_timeout_ms: u64,
    video_device: Option<PathBuf>,
    width: u32,
    height: u32,
    fps: u32,
}

fn parse_args<I>(args: I) -> Result<Command, String>
where
    I: IntoIterator<Item = String>,
{
    let mut list = false;
    let mut bus = None;
    let mut address = None;
    let mut frames = None;
    let mut forever = false;
    let mut save_dir = None;
    let mut prefix = DEFAULT_PREFIX.to_string();
    let mut frame_timeout_ms = DEFAULT_FRAME_TIMEOUT_MS;
    let mut video_device = None;
    let mut width = DEFAULT_WIDTH;
    let mut height = DEFAULT_HEIGHT;
    let mut fps = DEFAULT_FPS;

    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(Command::Help),
            "--list" => list = true,
            "--bus" => {
                bus = Some(parse_value::<u8>(args.next(), "--bus")?);
            }
            "--address" => {
                address = Some(parse_value::<u8>(args.next(), "--address")?);
            }
            "--frames" => {
                let value = parse_value::<usize>(args.next(), "--frames")?;
                if value == 0 {
                    return Err("--frames must be greater than zero".to_string());
                }
                frames = Some(value);
            }
            "--forever" => {
                forever = true;
            }
            "--output-dir" => {
                save_dir = Some(PathBuf::from(parse_string(args.next(), "--output-dir")?));
            }
            "--video-device" => {
                video_device = Some(PathBuf::from(parse_string(args.next(), "--video-device")?));
            }
            "--width" => {
                width = parse_value::<u32>(args.next(), "--width")?;
            }
            "--height" => {
                height = parse_value::<u32>(args.next(), "--height")?;
            }
            "--fps" => {
                fps = parse_value::<u32>(args.next(), "--fps")?;
                if fps == 0 {
                    return Err("--fps must be greater than zero".to_string());
                }
            }
            "--prefix" => {
                prefix = parse_string(args.next(), "--prefix")?;
            }
            "--frame-timeout-ms" => {
                frame_timeout_ms = parse_value::<u64>(args.next(), "--frame-timeout-ms")?;
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    if list {
        return Ok(Command::List);
    }

    if forever && frames.is_some() {
        return Err("use either --frames or --forever, not both".to_string());
    }

    if forever && video_device.is_none() && save_dir.is_none() {
        return Err("--forever requires --video-device and/or --output-dir".to_string());
    }

    if save_dir.is_none() && video_device.is_none() {
        save_dir = Some(PathBuf::from(DEFAULT_SAVE_DIR));
    }

    Ok(Command::Capture(CaptureOptions {
        selector: DeviceSelector { bus, address },
        frames: frames.unwrap_or(DEFAULT_FRAME_COUNT),
        forever,
        save_dir,
        prefix,
        frame_timeout_ms,
        video_device,
        width,
        height,
        fps,
    }))
}

fn parse_string(value: Option<String>, flag: &str) -> Result<String, String> {
    value.ok_or_else(|| format!("missing value for {flag}"))
}

fn parse_value<T>(value: Option<String>, flag: &str) -> Result<T, String>
where
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    let value = value.ok_or_else(|| format!("missing value for {flag}"))?;
    value
        .parse::<T>()
        .map_err(|err| format!("invalid value for {flag}: {err}"))
}

fn print_usage() {
    println!(
        "\
anyscoped - capture JPEG frames from AnyScope / supercamera USB endoscopes

Usage:
  anyscoped --list
  anyscoped [--bus N --address N] [--frames N | --forever] [--output-dir DIR] [--video-device /dev/videoN] [--width N --height N --fps N] [--prefix NAME] [--frame-timeout-ms N]

Options:
  --list                 List supported devices and exit
  --bus N                USB bus number to open
  --address N            USB device address to open
  --frames N             Number of frames to process (default: {DEFAULT_FRAME_COUNT})
  --forever              Run until interrupted
  --output-dir DIR       Directory to write captures into (default: {DEFAULT_SAVE_DIR} if no video sink is set)
  --video-device PATH    V4L2 output device to feed, e.g. /dev/video10
  --width N              Output width for V4L2 negotiation (default: {DEFAULT_WIDTH})
  --height N             Output height for V4L2 negotiation (default: {DEFAULT_HEIGHT})
  --fps N                Requested V4L2 output framerate (default: {DEFAULT_FPS})
  --prefix NAME          Output filename prefix (default: {DEFAULT_PREFIX})
  --frame-timeout-ms N   Time to wait for each frame (default: {DEFAULT_FRAME_TIMEOUT_MS})
  -h, --help             Show this help text
"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_save_dir_when_no_sink_is_selected() {
        let command = parse_args(Vec::<String>::new()).expect("parse should succeed");
        let Command::Capture(options) = command else {
            panic!("expected capture options");
        };

        assert_eq!(options.save_dir, Some(PathBuf::from(DEFAULT_SAVE_DIR)));
        assert!(options.video_device.is_none());
        assert!(!options.forever);
        assert_eq!(options.frames, DEFAULT_FRAME_COUNT);
    }

    #[test]
    fn parses_loopback_streaming_flags() {
        let command = parse_args(vec![
            "--video-device".to_string(),
            "/dev/video10".to_string(),
            "--forever".to_string(),
            "--fps".to_string(),
            "25".to_string(),
        ])
        .expect("parse should succeed");

        let Command::Capture(options) = command else {
            panic!("expected capture options");
        };

        assert_eq!(options.video_device, Some(PathBuf::from("/dev/video10")));
        assert!(options.forever);
        assert_eq!(options.fps, 25);
        assert!(options.save_dir.is_none());
    }
}

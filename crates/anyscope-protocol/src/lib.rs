use std::fmt;

pub const KNOWN_USB_IDS: &[(u16, u16)] = &[(0x2ce3, 0x3828), (0x0329, 0x2022)];
pub const USB_HEADER_LEN: usize = 5;
pub const CAMERA_HEADER_LEN: usize = 7;
pub const HEADER_LEN: usize = USB_HEADER_LEN + CAMERA_HEADER_LEN;
pub const JPEG_SOI: [u8; 2] = [0xff, 0xd8];
pub const JPEG_EOI: [u8; 2] = [0xff, 0xd9];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PacketHeader {
    pub camera_id: u8,
    pub payload_length: u16,
    pub frame_id: u8,
    pub camera_num: u8,
    pub has_g_sensor: bool,
    pub button_pressed: bool,
    pub raw_flags: u8,
    pub g_sensor: u32,
}

impl PacketHeader {
    pub fn reserved_flags(self) -> u8 {
        self.raw_flags >> 2
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Packet<'a> {
    pub header: PacketHeader,
    pub payload: &'a [u8],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub frame_id: u8,
    pub camera_num: u8,
    pub button_pressed: bool,
    pub jpeg: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PacketParseError {
    TooShort {
        actual: usize,
        minimum: usize,
    },
    BadMagic {
        actual: u16,
    },
    UnknownCameraId {
        actual: u8,
    },
    BadLength {
        declared_total: usize,
        actual: usize,
    },
}

impl fmt::Display for PacketParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort { actual, minimum } => {
                write!(
                    f,
                    "packet too short: got {actual} bytes, need at least {minimum}"
                )
            }
            Self::BadMagic { actual } => write!(f, "unexpected packet magic 0x{actual:04x}"),
            Self::UnknownCameraId { actual } => write!(f, "unexpected camera id {actual}"),
            Self::BadLength {
                declared_total,
                actual,
            } => write!(
                f,
                "declared packet length {declared_total} exceeds available bytes {actual}"
            ),
        }
    }
}

impl std::error::Error for PacketParseError {}

pub fn parse_packet(data: &[u8]) -> Result<Packet<'_>, PacketParseError> {
    if data.len() < HEADER_LEN {
        return Err(PacketParseError::TooShort {
            actual: data.len(),
            minimum: HEADER_LEN,
        });
    }

    let magic = u16::from_le_bytes([data[0], data[1]]);
    if magic != 0xbbaa {
        return Err(PacketParseError::BadMagic { actual: magic });
    }

    let camera_id = data[2];
    if camera_id != 7 && camera_id != 11 {
        return Err(PacketParseError::UnknownCameraId { actual: camera_id });
    }

    let payload_length = u16::from_le_bytes([data[3], data[4]]);
    let declared_total = USB_HEADER_LEN + usize::from(payload_length);
    if declared_total > data.len() {
        return Err(PacketParseError::BadLength {
            declared_total,
            actual: data.len(),
        });
    }

    let raw_flags = data[7];
    let frame_id = data[5];
    let camera_num = data[6];
    let g_sensor = u32::from_le_bytes([data[8], data[9], data[10], data[11]]);

    Ok(Packet {
        header: PacketHeader {
            camera_id,
            payload_length,
            frame_id,
            camera_num,
            has_g_sensor: raw_flags & 0b0000_0001 != 0,
            button_pressed: raw_flags & 0b0000_0010 != 0,
            raw_flags,
            g_sensor,
        },
        payload: &data[HEADER_LEN..declared_total],
    })
}

#[derive(Debug, Default)]
pub struct FrameAssembler {
    current: Option<CurrentFrame>,
    discard_next_valid_frame: bool,
}

#[derive(Debug)]
struct CurrentFrame {
    frame_id: u8,
    camera_num: u8,
    button_pressed: bool,
    buffer: Vec<u8>,
}

impl FrameAssembler {
    pub fn new() -> Self {
        Self {
            current: None,
            discard_next_valid_frame: true,
        }
    }

    pub fn push_packet(&mut self, packet: Packet<'_>) -> Vec<Frame> {
        let mut completed = Vec::new();

        if packet.header.camera_num >= 2 || packet.header.reserved_flags() != 0 {
            self.current = None;
            return completed;
        }

        if self
            .current
            .as_ref()
            .is_some_and(|current| current.frame_id != packet.header.frame_id)
        {
            if let Some(frame) = self.finish_current() {
                completed.push(frame);
            }
        }

        let start_new = match self.current.as_ref() {
            None => true,
            Some(current) => {
                current.frame_id != packet.header.frame_id
                    || current.camera_num != packet.header.camera_num
            }
        };

        if start_new {
            self.current = Some(CurrentFrame {
                frame_id: packet.header.frame_id,
                camera_num: packet.header.camera_num,
                button_pressed: packet.header.button_pressed,
                buffer: Vec::new(),
            });
        } else if let Some(current) = self.current.as_mut() {
            current.button_pressed |= packet.header.button_pressed;
        }

        if let Some(current) = self.current.as_mut() {
            append_payload(current, packet.payload);
            if let Some(end) = find_marker(&current.buffer, JPEG_EOI) {
                current.buffer.truncate(end + JPEG_EOI.len());
            }
        }

        if self
            .current
            .as_ref()
            .is_some_and(|current| looks_like_jpeg(&current.buffer))
        {
            if let Some(frame) = self.finish_current() {
                completed.push(frame);
            }
        }

        completed
    }

    pub fn finish(&mut self) -> Option<Frame> {
        self.finish_current()
    }

    fn finish_current(&mut self) -> Option<Frame> {
        let current = self.current.take()?;
        if !looks_like_jpeg(&current.buffer) {
            return None;
        }

        if self.discard_next_valid_frame {
            self.discard_next_valid_frame = false;
            return None;
        }

        Some(Frame {
            frame_id: current.frame_id,
            camera_num: current.camera_num,
            button_pressed: current.button_pressed,
            jpeg: current.buffer,
        })
    }
}

fn append_payload(current: &mut CurrentFrame, payload: &[u8]) {
    let payload = if current.buffer.is_empty() {
        match find_marker(payload, JPEG_SOI) {
            Some(start) => &payload[start..],
            None => return,
        }
    } else {
        payload
    };

    current.buffer.extend_from_slice(payload);
}

fn looks_like_jpeg(buf: &[u8]) -> bool {
    buf.len() >= 4
        && buf.starts_with(&JPEG_SOI)
        && buf.ends_with(&JPEG_EOI)
        && find_marker(buf, JPEG_EOI).is_some()
}

fn find_marker(buf: &[u8], marker: [u8; 2]) -> Option<usize> {
    buf.windows(marker.len())
        .position(|window| window == marker)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(frame_id: u8, camera_num: u8, flags: u8, payload: &[u8]) -> Vec<u8> {
        let packet_len = (CAMERA_HEADER_LEN + payload.len()) as u16;
        let mut out = Vec::with_capacity(USB_HEADER_LEN + usize::from(packet_len));
        out.extend_from_slice(&0xbbaau16.to_le_bytes());
        out.push(7);
        out.extend_from_slice(&packet_len.to_le_bytes());
        out.push(frame_id);
        out.push(camera_num);
        out.push(flags);
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(payload);
        out
    }

    #[test]
    fn parses_valid_packet() {
        let raw = packet(3, 1, 0b0000_0010, &[0xff, 0xd8, 0x00, 0xff, 0xd9]);
        let parsed = parse_packet(&raw).expect("packet should parse");
        assert_eq!(parsed.header.frame_id, 3);
        assert_eq!(parsed.header.camera_num, 1);
        assert!(parsed.header.button_pressed);
        assert_eq!(parsed.payload, &[0xff, 0xd8, 0x00, 0xff, 0xd9]);
    }

    #[test]
    fn rejects_bad_magic() {
        let mut raw = packet(1, 0, 0, &[0xff, 0xd8, 0xff, 0xd9]);
        raw[0] = 0;
        let err = parse_packet(&raw).expect_err("packet should be rejected");
        assert!(matches!(err, PacketParseError::BadMagic { .. }));
    }

    #[test]
    fn assembler_discards_first_valid_frame() {
        let mut assembler = FrameAssembler::new();
        let first_raw = packet(1, 0, 0, &[0xff, 0xd8, 0x01, 0xff, 0xd9]);
        let second_raw = packet(2, 0, 0, &[0xff, 0xd8, 0x02, 0xff, 0xd9]);
        let first = parse_packet(&first_raw).expect("first packet should parse");
        let second = parse_packet(&second_raw).expect("second packet should parse");

        assert!(assembler.push_packet(first).is_empty());
        let frames = assembler.push_packet(second);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].jpeg, vec![0xff, 0xd8, 0x02, 0xff, 0xd9]);
    }

    #[test]
    fn assembler_reassembles_multipacket_frame() {
        let mut assembler = FrameAssembler::new();
        let part1_raw = packet(1, 0, 0, &[0xff, 0xd8, 0x10, 0x11]);
        let part2_raw = packet(1, 0, 0, &[0x12, 0x13, 0xff, 0xd9]);
        let next_raw = packet(2, 0, 0, &[0xff, 0xd8, 0x22, 0xff, 0xd9]);
        let part1 = parse_packet(&part1_raw).expect("first packet should parse");
        let part2 = parse_packet(&part2_raw).expect("second packet should parse");
        let next = parse_packet(&next_raw).expect("third packet should parse");

        assert!(assembler.push_packet(part1).is_empty());
        assert!(assembler.push_packet(part2).is_empty());
        let frames = assembler.push_packet(next);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].jpeg, vec![0xff, 0xd8, 0x22, 0xff, 0xd9]);
    }

    #[test]
    fn assembler_ignores_leading_garbage_before_soi() {
        let mut assembler = FrameAssembler::new();
        let discarded_raw = packet(1, 0, 0, &[0x01, 0x02, 0xff, 0xd8, 0x03, 0xff, 0xd9]);
        let emitted_raw = packet(2, 0, 0, &[0x09, 0xff, 0xd8, 0x04, 0xff, 0xd9]);
        let discarded = parse_packet(&discarded_raw).expect("packet should parse");
        let emitted = parse_packet(&emitted_raw).expect("packet should parse");

        assert!(assembler.push_packet(discarded).is_empty());
        let frames = assembler.push_packet(emitted);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].jpeg, vec![0xff, 0xd8, 0x04, 0xff, 0xd9]);
    }
}

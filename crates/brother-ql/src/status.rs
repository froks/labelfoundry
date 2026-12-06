//! Parsing of the 32-byte status reply.

use serde::Serialize;

use crate::media::{self, Media};

pub const STATUS_LEN: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusType {
    Reply,
    PrintingCompleted,
    Error,
    TurnedOff,
    Notification,
    PhaseChange,
    Unknown(u8),
}

impl From<u8> for StatusType {
    fn from(b: u8) -> Self {
        match b {
            0x00 => Self::Reply,
            0x01 => Self::PrintingCompleted,
            0x02 => Self::Error,
            0x04 => Self::TurnedOff,
            0x05 => Self::Notification,
            0x06 => Self::PhaseChange,
            o => Self::Unknown(o),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    /// Model code byte ('G' for QL-600).
    pub model_code: char,
    pub errors: Vec<&'static str>,
    pub media_width_mm: u8,
    pub media_length_mm: u8,
    pub media_type: u8,
    pub status_type: StatusType,
    /// true while the printer is in the "printing" phase.
    pub printing: bool,
    pub cooling: Option<bool>,
    /// The loaded media, if recognised.
    pub media: Option<&'static Media>,
}

const ERR1: [(u8, &str); 6] = [
    (0x01, "No media"),
    (0x02, "End of media"),
    (0x04, "Cutter jam"),
    (0x10, "Printer in use"),
    (0x20, "Printer turned off"),
    (0x80, "Fan motor error"),
];

const ERR2: [(u8, &str); 7] = [
    (0x01, "Wrong media loaded for this label"),
    (0x02, "Expansion buffer full"),
    (0x04, "Communication error"),
    (0x08, "Communication buffer full"),
    (0x10, "Cover open"),
    (0x40, "Media cannot be fed (end of roll?)"),
    (0x80, "System error"),
];

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("status reply has {0} bytes, expected 32")]
    Length(usize),
    #[error("not a status reply (header {0:02x} {1:02x})")]
    Header(u8, u8),
}

impl Status {
    pub fn parse(b: &[u8]) -> Result<Self, ParseError> {
        if b.len() != STATUS_LEN {
            return Err(ParseError::Length(b.len()));
        }
        if b[0] != 0x80 || b[1] != 0x20 {
            return Err(ParseError::Header(b[0], b[1]));
        }
        let mut errors = Vec::new();
        for (mask, msg) in ERR1 {
            if b[8] & mask != 0 {
                errors.push(msg);
            }
        }
        for (mask, msg) in ERR2 {
            if b[9] & mask != 0 {
                errors.push(msg);
            }
        }
        let cooling = match b[22] {
            0x03 => Some(true),
            0x04 => Some(false),
            _ => None,
        };
        Ok(Status {
            model_code: b[4] as char,
            errors,
            media_width_mm: b[10],
            media_length_mm: b[17],
            media_type: b[11],
            status_type: StatusType::from(b[18]),
            printing: b[19] == 0x01,
            cooling,
            media: media::from_status(b[10], b[17], b[11]),
        })
    }

    pub fn has_error(&self) -> bool {
        !self.errors.is_empty() || self.status_type == StatusType::Error
    }

    pub fn model_name(&self) -> &'static str {
        match self.model_code {
            'G' => "QL-600",
            '5' => "QL-700",
            '6' => "QL-710W",
            '7' => "QL-720NW",
            _ => "Brother QL",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(width: u8, length: u8, ty: u8) -> [u8; 32] {
        let mut b = [0u8; 32];
        b[0] = 0x80;
        b[1] = 0x20;
        b[2] = b'B';
        b[3] = b'4';
        b[4] = b'G';
        b[5] = b'0';
        b[6] = b'0';
        b[10] = width;
        b[11] = ty;
        b[14] = 0x3F;
        b[17] = length;
        b
    }

    #[test]
    fn parses_die_cut_reply() {
        let s = Status::parse(&reply(62, 29, 0x4B)).unwrap();
        assert_eq!(s.model_name(), "QL-600");
        assert_eq!(s.status_type, StatusType::Reply);
        assert!(!s.has_error());
        assert_eq!(s.media.unwrap().id, "62x29");
    }

    #[test]
    fn parses_errors() {
        let mut b = reply(0, 0, 0);
        b[8] = 0x01;
        b[9] = 0x10;
        b[18] = 0x02;
        let s = Status::parse(&b).unwrap();
        assert!(s.has_error());
        assert_eq!(s.errors, vec!["No media", "Cover open"]);
        assert!(s.media.is_none());
    }

    #[test]
    fn rejects_garbage() {
        assert!(Status::parse(&[0u8; 32]).is_err());
        assert!(Status::parse(&[0u8; 5]).is_err());
    }
}

//! Map codec (plan §3.1, milestone M8): JS `Track.js` `encodeCells`/`decodeCells` parity plus
//! serde JSON helpers.
//!
//! Wire format (JS `Track.js:325-373`): each cell is three bytes — `grid_x + 128`,
//! `grid_z + 128`, `(type_index << 2) | orient_index` — base64url-encoded without padding.
//! Type order is straight/corner/bump/finish (index 0..3); orientation indexes follow
//! `ORIENT_TO_GODOT = [0, 16, 10, 22]` (0° / 90° / 180° / 270°). Decoding is strict: invalid
//! characters, impossible base64url lengths, byte lengths that are not a multiple of three and
//! out-of-range coordinates are rejected instead of silently truncated.

use std::fmt;

use crate::track::cells::{TrackCell, TrackCellKind, TrackOrient};

/// JS coordinate byte offset (`bytes[ i ] = gx + 128`): grid coordinates live in `-128..=127`.
pub const COORD_OFFSET: i32 = 128;

/// Base64url alphabet: `A-Z a-z 0-9 - _` (RFC 4648 §5, unpadded).
const BASE64URL_ALPHABET: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Axis named by [`CodecError::CoordinateOutOfRange`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    X,
    Z,
}

impl Axis {
    fn name(self) -> &'static str {
        match self {
            Self::X => "x",
            Self::Z => "z",
        }
    }
}

/// Map codec failure (encode or decode).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodecError {
    /// A character outside the unpadded base64url alphabet (including `=` padding).
    InvalidBase64Char(char),
    /// A base64url string whose length cannot represent any byte sequence (length % 4 == 1).
    InvalidBase64Length(usize),
    /// Decoded bytes are not a whole number of cells (length % 3 != 0).
    InvalidByteLength(usize),
    /// A grid coordinate does not fit the single offset byte (`value + 128` outside `0..=255`).
    CoordinateOutOfRange { axis: Axis, value: i32 },
    /// serde JSON serialization or deserialization failed.
    Json(String),
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidBase64Char(character) => {
                write!(f, "invalid base64url character {character:?}")
            }
            Self::InvalidBase64Length(length) => {
                write!(f, "invalid base64url length {length}")
            }
            Self::InvalidByteLength(length) => {
                write!(f, "decoded map byte length {length} is not a multiple of 3")
            }
            Self::CoordinateOutOfRange { axis, value } => {
                write!(
                    f,
                    "coordinate {value} on the {} axis is outside -128..=127",
                    axis.name()
                )
            }
            Self::Json(message) => write!(f, "invalid map JSON: {message}"),
        }
    }
}

impl std::error::Error for CodecError {}

fn kind_index(kind: TrackCellKind) -> u8 {
    match kind {
        TrackCellKind::Straight => 0,
        TrackCellKind::Corner => 1,
        TrackCellKind::Bump => 2,
        TrackCellKind::Finish => 3,
    }
}

fn kind_from_index(index: u8) -> TrackCellKind {
    match index & 0x03 {
        0 => TrackCellKind::Straight,
        1 => TrackCellKind::Corner,
        2 => TrackCellKind::Bump,
        _ => TrackCellKind::Finish,
    }
}

fn orient_index(orient: TrackOrient) -> u8 {
    match orient {
        TrackOrient::Deg0 => 0,
        TrackOrient::Deg90 => 1,
        TrackOrient::Deg180 => 2,
        TrackOrient::Deg270 => 3,
    }
}

fn orient_from_index(index: u8) -> TrackOrient {
    match index & 0x03 {
        0 => TrackOrient::Deg0,
        1 => TrackOrient::Deg90,
        2 => TrackOrient::Deg180,
        _ => TrackOrient::Deg270,
    }
}

fn offset_coordinate(value: i32, axis: Axis) -> Result<u8, CodecError> {
    let shifted = value + COORD_OFFSET;
    if (0..=255).contains(&shifted) {
        Ok(shifted as u8)
    } else {
        Err(CodecError::CoordinateOutOfRange { axis, value })
    }
}

/// Encodes a layout into the JS-compatible base64url map string.
pub fn encode_cells(cells: &[TrackCell]) -> Result<String, CodecError> {
    let mut bytes = Vec::with_capacity(cells.len() * 3);
    for cell in cells {
        let gx = offset_coordinate(cell.grid_x, Axis::X)?;
        let gz = offset_coordinate(cell.grid_z, Axis::Z)?;
        let packed = (kind_index(cell.kind) << 2) | orient_index(cell.orient);
        bytes.extend_from_slice(&[gx, gz, packed]);
    }
    Ok(base64url_encode(&bytes))
}

/// Decodes a JS-compatible base64url map string into cells; rejects malformed input.
pub fn decode_cells(encoded: &str) -> Result<Vec<TrackCell>, CodecError> {
    let bytes = base64url_decode(encoded)?;
    if bytes.len() % 3 != 0 {
        return Err(CodecError::InvalidByteLength(bytes.len()));
    }
    let mut cells = Vec::with_capacity(bytes.len() / 3);
    let (chunks, remainder) = bytes.as_chunks::<3>();
    debug_assert!(remainder.is_empty(), "byte length was checked above");
    for chunk in chunks {
        let grid_x = i32::from(chunk[0]) - COORD_OFFSET;
        let grid_z = i32::from(chunk[1]) - COORD_OFFSET;
        let packed = chunk[2];
        cells.push(TrackCell::new(
            grid_x,
            grid_z,
            kind_from_index((packed >> 2) & 0x03),
            orient_from_index(packed & 0x03),
        ));
    }
    Ok(cells)
}

/// Serializes a layout as serde JSON (`TrackCell` array).
pub fn encode_cells_json(cells: &[TrackCell]) -> Result<String, CodecError> {
    serde_json::to_string(cells).map_err(|error| CodecError::Json(error.to_string()))
}

/// Deserializes a layout from the serde JSON form.
pub fn decode_cells_json(json: &str) -> Result<Vec<TrackCell>, CodecError> {
    serde_json::from_str(json).map_err(|error| CodecError::Json(error.to_string()))
}

fn base64url_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let packed = (b0 << 16) | (b1 << 8) | b2;
        out.push(BASE64URL_ALPHABET[((packed >> 18) & 63) as usize] as char);
        out.push(BASE64URL_ALPHABET[((packed >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(BASE64URL_ALPHABET[((packed >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(BASE64URL_ALPHABET[(packed & 63) as usize] as char);
        }
    }
    out
}

fn base64url_value(character: char) -> Option<u8> {
    match character {
        'A'..='Z' => Some(character as u8 - b'A'),
        'a'..='z' => Some(character as u8 - b'a' + 26),
        '0'..='9' => Some(character as u8 - b'0' + 52),
        '-' => Some(62),
        '_' => Some(63),
        _ => None,
    }
}

fn base64url_decode(encoded: &str) -> Result<Vec<u8>, CodecError> {
    let characters: Vec<char> = encoded.chars().collect();
    if characters.len() % 4 == 1 {
        return Err(CodecError::InvalidBase64Length(characters.len()));
    }
    let mut values = Vec::with_capacity(characters.len());
    for character in characters {
        match base64url_value(character) {
            Some(value) => values.push(value),
            None => return Err(CodecError::InvalidBase64Char(character)),
        }
    }

    let mut bytes = Vec::with_capacity(values.len() / 4 * 3 + 2);
    let mut index = 0;
    while index + 4 <= values.len() {
        let [v0, v1, v2, v3] = [
            values[index],
            values[index + 1],
            values[index + 2],
            values[index + 3],
        ];
        bytes.push((v0 << 2) | (v1 >> 4));
        bytes.push((v1 << 4) | (v2 >> 2));
        bytes.push((v2 << 6) | v3);
        index += 4;
    }
    match values.len() - index {
        0 => {}
        2 => {
            let (v0, v1) = (values[index], values[index + 1]);
            bytes.push((v0 << 2) | (v1 >> 4));
        }
        3 => {
            let (v0, v1, v2) = (values[index], values[index + 1], values[index + 2]);
            bytes.push((v0 << 2) | (v1 >> 4));
            bytes.push((v1 << 4) | (v2 >> 2));
        }
        // Length % 4 == 1 was rejected above; 4-value groups were consumed by the loop.
        _ => unreachable!("base64url length modulo 4 is never 1 here"),
    }
    Ok(bytes)
}

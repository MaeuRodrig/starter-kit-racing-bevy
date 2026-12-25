//! Map codec tests for plan milestone M8 (S1, S3, S5).
//!
//! The JS reference (`origin/kit-Racing-js/js/Track.js:325-373,432-451`) packs each cell as three
//! bytes (gx + 128, gz + 128, `(type_index << 2) | orient_index`) and base64url-encodes them
//! without padding. The port keeps that wire format and adds serde JSON helpers.

use starter_kit_racing::track::cells::{TRACK_CELLS, TrackCell, TrackCellKind, TrackOrient};
use starter_kit_racing::track::codec::{
    CodecError, decode_cells, decode_cells_json, encode_cells, encode_cells_json,
};

/// JS `encodeCells(TRACK_CELLS)` computed with the reference tables in `Track.js`: type order
/// straight/corner/bump/finish (index 0..3), orient codes `[0, 16, 10, 22]`, base64url unpadded.
const JS_GOLDEN_TRACK_CELLS: &str =
    "fX0Ffn0Df30DgH0EfX4AgH4AfX8Gfn8EgH8AfoACgIAMfoECgIEAfoIGf4IBgIIH";

fn bump_cell() -> TrackCell {
    TrackCell::new(-1, 127, TrackCellKind::Bump, TrackOrient::Deg270)
}

#[test]
fn default_layout_encodes_to_the_js_golden_string() {
    let encoded = encode_cells(&TRACK_CELLS).expect("the default layout fits the byte format");
    assert_eq!(
        encoded, JS_GOLDEN_TRACK_CELLS,
        "the default TRACK_CELLS map matches the JS encodeCells bytes"
    );
}

#[test]
fn default_layout_round_trips_through_the_wire_format() {
    let decoded = decode_cells(JS_GOLDEN_TRACK_CELLS).expect("the JS golden string decodes");
    assert_eq!(
        decoded,
        TRACK_CELLS.to_vec(),
        "decoded map equals the default TRACK_CELLS layout"
    );
    let reencoded = encode_cells(&decoded).expect("decoded cells re-encode");
    assert_eq!(
        reencoded, JS_GOLDEN_TRACK_CELLS,
        "decode then encode reproduces the encoded map"
    );
}

#[test]
fn single_cell_with_bump_and_negative_plus_max_coordinates_round_trips() {
    // (-1, 127, track-bump, 270°) packs to bytes [127, 255, (2 << 2) | 3] = [127, 255, 11].
    let cells = [bump_cell()];
    let encoded = encode_cells(&cells).expect("cyclic bump cell encodes");
    assert_eq!(
        encoded, "f_8L",
        "one cell packs as three bytes and base64url without padding"
    );
    assert_eq!(
        decode_cells(&encoded).expect("f_8L decodes"),
        cells,
        "bump kind and 270-degree orient survive the round trip"
    );
}

#[test]
fn custom_layout_round_trips_both_encode_then_decode_orders() {
    let cells = [
        TrackCell::new(127, -128, TrackCellKind::Straight, TrackOrient::Deg180),
        TrackCell::new(-1, 127, TrackCellKind::Bump, TrackOrient::Deg270),
        TrackCell::new(0, 0, TrackCellKind::Corner, TrackOrient::Deg90),
        TrackCell::new(-128, 0, TrackCellKind::Straight, TrackOrient::Deg0),
        TrackCell::new(5, -7, TrackCellKind::Finish, TrackOrient::Deg0),
    ];
    let encoded = encode_cells(&cells).expect("custom layout encodes");
    let decoded = decode_cells(&encoded).expect("custom layout decodes");
    assert_eq!(decoded, cells, "decoded map == encoded map source cells");
    assert_eq!(
        encode_cells(&decoded).expect("re-encode decoded custom cells"),
        encoded,
        "encode(decode(encode)) == encode"
    );
}

#[test]
fn empty_layout_round_trips() {
    let encoded = encode_cells(&[]).expect("empty layout encodes");
    assert_eq!(encoded, "", "no cells produce an empty map string");
    assert_eq!(
        decode_cells(&encoded).expect("empty map decodes"),
        Vec::<TrackCell>::new(),
        "the empty map decodes to zero cells"
    );
}

#[test]
fn encode_rejects_coordinates_outside_the_byte_offset_range() {
    for cell in [
        TrackCell::new(128, 0, TrackCellKind::Straight, TrackOrient::Deg0),
        TrackCell::new(-129, 0, TrackCellKind::Straight, TrackOrient::Deg0),
        TrackCell::new(0, 128, TrackCellKind::Straight, TrackOrient::Deg0),
        TrackCell::new(0, -129, TrackCellKind::Straight, TrackOrient::Deg0),
    ] {
        let error = encode_cells(&[cell]).expect_err("coordinate + 128 must fit one byte");
        assert!(
            matches!(error, CodecError::CoordinateOutOfRange { .. }),
            "expected CoordinateOutOfRange for {cell:?}, got {error:?}"
        );
    }
    // The boundary values stay encodable.
    let boundary = [
        TrackCell::new(-128, 127, TrackCellKind::Straight, TrackOrient::Deg90),
        TrackCell::new(127, -128, TrackCellKind::Corner, TrackOrient::Deg270),
    ];
    let encoded = encode_cells(&boundary).expect("-128..=127 encode via the 128 byte offset");
    assert_eq!(
        decode_cells(&encoded).expect("boundary cells decode"),
        boundary,
        "the coordinate byte boundaries round trip"
    );
}

#[test]
fn decode_rejects_invalid_encoded_input() {
    let error = decode_cells("A!").expect_err("'!' is not a base64url character");
    assert!(
        matches!(error, CodecError::InvalidBase64Char('!')),
        "expected InvalidBase64Char, got {error:?}"
    );

    let error = decode_cells("A").expect_err("one base64url character is an impossible length");
    assert!(
        matches!(error, CodecError::InvalidBase64Length(1)),
        "expected InvalidBase64Length, got {error:?}"
    );

    let error = decode_cells("AAAAAA").expect_err("six characters decode to four bytes");
    assert!(
        matches!(error, CodecError::InvalidByteLength(4)),
        "expected InvalidByteLength, got {error:?}"
    );

    let error =
        decode_cells("====").expect_err("padded characters are not part of the wire format");
    assert!(
        matches!(error, CodecError::InvalidBase64Char('=')),
        "expected InvalidBase64Char for padding, got {error:?}"
    );
}

#[test]
fn serde_json_round_trips_default_and_custom_layouts() {
    let json = encode_cells_json(&TRACK_CELLS).expect("the default layout serializes as JSON");
    assert!(
        json.contains("\"kind\":\"Finish\"") && json.contains("\"orient\":\"Deg0\""),
        "serde derives keep readable cell kind and orientation names: {json}"
    );
    assert!(
        json.contains("\"grid_x\":0") && json.contains("\"grid_z\":0"),
        "serde derives keep the grid fields: {json}"
    );
    let decoded = decode_cells_json(&json).expect("the default JSON layout decodes");
    assert_eq!(
        decoded,
        TRACK_CELLS.to_vec(),
        "serde JSON decode == encoded TRACK_CELLS"
    );

    let custom = [
        bump_cell(),
        TrackCell::new(-2, 2, TrackCellKind::Corner, TrackOrient::Deg180),
    ];
    let custom_json = encode_cells_json(&custom).expect("custom layout serializes");
    assert_eq!(
        decode_cells_json(&custom_json).expect("custom layout decodes"),
        custom,
        "custom layout round trips through serde JSON"
    );

    let error = decode_cells_json("not json").expect_err("garbage JSON is rejected");
    assert!(
        matches!(error, CodecError::Json(_)),
        "expected CodecError::Json, got {error:?}"
    );
}

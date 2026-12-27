//! Schema-driven bit codec for Tianzheng custom DWG objects.

pub mod bits;
pub mod cond;
pub mod engine;
pub mod value;

pub use engine::{
    decode, decode_value_string, decode_with_text, encode_fields, encode_text_stream,
    encode_value_string, roundtrip, roundtrip_with_text, CodecError, DecodeOptions, Decoded,
    DecodedField, Encoded, RoundtripReport, TextStream,
};
pub use value::{HandleRef, Value};

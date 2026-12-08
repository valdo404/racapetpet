//! draw.io's compressed `<diagram>` payload:
//! `base64(deflate_raw(encodeURIComponent(xml)))`.

use std::io::{Read, Write};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

use crate::Error;

/// Characters JavaScript's `encodeURIComponent` escapes: everything but `A-Z a-z 0-9 - _ . ! ~ * ' ( )`.
pub(crate) const URI_COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

/// Compresses an `mxGraphModel` document the way draw.io does.
///
/// # Errors
///
/// Only if the in-memory deflate stream fails, which should not happen.
pub fn compress(xml: &str) -> Result<String, Error> {
    let uri = utf8_percent_encode(xml, URI_COMPONENT).to_string();
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(uri.as_bytes())?;
    Ok(STANDARD.encode(encoder.finish()?))
}

/// Reverses [`compress`]; accepts any payload draw.io writes.
///
/// # Errors
///
/// When the payload is not base64, not a raw deflate stream, or not UTF-8.
pub fn decompress(payload: &str) -> Result<String, Error> {
    let compressed = STANDARD
        .decode(payload.trim())
        .map_err(|e| Error::Payload(e.to_string()))?;
    let mut encoded = String::new();
    DeflateDecoder::new(compressed.as_slice())
        .read_to_string(&mut encoded)
        .map_err(|e| Error::Payload(e.to_string()))?;
    percent_decode_str(&encoded)
        .decode_utf8()
        .map(std::borrow::Cow::into_owned)
        .map_err(|e| Error::Payload(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_unicode_and_markup() {
        let xml = r#"<mxGraphModel><root><mxCell id="0" value="Été &amp; 日本 (ok)!"/></root></mxGraphModel>"#;
        assert_eq!(decompress(&compress(xml).unwrap()).unwrap(), xml);
    }

    #[test]
    fn encodes_like_encode_uri_component() {
        let encoded = utf8_percent_encode("a b-_.!~*'()<é", URI_COMPONENT).to_string();
        assert_eq!(encoded, "a%20b-_.!~*'()%3C%C3%A9");
    }

    #[test]
    fn rejects_invalid_payloads() {
        assert!(decompress("not base64 !").is_err());
        assert!(decompress(&STANDARD.encode(b"not deflate")).is_err());
    }
}

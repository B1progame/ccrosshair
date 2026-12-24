//! Crosshairs as a short text code that can be pasted into a chat.

use crate::style::Style;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};

const PREFIX: &str = "CCX1.";

pub fn encode(style: &Style) -> String {
    let mut bare = style.clone();
    bare.style_id.clear();
    let json = serde_json::to_vec(&bare).unwrap_or_default();
    format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(json))
}

pub fn decode(code: &str) -> Option<Style> {
    let body = code.trim().strip_prefix(PREFIX)?;
    if body.len() > 100_000 {
        return None;
    }
    let style: Style = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(body).ok()?).ok()?;
    Some(style.clamped())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_round_trips_and_junk_is_refused() {
        for d in crate::builtin_catalog().iter().take(120) {
            let back = decode(&encode(&d.style)).expect(d.id());
            assert_eq!(back.custom_filled_cells, d.style.custom_filled_cells);
            assert_eq!(back.shape, d.style.shape);
        }
        assert!(decode("CCX1.@@@").is_none());
        assert!(decode("hello").is_none());
    }
}

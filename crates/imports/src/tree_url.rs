//! Passive Skill Tree URL (version 7) encode/decode, per the GGG developer
//! docs ("Extra Definitions → Passive Skill Tree URLs"; v7 introduced with
//! Return of the Ancients 0.5.0 and used by the PoE2 website).
//!
//! Binary layout (big-endian — the docs give the layout and the official
//! example fixes endianness: its version bytes `00 00 00 07` are 7 only in
//! big-endian; the full example then parses with exact byte consumption):
//!
//! ```text
//! uint32  version (always 7)
//! uint8   class
//! uint8   ascendancy
//! uint16  count of data (n)
//! data[n]: uint16  node hash
//!          uint16  flags
//!          ?uint8  weapon set          (if flags & 0b00000001)
//!          ?uint16 skill override hash (if flags & 0b00000010)
//! ```
//!
//! Encoded as base64url (RFC4648 §5) with padding, matching the docs' PoE2
//! example. Class/ascendancy BYTE values are GGG-internal and enumerated
//! nowhere in the docs or the seed — `encode_v7` takes them as caller-verified
//! bytes (never guessed from names); `decode_v7` returns them raw. Node
//! hashes fit uint16 across all pinned data (seed max 65,523; verified
//! 2026-12-24 against tree-graph.sqlite).

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE;
use std::fmt;

/// The only supported URL version (docs: "version (always 7)").
pub const VERSION: u32 = 7;
/// flags bit 0: a uint8 weapon set follows the flags.
pub const FLAG_WEAPON_SET: u16 = 0b0000_0001;
/// flags bit 1: a uint16 skill override hash follows.
pub const FLAG_SKILL_OVERRIDE: u16 = 0b0000_0010;

/// One v7 tree-URL node entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeUrlNode {
    pub hash: u16,
    pub flags: u16,
    /// Present iff `flags & FLAG_WEAPON_SET != 0`.
    pub weapon_set: Option<u8>,
    /// Present iff `flags & FLAG_SKILL_OVERRIDE != 0`.
    pub skill_override_hash: Option<u16>,
}

/// A decoded v7 tree URL (class/ascendancy bytes are raw GGG-internal values).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeUrlV7 {
    pub class: u8,
    pub ascendancy: u8,
    pub nodes: Vec<TreeUrlNode>,
}

/// Fail-closed parse/encode error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeUrlError {
    pub reason: String,
}

impl TreeUrlError {
    fn new(reason: impl Into<String>) -> Self {
        Self {
            reason: reason.into(),
        }
    }
}

impl fmt::Display for TreeUrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.reason)
    }
}

impl std::error::Error for TreeUrlError {}

/// Encode a v7 tree URL. `class`/`ascendancy` are caller-verified GGG-internal
/// byte values (the docs enumerate none — never pass a name-derived guess).
/// Fail-closed: flag/field inconsistencies and out-of-range weapon sets
/// (0-2 inclusive, per the same field's Build Planner spec) are errors.
pub fn encode_v7(class: u8, ascendancy: u8, nodes: &[TreeUrlNode]) -> Result<String, TreeUrlError> {
    let mut bytes = Vec::with_capacity(8 + nodes.len() * 6);
    bytes.extend_from_slice(&VERSION.to_be_bytes());
    bytes.push(class);
    bytes.push(ascendancy);
    let count = u16::try_from(nodes.len()).map_err(|_| {
        TreeUrlError::new(format!(
            "too many nodes for a uint16 count: {}",
            nodes.len()
        ))
    })?;
    bytes.extend_from_slice(&count.to_be_bytes());
    for (i, n) in nodes.iter().enumerate() {
        let want_ws = n.flags & FLAG_WEAPON_SET != 0;
        let want_ov = n.flags & FLAG_SKILL_OVERRIDE != 0;
        match (want_ws, n.weapon_set) {
            (true, Some(ws)) if ws <= 2 => {}
            (true, Some(ws)) => {
                return Err(TreeUrlError::new(format!(
                    "node {i}: weapon_set {ws} out of range (0-2 inclusive)"
                )));
            }
            (true, None) => {
                return Err(TreeUrlError::new(format!(
                    "node {i}: FLAG_WEAPON_SET set but weapon_set missing"
                )));
            }
            (false, Some(ws)) => {
                return Err(TreeUrlError::new(format!(
                    "node {i}: weapon_set {ws} present without FLAG_WEAPON_SET"
                )));
            }
            (false, None) => {}
        }
        match (want_ov, n.skill_override_hash) {
            (true, Some(_)) => {}
            (true, None) => {
                return Err(TreeUrlError::new(format!(
                    "node {i}: FLAG_SKILL_OVERRIDE set but skill_override_hash missing"
                )));
            }
            (false, Some(h)) => {
                return Err(TreeUrlError::new(format!(
                    "node {i}: skill_override_hash {h} present without FLAG_SKILL_OVERRIDE"
                )));
            }
            (false, None) => {}
        }
        bytes.extend_from_slice(&n.hash.to_be_bytes());
        bytes.extend_from_slice(&n.flags.to_be_bytes());
        if want_ws {
            bytes.push(n.weapon_set.unwrap_or(0));
        }
        if want_ov {
            bytes.extend_from_slice(&n.skill_override_hash.unwrap_or(0).to_be_bytes());
        }
    }
    Ok(URL_SAFE.encode(bytes))
}

/// Decode a v7 tree URL: a full `…/passive-skill-tree/<data>` URL or the raw
/// base64url payload. Fail-closed: unsupported versions, malformed base64,
/// truncated entries, trailing bytes, and count mismatches are all errors.
pub fn decode_v7(input: &str) -> Result<TreeUrlV7, TreeUrlError> {
    let payload = match input.split_once("passive-skill-tree/") {
        Some((_, rest)) => rest
            .split(['?', '#', '/'])
            .next()
            .unwrap_or(rest)
            .trim()
            .to_owned(),
        None => input.trim().to_owned(),
    };
    if payload.is_empty() {
        return Err(TreeUrlError::new("empty tree-URL payload"));
    }
    // RFC4648 §5 base64url; padding is conventional (docs example padded) but
    // tolerated when absent — pad to a multiple of 4 before decoding.
    let mut padded = payload.clone();
    while padded.len() % 4 != 0 {
        padded.push('=');
    }
    let bytes = URL_SAFE
        .decode(&padded)
        .map_err(|e| TreeUrlError::new(format!("invalid base64url payload: {e}")))?;
    if bytes.len() < 8 {
        return Err(TreeUrlError::new(format!(
            "payload truncated: {} bytes, need at least 8",
            bytes.len()
        )));
    }
    let version = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    if version != VERSION {
        return Err(TreeUrlError::new(format!(
            "unsupported tree-URL version {version} (only {VERSION} is supported)"
        )));
    }
    let class = bytes[4];
    let ascendancy = bytes[5];
    let count = u16::from_be_bytes([bytes[6], bytes[7]]) as usize;
    let mut pos = 8usize;
    let mut nodes = Vec::with_capacity(count.min(1024));
    for i in 0..count {
        if pos + 4 > bytes.len() {
            return Err(TreeUrlError::new(format!(
                "node {i}: payload truncated (need 4 flag bytes at {pos}, have {})",
                bytes.len().saturating_sub(pos)
            )));
        }
        let hash = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]);
        let flags = u16::from_be_bytes([bytes[pos + 2], bytes[pos + 3]]);
        pos += 4;
        // HAL review 2026-12-24 01:54: undocumented flag bits are rejected
        // (the docs define only 0b01 weapon-set and 0b10 skill-override).
        if flags & !(FLAG_WEAPON_SET | FLAG_SKILL_OVERRIDE) != 0 {
            return Err(TreeUrlError::new(format!(
                "node {i} (hash {hash}) has undocumented flag bits {flags:#06x} - only 0b01 (weapon set) and 0b10 (skill override) are documented"
            )));
        }
        let mut weapon_set = None;
        if flags & FLAG_WEAPON_SET != 0 {
            if pos + 1 > bytes.len() {
                return Err(TreeUrlError::new(format!("node {i}: truncated weapon set")));
            }
            // Decoder stays symmetric with the encoder: 0..=2 only.
            if bytes[pos] > 2 {
                return Err(TreeUrlError::new(format!(
                    "node {i} (hash {hash}) weapon_set {} is out of range 0..=2",
                    bytes[pos]
                )));
            }
            weapon_set = Some(bytes[pos]);
            pos += 1;
        }
        let mut skill_override_hash = None;
        if flags & FLAG_SKILL_OVERRIDE != 0 {
            if pos + 2 > bytes.len() {
                return Err(TreeUrlError::new(format!(
                    "node {i}: truncated skill override hash"
                )));
            }
            skill_override_hash = Some(u16::from_be_bytes([bytes[pos], bytes[pos + 1]]));
            pos += 2;
        }
        nodes.push(TreeUrlNode {
            hash,
            flags,
            weapon_set,
            skill_override_hash,
        });
    }
    if pos != bytes.len() {
        return Err(TreeUrlError::new(format!(
            "trailing bytes: {count} nodes consumed {pos} of {} bytes",
            bytes.len()
        )));
    }
    Ok(TreeUrlV7 {
        class,
        ascendancy,
        nodes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The official PoE2 example from the GGG developer docs (pinned in
    /// coordination/.../docs-extracts/game-docs-text.txt, "Passive Skill Tree
    /// URLs" section). Version bytes 00 00 00 07 confirm v7.
    const OFFICIAL_URL: &str = "https://pathofexile2.com/game/passive-skill-tree/AAAABwoAAAXO9AAArTcAAjpP1-wAAjpPNGMAAjpPvEYAAA==";
    const OFFICIAL_DATA: &str = "AAAABwoAAAXO9AAArTcAAjpP1-wAAjpPNGMAAjpPvEYAAA==";

    #[test]
    fn official_example_decodes_and_round_trips_byte_identically() {
        let from_url = decode_v7(OFFICIAL_URL).expect("official URL must decode");
        let from_data = decode_v7(OFFICIAL_DATA).expect("official data must decode");
        assert_eq!(from_url, from_data, "URL extraction must match raw payload");
        assert!(!from_url.nodes.is_empty());
        // Round-trip stability: decode -> encode reproduces the official bytes.
        let re = encode_v7(from_url.class, from_url.ascendancy, &from_url.nodes).unwrap();
        assert_eq!(
            re, OFFICIAL_DATA,
            "re-encode must match the official payload"
        );
    }

    #[test]
    fn synthetic_nodes_round_trip_including_boundaries_and_flags() {
        // Synthetic (labelled): every flag combination + u16 boundaries,
        // including the real seed max hash 65,523.
        let nodes = vec![
            TreeUrlNode {
                hash: 0,
                flags: 0,
                weapon_set: None,
                skill_override_hash: None,
            },
            TreeUrlNode {
                hash: 65535,
                flags: 0,
                weapon_set: None,
                skill_override_hash: None,
            },
            TreeUrlNode {
                hash: 65523,
                flags: FLAG_WEAPON_SET,
                weapon_set: Some(0),
                skill_override_hash: None,
            },
            TreeUrlNode {
                hash: 10011,
                flags: FLAG_WEAPON_SET,
                weapon_set: Some(2),
                skill_override_hash: None,
            },
            TreeUrlNode {
                hash: 4739,
                flags: FLAG_SKILL_OVERRIDE,
                weapon_set: None,
                skill_override_hash: Some(65535),
            },
            TreeUrlNode {
                hash: 3936,
                flags: FLAG_WEAPON_SET | FLAG_SKILL_OVERRIDE,
                weapon_set: Some(1),
                skill_override_hash: Some(38323),
            },
        ];
        let enc = encode_v7(3, 1, &nodes).unwrap();
        let dec = decode_v7(&enc).unwrap();
        assert_eq!(dec.class, 3);
        assert_eq!(dec.ascendancy, 1);
        assert_eq!(dec.nodes, nodes);
        // Full-URL form round-trips identically.
        let url = format!("https://pathofexile2.com/game/passive-skill-tree/{enc}");
        assert_eq!(decode_v7(&url).unwrap(), dec);
    }

    #[test]
    fn encode_fails_closed_on_inconsistent_flags_and_ranges() {
        let cases = [
            TreeUrlNode {
                hash: 1,
                flags: FLAG_WEAPON_SET,
                weapon_set: None,
                skill_override_hash: None,
            },
            TreeUrlNode {
                hash: 1,
                flags: 0,
                weapon_set: Some(0),
                skill_override_hash: None,
            },
            TreeUrlNode {
                hash: 1,
                flags: 0,
                weapon_set: None,
                skill_override_hash: Some(2),
            },
            TreeUrlNode {
                hash: 1,
                flags: FLAG_WEAPON_SET,
                weapon_set: Some(3),
                skill_override_hash: None,
            },
        ];
        for (i, n) in cases.iter().enumerate() {
            assert!(encode_v7(0, 0, &[*n]).is_err(), "case {i} must fail closed");
        }
    }

    #[test]
    fn decode_fails_closed() {
        // Malformed base64.
        assert!(decode_v7("not valid base64!!").is_err());
        // Wrong version: hand-build a v6 header.
        let mut bytes = 6u32.to_be_bytes().to_vec();
        bytes.extend_from_slice(&[0, 0, 0, 0]);
        let v6 = URL_SAFE.encode(&bytes);
        let err = decode_v7(&v6).unwrap_err();
        assert!(err.reason.contains("unsupported"), "{err}");
        // Truncated / trailing bytes / count mismatch on an otherwise valid URL.
        let ok = encode_v7(
            1,
            2,
            &[TreeUrlNode {
                hash: 7,
                flags: 0,
                weapon_set: None,
                skill_override_hash: None,
            }],
        )
        .unwrap();
        let truncated = &ok[..ok.len() - 2];
        assert!(decode_v7(truncated).is_err());
        assert!(decode_v7(&format!("{ok}AAAA")).is_err(), "trailing bytes");
        let mut raw = URL_SAFE.decode(ok.trim_end_matches('=')).unwrap();
        raw[7] = 5; // count is uint16 BE: claim 5 nodes, supply 1
        assert!(decode_v7(&URL_SAFE.encode(raw)).is_err(), "count mismatch");
        // Empty payload.
        assert!(decode_v7("").is_err());
        assert!(decode_v7("https://pathofexile2.com/game/passive-skill-tree/").is_err());
    }

    /// HAL review 2026-12-24 01:54 item (2): decoder stays symmetric with the
    /// encoder (weapon_set 0..=2) and rejects undocumented flag bits, for both
    /// raw-payload and full-URL forms.
    #[test]
    fn decode_rejects_bad_weapon_set_and_undocumented_flags() {
        // weapon_set byte 3 with flag 0b01 -> out-of-range, raw + URL forms.
        let mut bytes = vec![0, 0, 0, 7, 0, 0, 0, 1];
        bytes.extend_from_slice(&[0x12, 0x34, 0x00, 0x01, 0x03]);
        let payload = URL_SAFE.encode(bytes);
        let err = decode_v7(&payload).unwrap_err();
        assert!(err.reason.contains("weapon_set"), "{err}");
        let url = format!("https://pathofexile2.com/game/passive-skill-tree/{payload}");
        assert!(decode_v7(&url).is_err());
        // Undocumented flag bit 0b100 -> rejected, raw + URL forms.
        let mut bytes2 = vec![0, 0, 0, 7, 0, 0, 0, 1];
        bytes2.extend_from_slice(&[0x12, 0x34, 0x00, 0x04]);
        let payload2 = URL_SAFE.encode(bytes2);
        let err2 = decode_v7(&payload2).unwrap_err();
        assert!(err2.reason.contains("undocumented flag"), "{err2}");
        let url2 = format!("https://pathofexile2.com/game/passive-skill-tree/{payload2}");
        assert!(decode_v7(&url2).is_err());
        // weapon_set 2 (documented upper bound) round-trips byte-exactly.
        let mut bytes3 = vec![0, 0, 0, 7, 1, 2, 0, 1];
        bytes3.extend_from_slice(&[0xAB, 0xCD, 0x00, 0x01, 0x02]);
        let payload3 = URL_SAFE.encode(bytes3);
        let decoded = decode_v7(&payload3).unwrap();
        assert_eq!(decoded.nodes[0].weapon_set, Some(2));
        assert_eq!(
            encode_v7(decoded.class, decoded.ascendancy, &decoded.nodes).unwrap(),
            payload3
        );
    }
}

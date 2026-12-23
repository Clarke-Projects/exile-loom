//! Explicit anonymous pob.codes PoB2 share-code retrieval. The link and
//! download contracts are pinned to the merged PathOfBuilding-PoE2 build
//! sharing support (PR #2641, src/Modules/BuildSiteTools.lua): the public
//! link is https://pob.codes/b/<id> and the raw download is
//! https://api.pob.codes/<id>/raw. The ID is [A-Za-z0-9_-]+ and must end at
//! a frontier (?, /, #, whitespace or end of string); everything after the
//! frontier is ignored, exactly like the reference tool. The caller decides
//! when to fetch; parsing and startup never fetch.
use super::{ImportError, MAX_BYTES, fail};
use std::io::Read;
use std::process::{Command, Stdio};

const LINK: &str = "https://pob.codes/b/";
const API: &str = "https://api.pob.codes/";
const TRAILER: usize = 512;
/// The reference tool does not bound the ID length; keep a generous explicit
/// bound so a malformed paste can never build an unbounded request line.
const MAX_ID: usize = 128;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BuildLink(String);

impl BuildLink {
    pub fn parse(value: &str) -> Result<Self, ImportError> {
        let id = value
            .trim()
            .strip_prefix(LINK)
            .and_then(|rest| {
                let end = rest
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'))
                    .unwrap_or(rest.len());
                let id = &rest[..end];
                // BuildSiteTools.lua's frontier: the ID must end at ?, /, #,
                // whitespace or end of string — nothing else is accepted.
                let boundary = match rest[end..].chars().next() {
                    None => true,
                    Some(c) => matches!(c, '/' | '?' | '#') || c.is_ascii_whitespace(),
                };
                if boundary && (1..=MAX_ID).contains(&id.len()) {
                    Some(id.to_owned())
                } else {
                    None
                }
            })
            .ok_or_else(|| {
                fail(
                    "pob.codes build link",
                    "Expected https://pob.codes/b/ followed by a public build ID. Redirects, credentials and other hosts are not supported.",
                )
            })?;
        Ok(Self(id))
    }

    pub fn url(&self) -> String {
        format!("{LINK}{}", self.0)
    }

    /// Fetch only the fixed public raw-download route for this validated
    /// build ID. No redirect following, proxy, cookies, account, caller
    /// endpoint or file writes. The result is checked by the existing PoB
    /// importer before saving.
    pub fn fetch(&self) -> Result<Vec<u8>, ImportError> {
        let limit = MAX_BYTES.to_string();
        let endpoint = format!("{API}{}/raw", self.0);
        let mut child = Command::new("/usr/bin/curl")
            .args([
                "--disable",
                "--proto",
                "=https",
                "--noproxy",
                "*",
                "--connect-timeout",
                "4",
                "--max-time",
                "12",
                "--max-filesize",
                &limit,
                "--silent",
                "--write-out",
                "\n%{http_code}\t%{content_type}",
                &endpoint,
            ])
            .env_remove("SSLKEYLOGFILE")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| {
                fail(
                    "pob.codes build link",
                    "Could not start the HTTPS download.",
                )
            })?;
        let mut output = Vec::new();
        let read = child
            .stdout
            .take()
            .ok_or_else(|| fail("pob.codes build link", "No HTTPS response stream."))?
            .take((MAX_BYTES + TRAILER + 1) as u64)
            .read_to_end(&mut output);
        let too_long = output.len() > MAX_BYTES + TRAILER;
        if too_long || read.is_err() {
            let _ = child.kill();
        }
        let status = child.wait().map_err(|_| {
            fail(
                "pob.codes build link",
                "Could not finish the HTTPS download.",
            )
        })?;
        if too_long || status.code() == Some(63) {
            return Err(fail("pob.codes build link", "Response exceeds 2 MiB."));
        }
        read.map_err(|_| fail("pob.codes build link", "Could not read the HTTPS response."))?;
        if !status.success() {
            return Err(fail(
                "pob.codes build link",
                "HTTPS download failed or timed out. Use an exported local PoB code instead.",
            ));
        }
        crate::decode_public_code_response(output, "pob.codes build link")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;

    #[test]
    fn exact_public_build_url_only_and_query_fragment_are_ignored() {
        // The reference tool's own test case: query and fragment are stripped.
        let link =
            BuildLink::parse("  https://pob.codes/b/Build-ID_01?compareShare=example#skills \n")
                .unwrap();
        assert_eq!(link.url(), "https://pob.codes/b/Build-ID_01");
        let plain = BuildLink::parse("https://pob.codes/b/AbC9_-x").unwrap();
        assert_eq!(plain.url(), "https://pob.codes/b/AbC9_-x");
        // Trailing path segments after the ID frontier are ignored, as in
        // BuildSiteTools.lua.
        assert_eq!(
            BuildLink::parse("https://pob.codes/b/AbC9/next")
                .unwrap()
                .url(),
            "https://pob.codes/b/AbC9"
        );
        for bad in [
            "http://pob.codes/b/example",
            "https://pob.codes:443/b/example",
            "https://***@other.example/b/example",
            "https://other.example/b/example",
            "https://pob.codes/b/",
            "https://pob.codes/example",
            "https://pob.codes/b/%2e%2e",
            "https://pob.codes/b/example.cookie",
            "https://api.pob.codes/b/example",
        ] {
            assert!(BuildLink::parse(bad).is_err(), "{bad}");
        }
        assert!(BuildLink::parse(&format!("{LINK}{}", "a".repeat(MAX_ID + 1))).is_err());
    }

    #[test]
    fn synthetic_bounded_success_is_an_ordinary_inert_pob_and_bytes_are_preserved() {
        let mut zlib = ZlibEncoder::new(Vec::new(), Compression::default());
        zlib.write_all(br#"<PathOfBuilding2><Build className="Druid"/></PathOfBuilding2>"#)
            .unwrap();
        let code = URL_SAFE_NO_PAD.encode(zlib.finish().unwrap());
        let bytes = format!("{code}\r\n").into_bytes();
        let mut response = bytes.clone();
        response.extend_from_slice(b"\n200\ttext/plain; charset=utf-8");
        let body = crate::decode_public_code_response(response, "pob.codes build link").unwrap();
        assert_eq!(body, bytes);
        assert_eq!(
            crate::parse_pob(&body, &()).unwrap().class.as_deref(),
            Some("Druid")
        );
    }

    #[test]
    fn missing_redirect_non_code_wrong_type_and_oversized_replies_fail_closed() {
        for bad in [
            b"missing\n400\ttext/plain".as_slice(),
            b"valid-code\n302\ttext/plain".as_slice(),
            b"valid-code\n200\ttext/html".as_slice(),
            b"<html>not an export</html>\n200\ttext/plain".as_slice(),
            b"\n200\ttext/plain".as_slice(),
            b"no-status".as_slice(),
        ] {
            assert!(
                crate::decode_public_code_response(bad.to_vec(), "pob.codes build link").is_err()
            );
        }
        let mut huge = vec![b'a'; MAX_BYTES + 1];
        huge.extend_from_slice(b"\n200\ttext/plain");
        assert!(crate::decode_public_code_response(huge, "pob.codes build link").is_err());
    }

    #[test]
    #[ignore = "requires an explicitly supplied public pob.codes build URL in EXILE_POBCODES_QA_URL; anonymous, no credentials"]
    fn live_public_build_link_fetches_an_inert_pob2_code() {
        let url = std::env::var("EXILE_POBCODES_QA_URL")
            .expect("set a public pob.codes build URL to run this live check");
        let link = BuildLink::parse(&url).unwrap();
        let bytes = link.fetch().unwrap();
        let build = crate::parse_pob(&bytes, &()).unwrap();
        assert!(
            build.class.is_some(),
            "the fetched code must identify a PoE2 class"
        );
    }
}

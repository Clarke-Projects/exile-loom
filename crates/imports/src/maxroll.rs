//! Explicit anonymous Maxroll PoB2 share-code retrieval. The public download
//! route is pinned to PathOfBuilding-PoE2 v0.26.0, BuildSiteTools.lua:466.
//! The caller decides when to fetch; parsing and startup never fetch.
use super::{ImportError, MAX_BYTES, fail};
use std::io::Read;
use std::process::{Command, Stdio};

const SHARE: &str = "https://maxroll.gg/poe2/pob/";
const API: &str = "https://maxroll.gg/poe2/api/pob/";
const TRAILER: usize = 512;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShareLink(String);

impl ShareLink {
    pub fn parse(value: &str) -> Result<Self, ImportError> {
        let id = value
            .trim()
            .strip_prefix(SHARE)
            .filter(|id| {
                (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
            })
            .ok_or_else(|| {
                fail(
                    "Maxroll share link",
                    "Expected https://maxroll.gg/poe2/pob/ followed by a public share ID. Guide URLs, redirects and credentials are not supported.",
                )
            })?;
        Ok(Self(id.to_owned()))
    }

    pub fn url(&self) -> String {
        format!("{SHARE}{}", self.0)
    }

    /// Fetch only the fixed public API for this validated share identifier.
    /// No redirect following, proxy, cookies, account, caller endpoint or file
    /// writes. The result is checked by the existing PoB importer before saving.
    pub fn fetch(&self) -> Result<Vec<u8>, ImportError> {
        let limit = MAX_BYTES.to_string();
        let endpoint = format!("{API}{}", self.0);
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
            .map_err(|_| fail("Maxroll share link", "Could not start the HTTPS download."))?;
        let mut output = Vec::new();
        let read = child
            .stdout
            .take()
            .ok_or_else(|| fail("Maxroll share link", "No HTTPS response stream."))?
            .take((MAX_BYTES + TRAILER + 1) as u64)
            .read_to_end(&mut output);
        let too_long = output.len() > MAX_BYTES + TRAILER;
        if too_long || read.is_err() {
            let _ = child.kill();
        }
        let status = child
            .wait()
            .map_err(|_| fail("Maxroll share link", "Could not finish the HTTPS download."))?;
        if too_long || status.code() == Some(63) {
            return Err(fail("Maxroll share link", "Response exceeds 2 MiB."));
        }
        read.map_err(|_| fail("Maxroll share link", "Could not read the HTTPS response."))?;
        if !status.success() {
            return Err(fail(
                "Maxroll share link",
                "HTTPS download failed or timed out. Use an exported local PoB code instead.",
            ));
        }
        decode_response(output)
    }
}

fn decode_response(mut output: Vec<u8>) -> Result<Vec<u8>, ImportError> {
    let bad = |msg| fail("Maxroll share link", msg);
    let at = output
        .iter()
        .rposition(|b| *b == b'\n')
        .ok_or_else(|| bad("Missing HTTPS response metadata."))?;
    let (code, media) = std::str::from_utf8(&output[at + 1..])
        .ok()
        .and_then(|line| line.split_once('\t'))
        .ok_or_else(|| bad("Invalid HTTPS response metadata."))?;
    if code != "200" {
        return Err(bad("The public download did not return HTTP 200."));
    }
    if !media
        .split(';')
        .next()
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("text/plain"))
    {
        return Err(bad(
            "The public download did not return a plain-text PoB code.",
        ));
    }
    if at > MAX_BYTES {
        return Err(bad("Response exceeds 2 MiB."));
    }
    output.truncate(at);
    if output.trim_ascii().is_empty()
        || !output
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || b.is_ascii_whitespace() || b"-_=".contains(b))
    {
        return Err(bad("The public download is not an exported PoB code."));
    }
    // Preserve bytes so duplicate detection is identical to file import.
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;

    #[test]
    fn exact_public_share_url_only_and_fixed_https_origin() {
        let link = ShareLink::parse("  https://maxroll.gg/poe2/pob/QaCode12 \n").unwrap();
        assert_eq!(link.url(), "https://maxroll.gg/poe2/pob/QaCode12");
        for bad in [
            "http://maxroll.gg/poe2/pob/example",
            "https://maxroll.gg:443/poe2/pob/example",
            "https://maxroll.gg@other.example/poe2/pob/example",
            "https://other.example/poe2/pob/example",
            "https://maxroll.gg/poe2/pob/",
            "https://maxroll.gg/poe2/pob/example/next",
            "https://maxroll.gg/poe2/pob/%2e%2e",
            "https://maxroll.gg/poe2/pob/example?cookie=123",
            "https://maxroll.gg/poe2/pob/example#anchor",
            "https://maxroll.gg/poe2/build-guides/guide",
            "https://maxroll.gg/poe2/api/pob/example",
        ] {
            assert!(ShareLink::parse(bad).is_err(), "{bad}");
        }
        assert!(ShareLink::parse(&format!("{SHARE}{}", "a".repeat(65))).is_err());
    }

    #[test]
    fn synthetic_bounded_success_is_an_ordinary_inert_pob_and_bytes_are_preserved() {
        let mut zlib = ZlibEncoder::new(Vec::new(), Compression::default());
        zlib.write_all(br#"<PathOfBuilding2><Build className="Witch"/></PathOfBuilding2>"#)
            .unwrap();
        let code = URL_SAFE_NO_PAD.encode(zlib.finish().unwrap());
        let bytes = format!("{code}\r\n").into_bytes();
        let mut response = bytes.clone();
        response.extend_from_slice(b"\n200\ttext/plain; charset=utf-8");
        let body = decode_response(response).unwrap();
        assert_eq!(body, bytes);
        assert_eq!(
            crate::parse_pob(&body, &()).unwrap().class.as_deref(),
            Some("Witch")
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
            assert!(decode_response(bad.to_vec()).is_err());
        }
        let mut huge = vec![b'a'; MAX_BYTES + 1];
        huge.extend_from_slice(b"\n200\ttext/plain");
        assert!(decode_response(huge).is_err());
    }
}

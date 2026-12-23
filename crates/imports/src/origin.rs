//! Public PoB 2 share origins accepted by the importer. Each variant pins one
//! provider's link contract; parsing never fetches and fetching never parses.
use super::ImportError;
use super::fail;
use super::maxroll::ShareLink;
use super::pobcodes::BuildLink;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ShareOrigin {
    Maxroll(ShareLink),
    PobCodes(BuildLink),
}

impl ShareOrigin {
    /// Accept exactly one of the two pinned public share link contracts.
    pub fn parse(value: &str) -> Result<Self, ImportError> {
        if let Ok(link) = ShareLink::parse(value) {
            return Ok(Self::Maxroll(link));
        }
        if let Ok(link) = BuildLink::parse(value) {
            return Ok(Self::PobCodes(link));
        }
        Err(fail(
            "PoB 2 share link",
            "Expected a public https://maxroll.gg/poe2/pob/ or https://pob.codes/b/ share link. Guide URLs, redirects and credentials are not supported.",
        ))
    }

    /// The provenance record written into the reference model.
    pub fn source_label(&self) -> &'static str {
        match self {
            Self::Maxroll(_) => "Imported Maxroll public PoB 2 reference",
            Self::PobCodes(_) => "Imported pob.codes public PoB 2 reference",
        }
    }

    pub fn url(&self) -> String {
        match self {
            Self::Maxroll(link) => link.url(),
            Self::PobCodes(link) => link.url(),
        }
    }

    /// The display name used when the import has no better title.
    pub fn reference_name(&self) -> &'static str {
        match self {
            Self::Maxroll(_) => "Maxroll PoB 2 reference",
            Self::PobCodes(_) => "pob.codes PoB 2 reference",
        }
    }

    /// Fetch only the pinned public download route of this origin. The bytes
    /// are checked by the existing PoB importer before saving.
    pub fn fetch(&self) -> Result<Vec<u8>, ImportError> {
        match self {
            Self::Maxroll(link) => link.fetch(),
            Self::PobCodes(link) => link.fetch(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_dispatches_to_the_pinned_provider_contracts() {
        let maxroll = ShareOrigin::parse("https://maxroll.gg/poe2/pob/QaCode12").unwrap();
        assert!(matches!(maxroll, ShareOrigin::Maxroll(_)));
        assert_eq!(
            maxroll.source_label(),
            "Imported Maxroll public PoB 2 reference"
        );
        assert_eq!(maxroll.url(), "https://maxroll.gg/poe2/pob/QaCode12");
        assert_eq!(maxroll.reference_name(), "Maxroll PoB 2 reference");
        // The reference tool's own pob.codes case: query and fragment ignored.
        let codes =
            ShareOrigin::parse("https://pob.codes/b/Build-ID_01?compareShare=x#skills").unwrap();
        assert!(matches!(codes, ShareOrigin::PobCodes(_)));
        assert_eq!(
            codes.source_label(),
            "Imported pob.codes public PoB 2 reference"
        );
        assert_eq!(codes.url(), "https://pob.codes/b/Build-ID_01");
        assert_eq!(codes.reference_name(), "pob.codes PoB 2 reference");
        for bad in [
            "https://pob.codes/b/",
            "http://pob.codes/b/abc",
            "https://example.com/pob.codes/b/abc",
            "https://pob.codes/abc",
            "https://pob.codes/b/abc.cookie",
            "https://maxroll.gg/poe2/pob/",
            "not a link",
        ] {
            assert!(ShareOrigin::parse(bad).is_err(), "{bad}");
        }
    }
}

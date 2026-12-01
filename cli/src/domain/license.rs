//! License detection and the catalog's license policy, ported from the rules
//! the Python tool applied on first sync.
//!
//! Detection is a set of heuristics over the text of the mirrored license
//! files. It is right for every shape of license file seen in practice and
//! deliberately conservative otherwise: when nothing matches it says
//! `NOASSERTION` and asks for a human, who can set `license` in the manifest.

use std::sync::LazyLock;

use regex::Regex;

/// What detection reports when it cannot name a license.
pub const NOASSERTION: &str = "NOASSERTION";

static LICENSE_FILE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:LICENSE|LICENCE|COPYING|COPYRIGHT)[^/]*$").expect("valid regex")
});

static WHITELIST_FILE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^(?:\.pre-commit-hooks\.yaml|(?:LICENSE|LICENCE|NOTICE|COPYING|COPYRIGHT)[^/]*)$",
    )
    .expect("valid regex")
});

/// Whether a mirrored file counts as a license file (notices do not).
pub fn is_license_file(name: &str) -> bool {
    LICENSE_FILE.is_match(name)
}

/// Whether `sync` copies a top-level file out of an upstream archive.
pub fn is_whitelisted(name: &str, extra: &[String]) -> bool {
    WHITELIST_FILE.is_match(name) || extra.iter().any(|file| file == name)
}

/// A title found in a license text, with the SPDX id it maps to.
struct Title {
    pattern: Regex,
    spdx: &'static str,
    /// Whether the version number next to the title becomes part of the id.
    versioned: bool,
}

impl Title {
    fn new(pattern: &'static str, spdx: &'static str, versioned: bool) -> Self {
        Self {
            pattern: Regex::new(&format!("(?i){pattern}")).expect("valid regex"),
            spdx,
            versioned,
        }
    }
}

static TITLES: LazyLock<Vec<Title>> = LazyLock::new(|| {
    vec![
        Title::new(r"GNU\s+AFFERO\s+GENERAL\s+PUBLIC\s+LICENSE", "AGPL", true),
        Title::new(r"GNU\s+LESSER\s+GENERAL\s+PUBLIC\s+LICENSE", "LGPL", true),
        Title::new(r"GNU\s+(?:GENERAL|LIBRARY)\s+PUBLIC\s+LICENSE", "GPL", true),
        Title::new(
            r"Apache\s+License\s*,?\s*(?:Version\s+)?2\.0",
            "Apache-2.0",
            false,
        ),
        Title::new(r"MIT\s+License", "MIT", false),
        Title::new(r"Mozilla\s+Public\s+License", "MPL-2.0", false),
        Title::new(r"(?:BSD\s+\d-Clause|\d-Clause\s+BSD)", "BSD", false),
        Title::new(r"ISC\s+License", "ISC", false),
        Title::new(r"\bUnlicense\b", "Unlicense", false),
    ]
});

static NOTICES: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    vec![
        (
            Regex::new(concat!(
                r"Permission\s+is\s+hereby\s+granted,\s+free\s+of\s+charge,\s+to\s+any\s+person",
                r"\s+obtaining\s+a\s+copy\s+of\s+this\s+software\s+and\s+associated",
                r"\s+documentation"
            ))
            .expect("valid regex"),
            "MIT",
        ),
        (
            Regex::new(r"(?i)Permission\s+to\s+use,\s+copy,\s+modify,\s+and(?:/or)?\s+distribute\s+this\s+software")
                .expect("valid regex"),
            "ISC",
        ),
    ]
});

static VERSION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)Version\s+(\d+(?:\.\d+)?)").expect("valid regex"));

static BSD_REDISTRIBUTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)Redistribution\s+and\s+use\s+in\s+source\s+and\s+binary\s+forms")
        .expect("valid regex")
});

static NEITHER_THE_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)Neither\s+the\s+name").expect("valid regex"));

static CC0: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)CC0|Creative\s+Commons\s+Zero").expect("valid regex"));

/// Best-effort SPDX id for one license text.
///
/// A text often quotes other licenses by name (Apache 2.0 mentions the GPL),
/// so among the titles present the one that appears first wins.
pub fn detect(text: &str) -> Option<String> {
    let first = TITLES
        .iter()
        .filter_map(|title| Some((title.pattern.find(text)?, title)))
        .min_by_key(|(found, _)| found.start());

    if let Some((found, title)) = first {
        if title.spdx == "BSD" {
            let clauses = found
                .as_str()
                .chars()
                .find(char::is_ascii_digit)
                .unwrap_or('3');
            return Some(format!("BSD-{clauses}-Clause"));
        }
        if title.versioned {
            let window = char_window(&text[found.start()..], 400);
            if let Some(version) = VERSION.captures(window) {
                return Some(format!("{}-{}", title.spdx, &version[1]));
            }
        }
        return Some(title.spdx.to_string());
    }

    if let Some((_, spdx)) = NOTICES.iter().find(|(pattern, _)| pattern.is_match(text)) {
        return Some(spdx.to_string());
    }
    if BSD_REDISTRIBUTION.is_match(text) {
        let clauses = if NEITHER_THE_NAME.is_match(text) {
            3
        } else {
            2
        };
        return Some(format!("BSD-{clauses}-Clause"));
    }
    if text.contains("www.apache.org/licenses/LICENSE-2.0") {
        return Some("Apache-2.0".to_string());
    }
    CC0.is_match(text).then(|| "CC0-1.0".to_string())
}

/// The license of a set of mirrored files: every distinct detection over the
/// license files in name order, joined with ` OR`, or [`NOASSERTION`].
pub fn detect_in<'a>(files: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let mut names: Vec<(&str, &str)> = files
        .into_iter()
        .filter(|(name, _)| is_license_file(name))
        .collect();
    names.sort();
    let mut detected: Vec<String> = Vec::new();
    for (_, text) in names {
        if let Some(found) = detect(text)
            && !detected.contains(&found)
        {
            detected.push(found);
        }
    }
    match detected.is_empty() {
        true => NOASSERTION.to_string(),
        false => detected.join(" OR "),
    }
}

/// What the catalog may do with a license.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LicensePolicy {
    Permissive,
    /// Mirrored with a warning (MPL, EPL, CDDL).
    WeakCopyleft,
    /// May not be mirrored; the hook is authored in `originals/` instead.
    StrongCopyleft,
}

static STRONG_COPYLEFT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[^A-Za-z])(?:AGPL|LGPL|GPL|SSPL|EUPL)").expect("valid regex")
});

static WEAK_COPYLEFT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[^A-Za-z])(?:MPL|EPL|CDDL)(?:[^A-Za-z]|$)").expect("valid regex")
});

pub fn policy(license: &str) -> LicensePolicy {
    if STRONG_COPYLEFT.is_match(license) {
        LicensePolicy::StrongCopyleft
    } else if WEAK_COPYLEFT.is_match(license) {
        LicensePolicy::WeakCopyleft
    } else {
        LicensePolicy::Permissive
    }
}

/// The first `chars` characters of `text`, cut on a character boundary.
fn char_window(text: &str, chars: usize) -> &str {
    let end = text
        .char_indices()
        .nth(chars)
        .map_or(text.len(), |(index, _)| index);
    &text[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_map_to_spdx_with_their_version() {
        assert_eq!(
            detect("MIT License\n\nCopyright (c) x").as_deref(),
            Some("MIT")
        );
        assert_eq!(
            detect("Apache License\nVersion 2.0").as_deref(),
            Some("Apache-2.0")
        );
        assert_eq!(
            detect("Apache License, Version 2.0").as_deref(),
            Some("Apache-2.0")
        );
        assert_eq!(
            detect("GNU GENERAL PUBLIC LICENSE\nVersion 3").as_deref(),
            Some("GPL-3")
        );
        assert_eq!(
            detect("GNU AFFERO GENERAL PUBLIC LICENSE\nVersion 3").as_deref(),
            Some("AGPL-3")
        );
        assert_eq!(
            detect("GNU LESSER GENERAL PUBLIC LICENSE\nVersion 2.1").as_deref(),
            Some("LGPL-2.1")
        );
        assert_eq!(
            detect("Mozilla Public License, version 2.0").as_deref(),
            Some("MPL-2.0")
        );
        assert_eq!(detect("The 3-Clause BSD").as_deref(), Some("BSD-3-Clause"));
        assert_eq!(detect("ISC License").as_deref(), Some("ISC"));
    }

    #[test]
    fn the_first_title_in_the_text_wins_over_quoted_ones() {
        let dual = "Apache License\nVersion 2.0\n\nThis product includes software developed under\n\
                    the GNU Lesser General Public License.";
        assert_eq!(detect(dual).as_deref(), Some("Apache-2.0"));
        let mpl_quoting_gpl = "Mozilla Public License, version 2.0\n\n\"Secondary License\" means \
                               either the GNU General Public License, Version 2.0";
        assert_eq!(detect(mpl_quoting_gpl).as_deref(), Some("MPL-2.0"));
    }

    #[test]
    fn notices_and_fallbacks_catch_files_without_a_title() {
        let mit = "Permission is hereby granted, free of charge, to any person obtaining a copy \
                   of this software and associated documentation";
        assert_eq!(detect(mit).as_deref(), Some("MIT"));
        let isc =
            "Permission to use, copy, modify, and/or distribute this software for any purpose";
        assert_eq!(detect(isc).as_deref(), Some("ISC"));
        let bsd3 = "Redistribution and use in source and binary forms ... Neither the name of the \
                    copyright holder";
        assert_eq!(detect(bsd3).as_deref(), Some("BSD-3-Clause"));
        let bsd2 = "Redistribution and use in source and binary forms ...";
        assert_eq!(detect(bsd2).as_deref(), Some("BSD-2-Clause"));
        assert_eq!(
            detect("See www.apache.org/licenses/LICENSE-2.0").as_deref(),
            Some("Apache-2.0")
        );
        assert_eq!(detect("CC0 1.0 Universal").as_deref(), Some("CC0-1.0"));
        assert_eq!(detect("All rights reserved."), None);
    }

    #[test]
    fn several_license_files_are_joined_in_name_order() {
        let files = [
            ("LICENSE-MIT", "MIT License"),
            ("NOTICE", "Apache License Version 2.0"),
            ("README.md", "ISC License"),
            ("LICENSE-APACHE", "Apache License\nVersion 2.0"),
        ];
        assert_eq!(detect_in(files), "Apache-2.0 OR MIT");
        assert_eq!(detect_in([("LICENSE", "proprietary")]), "NOASSERTION");
        assert_eq!(detect_in([("README.md", "MIT License")]), "NOASSERTION");
    }

    #[test]
    fn policy_rejects_strong_copyleft_and_flags_weak_copyleft() {
        assert_eq!(policy("Apache-2.0 OR MIT"), LicensePolicy::Permissive);
        assert_eq!(policy("GPL-3"), LicensePolicy::StrongCopyleft);
        assert_eq!(policy("AGPL-3.0"), LicensePolicy::StrongCopyleft);
        assert_eq!(policy("LGPL-2.1"), LicensePolicy::StrongCopyleft);
        assert_eq!(policy("MPL-2.0"), LicensePolicy::WeakCopyleft);
        assert_eq!(policy("EPL-2.0"), LicensePolicy::WeakCopyleft);
        assert_eq!(policy("CDDL-1.0"), LicensePolicy::WeakCopyleft);
    }

    #[test]
    fn whitelists_distinguish_notices_from_licenses() {
        assert!(is_license_file("LICENSE"));
        assert!(is_license_file("LICENSE-APACHE"));
        assert!(is_license_file("COPYING.md"));
        assert!(!is_license_file("NOTICE"));
        assert!(is_whitelisted("NOTICE", &[]));
        assert!(is_whitelisted(".pre-commit-hooks.yaml", &[]));
        assert!(!is_whitelisted("setup.py", &[]));
        assert!(is_whitelisted("setup.py", &["setup.py".to_string()]));
        assert!(!is_whitelisted("docs/LICENSE", &[]));
    }
}

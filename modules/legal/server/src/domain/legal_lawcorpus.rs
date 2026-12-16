//! Native Legal law-corpus domain rules.
//!
//! Faithful port of the retained TypeScript domain
//! (`modules/legal/server/src/domain/law-corpus.ts`): the eight corpus
//! actions with their permission mapping, the source-chunk shape limits,
//! the official Thai-government URL rule and the Bangkok source-check date.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, code, message)
}

pub const CHUNK_PAGE_MAX: i64 = 10_000;
pub const CHUNK_SECTION_MAX: usize = 200;
pub const CHUNK_TEXT_MAX: usize = 12_000;
pub const CHUNKS_PER_IMPORT_MAX: usize = 300;
pub const IMPORT_TEXT_MAX: usize = 200_000;

/// One retained law-corpus command action (`lawCorpusCommand` zod enum).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LawCorpusAction {
    SourceRegister,
    RevisionImport,
    RevisionApprove,
    RevisionRetire,
    ApplicabilityPropose,
    ApplicabilityApprove,
    KnowledgeImport,
    KnowledgeApprove,
}

impl LawCorpusAction {
    pub fn parse(action: &str) -> Option<Self> {
        Some(match action {
            "law.source.register" => Self::SourceRegister,
            "law.revision.import" => Self::RevisionImport,
            "law.revision.approve" => Self::RevisionApprove,
            "law.revision.retire" => Self::RevisionRetire,
            "law.applicability.propose" => Self::ApplicabilityPropose,
            "law.applicability.approve" => Self::ApplicabilityApprove,
            "knowledge.document.import" => Self::KnowledgeImport,
            "knowledge.document.approve" => Self::KnowledgeApprove,
            _ => return None,
        })
    }

    pub fn operation(self) -> &'static str {
        match self {
            Self::SourceRegister => "law.source.register",
            Self::RevisionImport => "law.revision.import",
            Self::RevisionApprove => "law.revision.approve",
            Self::RevisionRetire => "law.revision.retire",
            Self::ApplicabilityPropose => "law.applicability.propose",
            Self::ApplicabilityApprove => "law.applicability.approve",
            Self::KnowledgeImport => "knowledge.document.import",
            Self::KnowledgeApprove => "knowledge.document.approve",
        }
    }

    /// Retained permission mapping: registration is managed, the approve and
    /// retire actions are decided, everything else edits.
    pub fn permission(self) -> &'static str {
        match self {
            Self::SourceRegister => "legal.manage",
            Self::RevisionApprove
            | Self::RevisionRetire
            | Self::ApplicabilityApprove
            | Self::KnowledgeApprove => "legal.approve",
            Self::RevisionImport | Self::ApplicabilityPropose | Self::KnowledgeImport => {
                "legal.edit"
            }
        }
    }

    pub fn is_law(self) -> bool {
        matches!(
            self,
            Self::SourceRegister
                | Self::RevisionImport
                | Self::RevisionApprove
                | Self::RevisionRetire
                | Self::ApplicabilityPropose
                | Self::ApplicabilityApprove
        )
    }

    /// Retained `approving`: the action ends in approve or retire.
    pub fn approving(self) -> bool {
        matches!(
            self,
            Self::RevisionApprove
                | Self::RevisionRetire
                | Self::ApplicabilityApprove
                | Self::KnowledgeApprove
        )
    }

    pub fn retiring(self) -> bool {
        self == Self::RevisionRetire
    }
}

/// One validated source chunk (retained `legalChunkSchema`, already trimmed).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LawChunk {
    pub page: i64,
    pub page_mapping: bool,
    pub section: String,
    pub text: String,
}

/// Apply the retained chunk schema defaults and limits to one wire chunk.
pub fn normalize_chunk(
    page: i64,
    page_mapping: Option<bool>,
    section: Option<String>,
    text: String,
) -> Result<LawChunk, BusinessError> {
    let section = section.unwrap_or_default().trim().to_owned();
    let text = text.trim().to_owned();
    if !(1..=CHUNK_PAGE_MAX).contains(&page)
        || section.chars().count() > CHUNK_SECTION_MAX
        || text.is_empty()
        || text.chars().count() > CHUNK_TEXT_MAX
    {
        return Err(invalid(
            "LEGAL_REQUEST_INVALID",
            "Use smaller reviewed source text chunks.",
        ));
    }
    Ok(LawChunk {
        page,
        page_mapping: page_mapping.unwrap_or(true),
        section,
        text,
    })
}

/// Canonical official-source URL, mirroring retained `officialLawUrl`: an
/// HTTPS URL on a Thai-government host, without credentials, an explicit
/// non-default port or a fragment. The returned href adds the root slash
/// for a bare origin exactly like `URL.href`.
pub fn official_law_url(value: &str) -> Result<String, BusinessError> {
    let malformed = || invalid("LEGAL_SOURCE_URL", "Use the official source's HTTPS URL.");
    let rejected = || {
        invalid(
            "LEGAL_SOURCE_URL",
            "Use an official Thai government HTTPS source without credentials, a port or a fragment.",
        )
    };
    let value = value.trim();
    if value.contains('#') {
        return Err(rejected());
    }
    if value.is_empty() || value.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(malformed());
    }
    let rest = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("HTTPS://"))
        .ok_or_else(malformed)?;
    let authority_end = rest.find(|c| c == '/' || c == '?').unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let tail = &rest[authority_end..];
    if authority.is_empty() {
        return Err(malformed());
    }
    if authority.contains('@') {
        return Err(rejected());
    }
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => {
            if port.contains(':') {
                return Err(rejected());
            }
            (host, Some(port))
        }
        None => (authority, None),
    };
    if let Some(port) = port {
        if !port.is_empty() {
            let parsed: u16 = port.parse().map_err(|_| rejected())?;
            if parsed != 443 {
                return Err(rejected());
            }
        }
    }
    let host = host.to_ascii_lowercase();
    if host.is_empty()
        || host.ends_with('.')
        || !host.ends_with(".go.th")
        || host.bytes().any(|b| {
            !(b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'_'))
        })
        || host.split('.').any(|label| label.is_empty())
    {
        return Err(rejected());
    }
    let (path, query) = match tail.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (tail, None),
    };
    let path = if path.is_empty() { "/" } else { path };
    Ok(match query {
        Some(query) => format!("https://{host}{path}?{query}"),
        None => format!("https://{host}{path}"),
    })
}

/// Gregorian civil-from-days (Hinnant's algorithm), returning
/// `(year, month, day)` for a count of days since 1970-01-01.
#[cfg(test)]
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { y + 1 } else { y }, month, day)
}

/// Retained `bangkokSourceCheckDate`: the Bangkok (UTC+7) calendar date of
/// `now` in epoch milliseconds, or `None` before 06:00 Bangkok time.
#[cfg(test)]
pub fn bangkok_source_check_date(now_ms: i64) -> Option<String> {
    let local_ms = now_ms.checked_add(7 * 3_600_000)?;
    let days = local_ms.div_euclid(86_400_000);
    let hour = local_ms.rem_euclid(86_400_000) / 3_600_000;
    if hour < 6 {
        return None;
    }
    let (year, month, day) = civil_from_days(days);
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_carry_retained_permissions() {
        assert_eq!(
            LawCorpusAction::parse("law.source.register")
                .unwrap()
                .permission(),
            "legal.manage"
        );
        for action in [
            "law.revision.approve",
            "law.revision.retire",
            "law.applicability.approve",
            "knowledge.document.approve",
        ] {
            let parsed = LawCorpusAction::parse(action).unwrap();
            assert_eq!(parsed.permission(), "legal.approve", "{action}");
            assert!(parsed.approving(), "{action}");
        }
        assert_eq!(
            LawCorpusAction::parse("law.revision.import")
                .unwrap()
                .permission(),
            "legal.edit"
        );
        assert!(
            LawCorpusAction::parse("law.revision.retire")
                .unwrap()
                .retiring()
        );
        assert!(
            LawCorpusAction::parse("knowledge.document.import")
                .unwrap()
                .is_law()
                == false
        );
        assert!(LawCorpusAction::parse("trust.add").is_none());
    }

    #[test]
    fn chunks_trim_and_default_like_the_schema() {
        let chunk =
            normalize_chunk(2, None, Some("  Intro  ".into()), "  Body text  ".into()).unwrap();
        assert_eq!(chunk.page, 2);
        assert!(chunk.page_mapping);
        assert_eq!(chunk.section, "Intro");
        assert_eq!(chunk.text, "Body text");
        assert!(normalize_chunk(0, None, None, "x".into()).is_err());
        assert!(normalize_chunk(1, None, None, "   ".into()).is_err());
        assert!(normalize_chunk(1, None, None, "x".repeat(12_001)).is_err());
    }

    #[test]
    fn official_urls_mirror_the_retained_rule() {
        assert_eq!(
            official_law_url("https://www.moi.go.th/law").unwrap(),
            "https://www.moi.go.th/law"
        );
        assert_eq!(
            official_law_url("https://www.moi.go.th").unwrap(),
            "https://www.moi.go.th/"
        );
        assert_eq!(
            official_law_url("https://WWW.MOI.GO.TH:443/law?x=1").unwrap(),
            "https://www.moi.go.th/law?x=1"
        );
        for bad in [
            "http://www.moi.go.th/law",
            "https://user:pw@www.moi.go.th/law",
            "https://www.moi.go.th:8080/law",
            "https://www.moi.go.th/law#frag",
            "https://example.com/law",
            "https://www.moi.go.th./law",
            "not a url",
        ] {
            let error = official_law_url(bad).unwrap_err();
            assert_eq!(error.code, "LEGAL_SOURCE_URL", "{bad}");
        }
    }

    #[test]
    fn bangkok_check_date_rolls_at_six_am_local() {
        // 2026-01-01T00:00:00Z is 07:00 in Bangkok.
        assert_eq!(
            bangkok_source_check_date(1_767_225_600_000).as_deref(),
            Some("2026-01-01")
        );
        // 2026-01-01T22:00:00Z is 05:00 next day in Bangkok: too early.
        assert_eq!(
            bangkok_source_check_date(1_767_225_600_000 + 22 * 3_600_000),
            None
        );
        // 2026-01-01T23:00:00Z is 06:00 next day in Bangkok.
        assert_eq!(
            bangkok_source_check_date(1_767_225_600_000 + 23 * 3_600_000).as_deref(),
            Some("2026-01-02")
        );
    }
}

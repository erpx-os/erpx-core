//! Pure query vocabulary, presentation references and owner-owned SQL for
//! the native Marketing workspace/detail read. Every statement is a fixed
//! owner literal copied from the retained TypeScript/native read plans;
//! only scalar identities are bound.
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;

pub const MARKETING_PATH: &str = "/api/v1/holdings/{holding_slug}/marketing";

pub fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_REQUEST_INVALID",
        "Use one bounded Marketing request.",
    )
}

pub fn presentation_invalid() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_PRESENTATION_INVALID",
        "Review the saved form presentation.",
    )
}

/// Exact retained-route dispatch: no parameter (or an empty `id`, which the
/// retained route treats as absent) reads the workspace; one bounded
/// non-empty `id` reads that candidate detail. Anything else is malformed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MarketingQuery {
    Workspace,
    Detail(String),
}

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let high = bytes.get(i + 1).copied().and_then(hex);
            let low = bytes.get(i + 2).copied().and_then(hex);
            let (Some(high), Some(low)) = (high, low) else {
                return Err(request_invalid());
            };
            out.push(high * 16 + low);
            i += 3;
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| request_invalid())
}

pub fn parse_query(query: Option<&str>) -> Result<MarketingQuery, BusinessError> {
    let raw = query.unwrap_or("");
    if raw.chars().count() > 4096 {
        return Err(request_invalid());
    }
    let mut candidate_id: Option<String> = None;
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = percent_decode(name)?;
        let value = percent_decode(value)?;
        match name.as_str() {
            // An empty id is absent in the retained route; a second id is
            // malformed even when the first was empty.
            "id" if candidate_id.is_none() && !(value.is_empty() && candidate_id.is_some()) => {
                if value.is_empty() {
                    // Record presence so a duplicate id still fails closed.
                    candidate_id = Some(String::new());
                } else if value.chars().count() <= 200 && !value.chars().any(char::is_control) {
                    candidate_id = Some(value);
                } else {
                    return Err(request_invalid());
                }
            }
            _ => return Err(request_invalid()),
        }
    }
    Ok(match candidate_id {
        Some(id) if !id.is_empty() => MarketingQuery::Detail(id),
        _ => MarketingQuery::Workspace,
    })
}

/// Form presentation references inside a saved asset `configuration_json`
/// (`marketingPresentationReferences`): exact content revision, optional
/// approved creative owned by that content.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PresentationRefs {
    pub content_asset_id: Option<String>,
    pub content_version: Option<i64>,
    pub media_publication_id: Option<String>,
}

fn ref_string(
    map: &serde_json::Map<String, Value>,
    key: &str,
) -> Result<Option<String>, BusinessError> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if !value.is_empty() && value.chars().count() <= 180 => {
            Ok(Some(value.clone()))
        }
        _ => Err(presentation_invalid()),
    }
}

pub fn presentation_refs(configuration: &Value) -> Result<PresentationRefs, BusinessError> {
    let parsed;
    let map = match configuration {
        Value::String(text) => {
            parsed = serde_json::from_str::<Value>(text).map_err(|_| presentation_invalid())?;
            match &parsed {
                Value::Object(map) => map,
                _ => return Err(presentation_invalid()),
            }
        }
        Value::Object(map) => map,
        _ => return Err(presentation_invalid()),
    };
    let content_asset_id = ref_string(map, "contentAssetId")?;
    let content_version = match map.get("contentVersion") {
        None | Some(Value::Null) => None,
        Some(Value::Number(number)) => Some(
            number
                .as_i64()
                .filter(|version| *version >= 1)
                .ok_or_else(presentation_invalid)?,
        ),
        _ => return Err(presentation_invalid()),
    };
    let media_publication_id = ref_string(map, "mediaPublicationId")?;
    if content_asset_id.is_some() != content_version.is_some() {
        return Err(presentation_invalid());
    }
    if media_publication_id.is_some() && content_asset_id.is_none() {
        return Err(presentation_invalid());
    }
    Ok(PresentationRefs {
        content_asset_id,
        content_version,
        media_publication_id,
    })
}

/// Pure readiness projection (`createMarketingPresentationApplication.
/// readiness`): blockers name the missing reviewed content / approved
/// creative; preview headline/summary come from the content preview text.
pub fn render_readiness(
    refs: &PresentationRefs,
    content: Option<&Value>,
    media: Option<&Value>,
) -> Value {
    let mut blockers = Vec::new();
    if refs.content_asset_id.is_some() && content.is_none() {
        blockers.push("reviewed_content_unavailable");
    }
    if refs.media_publication_id.is_some() && media.is_none() {
        blockers.push("approved_creative_unavailable");
    }
    let preview = content
        .and_then(|row| row.get("preview_json"))
        .and_then(Value::as_str)
        .and_then(|text| serde_json::from_str::<Value>(text).ok());
    let text_field = |key: &str| {
        preview
            .as_ref()
            .and_then(|value| value.get(key))
            .and_then(Value::as_str)
            .map(|value| Value::String(value.to_owned()))
            .unwrap_or(Value::Null)
    };
    serde_json::json!({
        "ready": blockers.is_empty(),
        "blockers": blockers,
        "content": content.map(|row| serde_json::json!({
            "id": row.get("id").cloned().unwrap_or(Value::Null),
            "version": row.get("version").cloned().unwrap_or(Value::Null),
            "headline": text_field("headline"),
            "summary": text_field("summary"),
        })),
        "media": media.map(|row| serde_json::json!({
            "id": row.get("id").cloned().unwrap_or(Value::Null),
            "altText": row.get("alt_text").cloned().unwrap_or(Value::Null),
            "revision": row.get("revision").cloned().unwrap_or(Value::Null),
            "mediaType": row.get("derivative_media_type").cloned().unwrap_or(Value::Null),
        })),
    })
}

/// Retained form-provenance guard (`marketingCandidateReadFilter`, lane-40
/// `PROVENANCE_GUARD`): a captured, independently activated form revision
/// with a recorded form_submit and >=3 chars of consent evidence.
const PROVENANCE_GUARD: &str = "EXISTS(SELECT 1 FROM (\
 SELECT candidate.* FROM marketing_lead_candidates candidate\
 JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version\
 JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active'\
 JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit'\
 WHERE length(trim(candidate.consent_evidence))>=3) native_candidate\
 WHERE native_candidate.id=c.id AND native_candidate.company_id=c.company_id)";

const CANDIDATE_FROM: &str = "FROM marketing_lead_candidates c JOIN marketing_assets a ON a.id=c.form_id AND a.company_id=c.company_id";
const CANDIDATE_PROJECTION: &str = "(to_jsonb(c) || jsonb_build_object('form_name',a.name))";

/// `SELECT * FROM marketing_assets WHERE company_id=? ORDER BY updated_at DESC`
pub fn assets_sql() -> &'static str {
    "SELECT to_jsonb(a) value FROM marketing_assets a WHERE a.company_id=$1 ORDER BY a.updated_at DESC"
}

/// Workspace candidate list (lane-40 `candidate-list`), provenance-guarded
/// only under package enforcement.
pub fn candidates_sql(enforced: bool) -> String {
    let guard = if enforced { PROVENANCE_GUARD } else { "TRUE" };
    format!(
        "SELECT {CANDIDATE_PROJECTION} value {CANDIDATE_FROM} \
         WHERE c.company_id=$1 AND {guard} \
         AND ($2::text IS NULL OR c.branch_id=$2) AND ($3::text IS NULL OR c.department_id=$3) \
         ORDER BY c.updated_at DESC"
    )
}

/// Candidate detail row (lane-40 `candidate-detail`): same projection, one id.
pub fn candidate_detail_sql() -> &'static str {
    concat!(
        "SELECT ",
        "(to_jsonb(c) || jsonb_build_object('form_name',a.name))",
        " value ",
        "FROM marketing_lead_candidates c JOIN marketing_assets a ON a.id=c.form_id AND a.company_id=c.company_id",
        " WHERE c.id=$4 AND c.company_id=$1",
        " AND ($2::text IS NULL OR c.branch_id=$2) AND ($3::text IS NULL OR c.department_id=$3)"
    )
}

/// Engagement history (lane-40 `candidate-history`), company supplied by the
/// joined candidate exactly as the retained reader returns it.
pub fn history_sql() -> &'static str {
    concat!(
        "SELECT (to_jsonb(e) || jsonb_build_object('company_id',c.company_id)) value ",
        "FROM marketing_engagement_events e ",
        "JOIN marketing_lead_candidates c ON c.id=e.candidate_id AND c.company_id=$2 ",
        "WHERE e.candidate_id=$1 ORDER BY e.version"
    )
}

/// Purchased-source probe for one detail candidate
/// (`marketing-purchase-source-candidate`): the guarded candidate row in
/// the caller's branch/department scope.
pub fn candidate_source_sql() -> &'static str {
    concat!(
        "SELECT 1 FROM marketing_lead_candidates c WHERE c.id=$1 AND c.company_id=$2 ",
        "AND ($3::text IS NULL OR c.branch_id=$3) AND ($4::text IS NULL OR c.department_id=$4) AND ",
        "EXISTS(SELECT 1 FROM (",
        "SELECT candidate.* FROM marketing_lead_candidates candidate ",
        "JOIN marketing_assets form ON form.id=candidate.form_id AND form.company_id=candidate.company_id AND form.kind='form' AND form.version>=candidate.form_version ",
        "JOIN marketing_asset_events captured ON captured.asset_id=form.id AND captured.version=candidate.form_version AND captured.action='activate' AND captured.status='active' ",
        "JOIN marketing_engagement_events submission ON submission.candidate_id=candidate.id AND submission.version=1 AND submission.event_type='form_submit' ",
        "WHERE length(trim(candidate.consent_evidence))>=3",
        ") native_candidate WHERE native_candidate.id=c.id)"
    )
}

/// Attribution aggregate (lane-40 `campaign-summary`).
pub fn campaign_summary_sql(enforced: bool) -> String {
    let guard = if enforced { PROVENANCE_GUARD } else { "TRUE" };
    format!(
        "SELECT to_jsonb(x) value FROM (SELECT \
         COALESCE(NULLIF(BTRIM(c.attribution_json::jsonb->>'campaign'),''),'Unspecified') campaign,\
         COALESCE(NULLIF(BTRIM(c.attribution_json::jsonb->>'source'),''),NULLIF(BTRIM(c.attribution_json::jsonb->>'utmSource'),''),'Unspecified') source,\
         COUNT(*)::bigint captured,COUNT(*) FILTER (WHERE c.status='pending')::bigint pending,\
         COUNT(*) FILTER (WHERE c.status='handed_off')::bigint handed_off,\
         COUNT(*) FILTER (WHERE c.status='rejected')::bigint rejected\
         FROM marketing_lead_candidates c WHERE c.company_id=$1 AND {guard}\
         AND ($2::text IS NULL OR c.branch_id=$2) AND ($3::text IS NULL OR c.department_id=$3)\
         GROUP BY 1,2 ORDER BY COUNT(*) DESC,campaign,source) x"
    )
}

/// Active branch/headquarters nodes (`marketing-branches`).
pub fn branches_sql() -> &'static str {
    concat!(
        "SELECT to_jsonb(x) value FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) organization_nodes ",
        "WHERE company_id=$1 AND kind IN ('branch','headquarters') AND status='active' AND ($2::text IS NULL OR id=$2) ORDER BY display_name"
    )
}

/// Campaign ledger list (`marketing_campaigns_read`).
pub fn campaigns_sql() -> &'static str {
    "SELECT to_jsonb(x) value FROM (SELECT id,code,name,version FROM marketing_campaigns WHERE company_id=$1 ORDER BY code) x"
}

/// Unlinked posted expense journal lines (`finance_rd_marketing_expense_sources`).
pub fn cost_sources_sql() -> &'static str {
    concat!(
        "SELECT to_jsonb(x) value FROM (SELECT l.id source_line_id,j.journal_number,j.entry_date,j.currency,",
        "acc.code account_code,acc.name account_name,l.description,l.debit_minor::text debit_minor ",
        "FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id ",
        "JOIN finance_accounts acc ON acc.id=l.account_id AND acc.company_id=j.company_id ",
        "WHERE j.company_id=$1 AND j.status='posted' AND acc.category='expense' AND l.debit_minor>l.credit_minor ",
        "AND NOT EXISTS(SELECT 1 FROM (SELECT \"id\",\"company_id\",\"campaign_id\",\"journal_line_id\",\"evidence\",\"reviewed_by\",\"created_at\" FROM marketing_campaign_costs) c WHERE c.journal_line_id=l.id) ",
        "ORDER BY j.entry_date DESC,j.journal_number DESC,l.ordinal LIMIT 200) x"
    )
}

/// Reviewed content row at the exact referenced revision (lane-40
/// `form-content-row-v2`).
pub fn form_content_sql() -> &'static str {
    concat!(
        "SELECT (jsonb_build_object('id',a.id,'version',a.version,'preview_json',a.preview_json,'company_id',a.company_id)) value ",
        "FROM marketing_assets a ",
        "WHERE a.id=$2 AND a.company_id=$1 AND a.version=$3 AND a.kind='content' AND a.status='active'"
    )
}

/// Approved creative for the referenced publication
/// (`RD_FILES_MARKETING_CREATIVE`); binds publication, publication, company, content.
pub fn creative_sql() -> &'static str {
    concat!(
        "SELECT to_jsonb(x) value FROM (SELECT p.id,p.alt_text,p.revision,p.derivative_media_type ",
        "FROM attachment_publications p WHERE p.id=$1 AND EXISTS(SELECT 1 FROM attachment_publications p ",
        "JOIN attachment_links l ON l.id=p.source_link_id AND l.state='bound' ",
        "JOIN attachment_sets s ON s.id=l.set_id AND s.company_id=p.company_id AND s.state='bound' ",
        "JOIN attachments a ON a.id=l.attachment_id AND a.company_id=p.company_id AND a.source_state='available' ",
        "WHERE p.id=$2 AND p.company_id=$3 AND p.state='approved' AND p.target_type='marketing_asset' AND p.target_id=$4 ",
        "AND s.target_type=p.target_type AND s.target_id=p.target_id AND s.purpose_key='creative')) x"
    )
}

/// Approved publications for one content asset
/// (`RD_FILES_PUBLICATION_LIST_APPROVED` with the workspace target).
pub fn publications_sql() -> &'static str {
    concat!(
        "SELECT to_jsonb(x) value FROM (SELECT id,source_link_id,target_type,target_id,derivative_media_type,derivative_checksum_sha256,derivative_bytes,alt_text,ordinal,revision,state,created_by,created_at,approved_by,approved_at,revoked_by,revoked_at,revocation_reason ",
        "FROM attachment_publications publication WHERE company_id=$1 AND target_type='marketing_asset' AND target_id=$2 ",
        "AND EXISTS(SELECT 1 FROM attachment_links link JOIN attachment_sets set_row ON set_row.id=link.set_id ",
        "WHERE link.id=publication.source_link_id AND set_row.company_id=publication.company_id) ",
        "AND state='approved' ORDER BY ordinal,revision,id) x"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_is_the_shared_handler_route() {
        assert_eq!(MARKETING_PATH, "/api/v1/holdings/{holding_slug}/marketing");
    }

    #[test]
    fn query_dispatch_matches_the_retained_route() {
        assert_eq!(parse_query(None).unwrap(), MarketingQuery::Workspace);
        assert_eq!(parse_query(Some("")).unwrap(), MarketingQuery::Workspace);
        assert_eq!(parse_query(Some("id=")).unwrap(), MarketingQuery::Workspace);
        assert_eq!(
            parse_query(Some("id=candidate%2D1")).unwrap(),
            MarketingQuery::Detail("candidate-1".into())
        );
        for raw in ["view=x", "id=a&id=b", "id=%zz", "id=a&view=x"] {
            assert_eq!(
                parse_query(Some(raw)).unwrap_err().code,
                "MARKETING_REQUEST_INVALID",
                "{raw}"
            );
        }
    }

    #[test]
    fn presentation_refs_require_exact_content_revision() {
        let refs = presentation_refs(&serde_json::json!({
            "contentAssetId": "content-1", "contentVersion": 2, "mediaPublicationId": "pub-1"
        }))
        .unwrap();
        assert_eq!(refs.content_version, Some(2));
        assert_eq!(
            presentation_refs(&serde_json::json!({"contentAssetId": "content-1"}))
                .unwrap_err()
                .code,
            "MARKETING_PRESENTATION_INVALID"
        );
        assert_eq!(
            presentation_refs(&serde_json::json!({"mediaPublicationId": "pub-1"}))
                .unwrap_err()
                .code,
            "MARKETING_PRESENTATION_INVALID"
        );
        // String configurations (the retained text column shape) parse too.
        let refs = presentation_refs(&serde_json::Value::String(
            r#"{"contentAssetId":"content-1","contentVersion":1}"#.into(),
        ))
        .unwrap();
        assert_eq!(refs.content_asset_id.as_deref(), Some("content-1"));
    }

    #[test]
    fn readiness_names_blockers_and_projects_preview() {
        let refs = PresentationRefs {
            content_asset_id: Some("content-1".into()),
            content_version: Some(1),
            media_publication_id: Some("pub-1".into()),
        };
        let blocked = render_readiness(&refs, None, None);
        assert_eq!(blocked["ready"], false);
        assert_eq!(
            blocked["blockers"],
            serde_json::json!([
                "reviewed_content_unavailable",
                "approved_creative_unavailable"
            ])
        );
        let content = serde_json::json!({
            "id": "content-1", "version": 1,
            "preview_json": r#"{"headline":"Launch","summary":"Soon"}"#
        });
        let media = serde_json::json!({
            "id": "pub-1", "alt_text": "Hero", "revision": 3, "derivative_media_type": "image/png"
        });
        let ready = render_readiness(&refs, Some(&content), Some(&media));
        assert_eq!(ready["ready"], true);
        assert_eq!(ready["content"]["headline"], "Launch");
        assert_eq!(ready["media"]["altText"], "Hero");
        assert_eq!(ready["media"]["mediaType"], "image/png");
    }

    #[test]
    fn statements_are_fixed_owner_sql_with_bounded_placeholders() {
        assert!(assets_sql().contains("ORDER BY a.updated_at DESC"));
        assert!(candidates_sql(false).contains("AND TRUE"));
        assert!(candidates_sql(true).contains("marketing_asset_events captured"));
        assert!(candidate_detail_sql().contains("c.id=$4"));
        assert!(history_sql().contains("ORDER BY e.version"));
        assert!(campaign_summary_sql(false).contains("'Unspecified'"));
        assert!(campaigns_sql().contains("ORDER BY code"));
        assert!(cost_sources_sql().contains("LIMIT 200"));
        assert!(form_content_sql().contains("a.version=$3"));
        assert!(creative_sql().contains("p.target_id=$4"));
        assert!(publications_sql().contains("state='approved'"));
        let owned = [
            candidates_sql(true),
            campaign_summary_sql(true),
            assets_sql().to_owned(),
            candidate_detail_sql().to_owned(),
            history_sql().to_owned(),
            branches_sql().to_owned(),
            campaigns_sql().to_owned(),
            cost_sources_sql().to_owned(),
            form_content_sql().to_owned(),
            creative_sql().to_owned(),
            publications_sql().to_owned(),
        ];
        for sql in &owned {
            assert!(!sql.contains('?'), "no caller SQL placeholders: {sql}");
        }
    }
}

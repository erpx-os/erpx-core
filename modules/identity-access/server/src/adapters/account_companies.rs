//! Eligible Company choices require a live native Holding account, not a
//! preselected Company or a serialized account/grant list supplied by Next.
use super::{
    account_work_roles::lock_account_work_roles, holding_work_context::HoldingAccountScope,
};
use erpx_organization_server::public::{PgOrganizationReader, read_company_context};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sqlx::PgConnection;
type Error = PgTransactionError<BusinessError>;
#[derive(Clone, Debug, serde::Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
pub struct AccountCompanyChoice {
    pub id: String,
    pub slug: String,
    pub name: String,
}
/// Picker bound mirrored by the retained TS consumer, which rejects a
/// Company selection longer than 256 and duplicate Company ids. The SQL
/// below fetches at most one extra row (LIMIT 257) to detect the overflow.
/// The consumer also rejects any id or slug failing its `text` rule
/// (non-empty, at most 8192 UTF-8 bytes); `name` only needs to be a string,
/// which a Rust `String` always is. The organization slug reaches this file
/// unvalidated, so the producer must not emit a choice the consumer rejects.
const MAX_COMPANY_CHOICES: usize = 256;
fn exceeds_choice_bound(count: usize) -> bool {
    count > MAX_COMPANY_CHOICES
}
const MAX_CONSUMER_TEXT_BYTES: usize = 8192;
fn consumer_text(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_CONSUMER_TEXT_BYTES
}
fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "ACCOUNT_COMPANIES_UNAVAILABLE",
        "The Company selection is unavailable.",
    )
    .into()
}
fn consumer_rejects(choices: &[AccountCompanyChoice]) -> bool {
    if exceeds_choice_bound(choices.len()) {
        return true;
    }
    let mut ids = std::collections::HashSet::new();
    choices.iter().any(|choice| {
        !consumer_text(&choice.id)
            || !consumer_text(&choice.slug)
            || !ids.insert(choice.id.as_str())
    })
}
fn too_many_choices() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "ACCOUNT_COMPANIES_UNAVAILABLE",
        "The Company selection exceeds this bounded read.",
    )
    .into()
}
fn sort_choices(choices: &mut Vec<AccountCompanyChoice>) {
    choices.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
}
pub async fn lock_account_company_sources(c: &mut PgConnection) -> Result<(), Error> {
    lock_account_work_roles(c, false).await
}
pub async fn read_account_companies(
    c: &mut PgConnection,
    account: &HoldingAccountScope,
    now: i64,
) -> Result<Vec<AccountCompanyChoice>, Error> {
    account.require_current(c, now).await?;
    // This is the original Company-picker rule: current Holding-scoped grants,
    // current published Holding scope and a current principal. Branch-only grants
    // do not silently expose the whole Company in a Company picker.
    let companies:Vec<String>=sqlx::query_scalar("SELECT DISTINCT a.company_id FROM assignments a WHERE a.user_id=$1 AND a.scope_kind='holding' AND a.revoked_at IS NULL AND a.valid_from<=$2 AND a.valid_until>$2 AND iam_assignment_active(a.id,$2) AND iam_principal_active(a.user_id,a.company_id,$2) AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions r WHERE r.session_id=$3 AND r.user_id=a.user_id AND r.company_id=a.company_id) AND EXISTS(SELECT 1 FROM iam_roles role JOIN iam_role_revisions revision ON revision.company_id=role.company_id AND revision.role_id=role.id AND revision.revision=role.published_revision WHERE role.id=a.role AND role.company_id IN('*',a.company_id) AND role.status='active' AND revision.scopes_json @> '[\"holding\"]'::jsonb) ORDER BY a.company_id LIMIT 257")
 .bind(account.user_id().as_str()).bind(now).bind(account.session_id().as_str()).fetch_all(&mut *c).await?;
    if exceeds_choice_bound(companies.len()) {
        return Err(too_many_choices());
    }
    let mut choices = Vec::new();
    for company in companies {
        let id = CompanyId::new(company)?;
        let context = read_company_context(
            &mut PgOrganizationReader::new(account.holding_id().clone(), c),
            &id,
        )
        .await;
        match context {
            Ok(context) => {
                let n = context.company();
                choices.push(AccountCompanyChoice {
                    id: id.as_str().into(),
                    slug: n.slug.clone(),
                    name: n.display_name.clone(),
                });
            }
            Err(Error::Business(e)) if e.kind == FailureKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    sort_choices(&mut choices);
    if consumer_rejects(&choices) {
        return Err(unavailable());
    }
    account.require_current(c, now).await?;
    Ok(choices)
}

#[cfg(test)]
mod tests {
    use super::{
        AccountCompanyChoice, consumer_rejects, consumer_text, exceeds_choice_bound, sort_choices,
        too_many_choices, unavailable,
    };
    use erpx_platform_shared_server::public::FailureKind;

    fn choice(id: &str, name: &str) -> AccountCompanyChoice {
        AccountCompanyChoice {
            id: id.into(),
            slug: format!("{id}-slug"),
            name: name.into(),
        }
    }

    /// Retained TS consumer bound: at most 256 Companies; 257 overflows.
    #[test]
    fn choice_bound_matches_retained_ts_consumer() {
        assert!(!exceeds_choice_bound(0));
        assert!(!exceeds_choice_bound(256));
        assert!(exceeds_choice_bound(257));
    }

    #[test]
    fn overflow_error_keeps_code_and_kind() {
        let super::Error::Business(error) = too_many_choices() else {
            panic!("expected business error");
        };
        assert_eq!(error.code, "ACCOUNT_COMPANIES_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    /// Picker order is display name, then Company id as tie-break. An empty
    /// name is still a string choice, matching the TS consumer validation.
    #[test]
    fn choices_sort_by_name_then_id() {
        let mut choices = vec![
            choice("c-2", "Beta"),
            choice("c-1", "Beta"),
            choice("c-3", "alpha"),
            choice("c-0", ""),
        ];
        sort_choices(&mut choices);
        let ids: Vec<&str> = choices.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["c-0", "c-1", "c-2", "c-3"]);
    }

    /// Wire shape is exactly the fields the retained TS consumer reads.
    #[test]
    fn choice_serializes_id_slug_name_only() {
        let value = serde_json::to_value(choice("c-1", "Acme")).unwrap();
        assert_eq!(
            value,
            serde_json::json!({"id": "c-1", "slug": "c-1-slug", "name": "Acme"})
        );
    }

    /// Retained TS `text(v)`: non-empty and at most 8192 UTF-8 bytes, so a
    /// multi-byte character counts by bytes, not by characters.
    #[test]
    fn consumer_text_matches_retained_ts_byte_bound() {
        assert!(!consumer_text(""));
        assert!(consumer_text("a"));
        assert!(consumer_text(&"a".repeat(8192)));
        assert!(!consumer_text(&"a".repeat(8193)));
        assert!(consumer_text(&"é".repeat(4096)));
        assert!(!consumer_text(&format!("{}a", "é".repeat(4096))));
    }

    /// Retained TS consumer rejects duplicate Company ids, an empty or
    /// oversized slug, and an empty id; the producer must reject them first
    /// instead of emitting a response the consumer refuses whole.
    #[test]
    fn consumer_rejects_duplicates_and_invalid_id_or_slug() {
        assert!(!consumer_rejects(&[choice("c-1", "Acme")]));
        assert!(consumer_rejects(&[
            choice("c-1", "Acme"),
            choice("c-1", "Other"),
        ]));
        let mut empty_slug = choice("c-1", "Acme");
        empty_slug.slug.clear();
        assert!(consumer_rejects(&[empty_slug]));
        let mut long_slug = choice("c-1", "Acme");
        long_slug.slug = "s".repeat(8193);
        assert!(consumer_rejects(&[long_slug]));
        let mut empty_id = choice("c-1", "Acme");
        empty_id.id.clear();
        assert!(consumer_rejects(&[empty_id]));
    }

    /// `name` is only a TS string check: empty is accepted. The final-list
    /// bound mirrors the consumer check as a backstop to the SQL pre-check.
    #[test]
    fn consumer_accepts_empty_name_and_enforces_final_bound() {
        assert!(!consumer_rejects(&[choice("c-0", "")]));
        let at_bound: Vec<AccountCompanyChoice> = (0..256)
            .map(|index| choice(&format!("c-{index}"), "Acme"))
            .collect();
        assert!(!consumer_rejects(&at_bound));
        let over_bound: Vec<AccountCompanyChoice> = (0..257)
            .map(|index| choice(&format!("c-{index}"), "Acme"))
            .collect();
        assert!(consumer_rejects(&over_bound));
    }

    #[test]
    fn unavailable_error_keeps_code_and_kind() {
        let super::Error::Business(error) = unavailable() else {
            panic!("expected business error");
        };
        assert_eq!(error.code, "ACCOUNT_COMPANIES_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }
}

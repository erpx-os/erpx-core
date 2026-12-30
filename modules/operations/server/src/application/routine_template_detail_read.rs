//! Application port and handler for the native routine-template detail read.
//! No SQL is executed here: the owner reader executes the statement and the
//! composition scope port supplies only owner-owned static predicates.

use crate::application::routine_template_read::{TemplateScope, TemplateScopeFragment};
use crate::domain::routine_template_detail_read::validate_template_id;
use crate::domain::routine_template_read::{MAX_ID_BYTES, TemplateActor, TemplateRow, validate_identity};
use erpx_platform_shared_server::public::BusinessError;
use std::{future::Future, pin::Pin, sync::Arc};

pub type TemplateDetailFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner reader port. Implementations are the only layer allowed to execute
/// the routine-template detail statement.
pub trait TemplateDetailRead: Send + Sync {
    fn detail<'a>(
        &'a self,
        company: &'a str,
        id: &'a str,
        scope: TemplateScopeFragment,
    ) -> TemplateDetailFuture<'a, Option<TemplateRow>>;
}

/// Default detail scope: the canonical visibility rule (published, creator,
/// or active holding-owner assignment) for the detail bind order ($1 id,
/// $2 company, $3 creator, $4 assignment). Composition may supply an
/// equivalent scope; a bare `TRUE` scope must never mount this read.
#[derive(Clone, Copy, Default)]
pub struct TemplateDetailVisibilityScope;

impl TemplateScope for TemplateDetailVisibilityScope {
    fn fragment(&self, actor: &TemplateActor) -> TemplateScopeFragment {
        TemplateScopeFragment {
            predicate: "(t.published=1 OR t.creator_user_id=$3 OR EXISTS(SELECT 1 FROM assignments a WHERE a.id=$4 AND a.company_id=t.company_id AND a.revoked_at IS NULL AND a.role='holding_owner' AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)))".to_owned(),
            binds: vec![actor.user_id.clone(), actor.assignment_id.clone()],
        }
    }
}

/// Validation and response assembly stay in the application layer; the axum
/// handler only transports the resulting row.
#[derive(Clone)]
pub struct TemplateDetailHandler {
    reader: Arc<dyn TemplateDetailRead>,
    scope: Arc<dyn TemplateScope>,
}

impl TemplateDetailHandler {
    pub fn new(reader: Arc<dyn TemplateDetailRead>, scope: Arc<dyn TemplateScope>) -> Self {
        Self { reader, scope }
    }

    pub fn with_trusted_scope(reader: Arc<dyn TemplateDetailRead>) -> Self {
        Self::new(reader, Arc::new(TemplateDetailVisibilityScope))
    }

    pub fn detail<'a>(
        &'a self,
        actor: &'a TemplateActor,
        id: &'a str,
    ) -> TemplateDetailFuture<'a, Option<TemplateRow>> {
        let company = actor.company_id.clone();
        let id = id.to_owned();
        Box::pin(async move {
            validate_identity(&company, "company")?;
            validate_identity(&actor.user_id, "user")?;
            validate_identity(&actor.assignment_id, "assignment")?;
            validate_template_id(&id)?;
            let scope = self.scope.fragment(actor);
            if scope.predicate.is_empty()
                || scope.predicate.chars().count() > 4096
                || !scope
                    .predicate
                    .bytes()
                    .all(|byte| byte.is_ascii_graphic() || byte == b' ' || byte == b'\n')
            {
                return Err(BusinessError::invalid(
                    "OPERATIONS_ROUTINE_SCOPE_INVALID",
                    "Use one bounded Operations read scope.",
                ));
            }
            if scope.binds.len() > 32
                || scope
                    .binds
                    .iter()
                    .any(|value| value.is_empty() || value.chars().count() > MAX_ID_BYTES)
            {
                return Err(BusinessError::invalid(
                    "OPERATIONS_ROUTINE_SCOPE_INVALID",
                    "Use bounded Operations scope values.",
                ));
            }
            self.reader.detail(&company, &id, scope).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_routines_detail_read::render_detail_sql;
    use crate::application::routine_template_read::{TemplateScope, TemplateScopeFragment};

    #[derive(Clone)]
    struct Probe;

    impl TemplateDetailRead for Probe {
        fn detail<'a>(
            &'a self,
            company: &'a str,
            id: &'a str,
            scope: TemplateScopeFragment,
        ) -> TemplateDetailFuture<'a, Option<TemplateRow>> {
            let company = company.to_owned();
            let id = id.to_owned();
            Box::pin(async move {
                assert_eq!(scope.predicate, "(t.published=1 OR t.creator_user_id=$3 OR EXISTS(SELECT 1 FROM assignments a WHERE a.id=$4 AND a.company_id=t.company_id AND a.revoked_at IS NULL AND a.role='holding_owner' AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)))");
                assert_eq!(scope.binds, vec!["user-1".to_owned(), "assign-1".to_owned()]);
                let sql = render_detail_sql(&scope.predicate);
                assert_eq!(sql.matches("$1").count(), 1);
                assert!(sql.contains("t.creator_user_id=$3"));
                assert!(sql.contains("a.id=$4"));
                Ok(Some(TemplateRow {
                    id,
                    title: "Weekly close".into(),
                    description: String::new(),
                    company_id: company,
                    branch_id: None,
                    department_id: None,
                    creator_user_id: "u-1".into(),
                    assignee_user_id: "u-2".into(),
                    project_id: None,
                    start_approvers_json: "[]".into(),
                    completion_approvers_json: "[]".into(),
                    published: 1,
                    version: 2,
                    created_at: 100,
                    updated_at: 200,
                }))
            })
        }
    }

    fn actor() -> TemplateActor {
        TemplateActor {
            company_id: "acme:001".into(),
            user_id: "user-1".into(),
            assignment_id: "assign-1".into(),
            revision: 7,
            assignment_version: 3,
        }
    }

    #[test]
    fn visibility_scope_binds_creator_then_assignment() {
        let scope = TemplateDetailVisibilityScope.fragment(&actor());
        assert!(scope.predicate.contains("t.published=1"));
        assert!(scope.predicate.contains("t.creator_user_id=$3"));
        assert!(scope.predicate.contains("a.id=$4"));
        assert!(scope.predicate.contains("a.role='holding_owner'"));
        assert_eq!(scope.binds, vec!["user-1".to_owned(), "assign-1".to_owned()]);
    }

    #[tokio::test]
    async fn handler_validates_actor_and_template_id_before_delegating() {
        let handler = TemplateDetailHandler::with_trusted_scope(Arc::new(Probe));
        assert!(handler.detail(&actor(), "routine-1").await.unwrap().is_some());
        assert!(handler.detail(&actor(), "bad id").await.is_err());
        let mut bad = actor();
        bad.company_id = String::new();
        assert!(handler.detail(&bad, "routine-1").await.is_err());
    }
}

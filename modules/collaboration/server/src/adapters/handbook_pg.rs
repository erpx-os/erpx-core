use crate::adapters::command_ledger::{self, fingerprint, source_changed};
use crate::adapters::handbook::{
    CurrentHandbookEffects, apply_plan, lock_handbook_sources, read_article, read_settings_version,
    retain_effects,
};
use crate::application::handbook::HandbookUnit;
use crate::domain::handbook::{
    ArticleAction, ArticleSnapshot, AuthorizedHandbookActor, Change, OwnerPlan, Receipt,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CommandKey, CompanyId, FailureKind, UserId,
};
use serde_json::Value;
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

fn changed() -> Error {
    source_changed(
        "HANDBOOK_SOURCE_CHANGED",
        "The original handbook source or current editor authority changed.",
    )
}

fn membership_required() -> Error {
    BusinessError::new(
        FailureKind::Forbidden,
        "MEMBERSHIP_REQUIRED",
        "Current company membership is required.",
    )
    .into()
}

fn article_not_found() -> Error {
    BusinessError::new(FailureKind::NotFound, "ARTICLE_NOT_FOUND", "Article not found.").into()
}

#[derive(Clone, Debug)]
pub struct HandbookScope {
    pub company_id: CompanyId,
    pub user_id: UserId,
    pub assignment_id: AssignmentId,
    pub assignment_version: i64,
    pub is_owner: bool,
    pub now: i64,
}

impl HandbookScope {
    pub fn new(
        company_id: impl Into<String>,
        user_id: impl Into<String>,
        assignment_id: impl Into<String>,
        is_owner: bool,
        now: i64,
    ) -> Result<Self, BusinessError> {
        Ok(Self {
            company_id: CompanyId::new(company_id)?,
            user_id: UserId::new(user_id)?,
            assignment_id: AssignmentId::new(assignment_id)?,
            assignment_version: 0,
            is_owner,
            now,
        })
    }

    pub fn actor(&self, is_editor: bool) -> AuthorizedHandbookActor {
        AuthorizedHandbookActor {
            user_id: self.user_id.as_str().to_owned(),
            company_id: self.company_id.as_str().to_owned(),
            can_read: true,
            can_edit: self.is_owner || is_editor,
            can_manage_editors: self.is_owner,
        }
    }
}

pub struct PgHandbookUnit<'c> {
    connection: &'c mut PgConnection,
    scope: HandbookScope,
    key: CommandKey,
    actor: Option<AuthorizedHandbookActor>,
    retained: Option<CurrentHandbookEffects>,
    locked: bool,
    operation: Option<&'static str>,
    record: Option<String>,
    request: Option<String>,
}

impl<'c> PgHandbookUnit<'c> {
    pub fn new(connection: &'c mut PgConnection, scope: HandbookScope, key: CommandKey) -> Self {
        Self {
            connection,
            scope,
            key,
            actor: None,
            retained: None,
            locked: false,
            operation: None,
            record: None,
            request: None,
        }
    }

    fn operation(change: &Change) -> &'static str {
        match change {
            Change::CreateArticle { .. } => "handbook.article.create",
            Change::UpdateArticle { .. } => "handbook.article.update",
            Change::ArticleAction { action, .. } => match action {
                ArticleAction::Publish => "handbook.article.publish",
                ArticleAction::Archive => "handbook.article.archive",
                ArticleAction::Restore => "handbook.article.restore",
            },
            Change::SetEditor { .. } => "handbook.editor.update",
        }
    }

    fn record(key: &CommandKey, change: &Change) -> String {
        match change {
            Change::CreateArticle { .. } => format!("article-{}", key.as_str()),
            Change::UpdateArticle { id, .. } | Change::ArticleAction { id, .. } => id.clone(),
            Change::SetEditor { user_id, .. } => user_id.clone(),
        }
    }

    fn decode(value: &Value) -> Result<Receipt, Error> {
        let status = match value.get("status").and_then(Value::as_str) {
            Some("draft") => "draft",
            Some("published") => "published",
            Some("archived") => "archived",
            Some("restored") => "restored",
            Some("active") => "active",
            Some("inactive") => "inactive",
            _ => return Err(changed()),
        };
        let id = value
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .ok_or_else(changed)?;
        let version = value
            .get("version")
            .and_then(Value::as_i64)
            .filter(|version| *version > 0)
            .ok_or_else(changed)?;
        let revision = value
            .get("revision")
            .and_then(Value::as_i64)
            .filter(|revision| *revision >= 0)
            .ok_or_else(changed)?;
        Ok(Receipt {
            id: id.to_owned(),
            version,
            revision,
            status,
        })
    }

    async fn verify_authority(&mut self) -> Result<AuthorizedHandbookActor, Error> {
        command_ledger::require_serializable(self.connection, "HANDBOOK_SERIALIZABLE_REQUIRED")
            .await?;
        if !self.locked {
            lock_handbook_sources(&mut *self.connection).await?;
            self.locked = true;
        }
        let row = sqlx::query(
            "SELECT a.version FROM assignments a \
             WHERE a.id=$1 AND a.company_id=$2 AND a.user_id=$3 AND a.revoked_at IS NULL \
             AND a.valid_from<=$4 AND a.valid_until>$4 \
             AND iam_assignment_active(a.id,$4) AND iam_principal_active(a.user_id,a.company_id,$4)",
        )
        .bind(self.scope.assignment_id.as_str())
        .bind(self.scope.company_id.as_str())
        .bind(self.scope.user_id.as_str())
        .bind(self.scope.now)
        .fetch_optional(&mut *self.connection)
        .await?;
        let Some(row) = row else {
            return Err(membership_required());
        };
        let version: i64 = row.try_get(0)?;
        if self.scope.assignment_version > 0 && version != self.scope.assignment_version {
            return Err(changed());
        }
        let is_editor = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM handbook_editors WHERE company_id=$1 AND user_id=$2)",
        )
        .bind(self.scope.company_id.as_str())
        .bind(self.scope.user_id.as_str())
        .fetch_one(&mut *self.connection)
        .await?;
        let actor = self.scope.actor(is_editor);
        self.actor = Some(actor.clone());
        Ok(actor)
    }
}

impl HandbookUnit for PgHandbookUnit<'_> {
    type Error = Error;

    async fn authorize(
        &mut self,
        _access: crate::application::handbook::Access,
    ) -> Result<AuthorizedHandbookActor, Error> {
        if let Some(actor) = &self.actor {
            return Ok(actor.clone());
        }
        self.verify_authority().await
    }

    async fn replay(&mut self, change: &Change) -> Result<Option<Receipt>, Error> {
        let actor = self.verify_authority().await?;
        let operation = Self::operation(change);
        let record = Self::record(&self.key, change);
        let request = fingerprint(operation, change);
        let value = command_ledger::replay(
            &mut *self.connection,
            self.key.as_str(),
            operation,
            actor.user_id.as_str(),
            &record,
            &request,
            actor.company_id.as_str(),
        )
        .await?;
        self.operation = Some(operation);
        self.record = Some(record);
        self.request = Some(request);
        match value {
            Some(value) => Ok(Some(Self::decode(&value)?)),
            None => Ok(None),
        }
    }

    async fn article(&mut self, id: &str) -> Result<ArticleSnapshot, Error> {
        self.verify_authority().await?;
        read_article(&mut *self.connection, &self.scope.company_id, id)
            .await?
            .ok_or_else(article_not_found)
    }

    async fn settings_version(&mut self) -> Result<i64, Error> {
        self.verify_authority().await?;
        read_settings_version(&mut *self.connection, &self.scope.company_id).await
    }

    async fn is_company_member(&mut self, user_id: &str) -> Result<bool, Error> {
        self.verify_authority().await?;
        Ok(sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=$1 AND a.user_id=$2 \
             AND a.revoked_at IS NULL AND a.valid_from<=$3 AND a.valid_until>$3 \
             AND iam_assignment_active(a.id,$3) AND iam_principal_active(a.user_id,a.company_id,$3))",
        )
        .bind(self.scope.company_id.as_str())
        .bind(user_id)
        .bind(self.scope.now)
        .fetch_one(&mut *self.connection)
        .await?)
    }

    async fn apply(
        &mut self,
        actor: &AuthorizedHandbookActor,
        key: &CommandKey,
        plan: OwnerPlan,
    ) -> Result<Receipt, Error> {
        let current = self.verify_authority().await?;
        if actor.user_id != current.user_id
            || actor.company_id != current.company_id
            || actor.can_read != current.can_read
            || actor.can_edit != current.can_edit
            || actor.can_manage_editors != current.can_manage_editors
            || key.as_str() != self.key.as_str()
        {
            return Err(changed());
        }
        let operation = self.operation.ok_or_else(changed)?;
        let request = self.request.clone().ok_or_else(changed)?;
        let receipt = apply_plan(
            &mut *self.connection,
            actor,
            key,
            &plan,
            self.scope.now,
        )
        .await?;
        let retained = retain_effects(
            &mut *self.connection,
            actor,
            key,
            &plan,
            &receipt,
            self.scope.now,
        )
        .await?;
        let record_type = if matches!(plan, OwnerPlan::SetEditor { .. }) {
            "handbook_editor"
        } else {
            "handbook_article"
        };
        let value = serde_json::to_value(&receipt).map_err(|_| changed())?;
        command_ledger::write_ledger(
            &mut *self.connection,
            command_ledger::LedgerRows {
                key: key.as_str(),
                operation,
                actor: actor.user_id.as_str(),
                company: actor.company_id.as_str(),
                assignment: self.scope.assignment_id.as_str(),
                record_id: &receipt.id,
                record_version: receipt.version,
                fingerprint: &request,
                result: &value,
                record_type,
                purpose: "handbook",
                event_type: operation,
                now: self.scope.now,
            },
        )
        .await?;
        self.retained = Some(retained);
        Ok(receipt)
    }

    async fn flush_deferred(&mut self) -> Result<(), Error> {
        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }

    async fn require_unit_current(&mut self) -> Result<(), Error> {
        let actor = self.verify_authority().await?;
        if let Some(retained) = &self.retained {
            retained.require_current(&mut *self.connection).await?;
        }
        let operation = self.operation.ok_or_else(changed)?;
        let record = self.record.clone().ok_or_else(changed)?;
        let request = self.request.clone().ok_or_else(changed)?;
        let value = command_ledger::replay(
            &mut *self.connection,
            self.key.as_str(),
            operation,
            actor.user_id.as_str(),
            &record,
            &request,
            actor.company_id.as_str(),
        )
        .await?;
        if value.is_none() {
            return Err(changed());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::handbook::Category;

    fn scope(is_owner: bool) -> HandbookScope {
        HandbookScope::new("company-1", "user-1", "assignment-1", is_owner, 42).unwrap()
    }

    #[test]
    fn scope_rejects_empty_tenant_identity() {
        assert!(HandbookScope::new("", "user-1", "assignment-1", false, 1).is_err());
        assert!(HandbookScope::new("company-1", "", "assignment-1", false, 1).is_err());
        assert!(HandbookScope::new("company-1", "user-1", "", false, 1).is_err());
    }

    #[test]
    fn actor_derives_editor_and_owner_rights() {
        let plain = scope(false).actor(false);
        assert!(plain.can_read);
        assert!(!plain.can_edit);
        assert!(!plain.can_manage_editors);
        let editor = scope(false).actor(true);
        assert!(editor.can_edit);
        assert!(!editor.can_manage_editors);
        let owner = scope(true).actor(false);
        assert!(owner.can_edit);
        assert!(owner.can_manage_editors);
        assert_eq!(owner.user_id, "user-1");
        assert_eq!(owner.company_id, "company-1");
    }

    #[test]
    fn operation_and_record_bind_every_change() {
        let key = CommandKey::new("handbook-key-0001").unwrap();
        let create = Change::CreateArticle {
            title: "Policy".into(),
            category: Category::Policy,
            body: "Body".into(),
        };
        assert_eq!(PgHandbookUnit::operation(&create), "handbook.article.create");
        assert_eq!(
            PgHandbookUnit::record(&key, &create),
            "article-handbook-key-0001"
        );
        let update = Change::UpdateArticle {
            id: "article-1".into(),
            expected_version: 2,
            title: "Policy".into(),
            category: Category::Policy,
            body: "Body".into(),
        };
        assert_eq!(PgHandbookUnit::operation(&update), "handbook.article.update");
        assert_eq!(PgHandbookUnit::record(&key, &update), "article-1");
        for (action, operation) in [
            (ArticleAction::Publish, "handbook.article.publish"),
            (ArticleAction::Archive, "handbook.article.archive"),
            (ArticleAction::Restore, "handbook.article.restore"),
        ] {
            let change = Change::ArticleAction {
                id: "article-1".into(),
                expected_version: 2,
                action,
            };
            assert_eq!(PgHandbookUnit::operation(&change), operation);
            assert_eq!(PgHandbookUnit::record(&key, &change), "article-1");
        }
        let editor = Change::SetEditor {
            user_id: "user-2".into(),
            active: true,
            expected_version: 0,
        };
        assert_eq!(PgHandbookUnit::operation(&editor), "handbook.editor.update");
        assert_eq!(PgHandbookUnit::record(&key, &editor), "user-2");
    }

    #[test]
    fn receipt_decode_accepts_only_closed_statuses() {
        let value = serde_json::json!({"id":"article-1","version":2,"revision":1,"status":"draft"});
        let receipt = PgHandbookUnit::decode(&value).unwrap();
        assert_eq!(
            receipt,
            Receipt {
                id: "article-1".into(),
                version: 2,
                revision: 1,
                status: "draft",
            }
        );
        for bad in [
            serde_json::json!({"id":"","version":1,"revision":0,"status":"draft"}),
            serde_json::json!({"id":"a","version":0,"revision":0,"status":"draft"}),
            serde_json::json!({"id":"a","version":1,"revision":-1,"status":"draft"}),
            serde_json::json!({"id":"a","version":1,"revision":0,"status":"bogus"}),
            serde_json::json!({"id":"a","version":1,"revision":0}),
        ] {
            assert!(PgHandbookUnit::decode(&bad).is_err());
        }
        for status in ["published", "archived", "restored", "active", "inactive"] {
            let value =
                serde_json::json!({"id":"a","version":1,"revision":0,"status":status});
            assert!(PgHandbookUnit::decode(&value).is_ok());
        }
    }

    #[test]
    fn fingerprint_is_deterministic_per_operation() {
        let change = Change::CreateArticle {
            title: "Policy".into(),
            category: Category::Policy,
            body: "Body".into(),
        };
        let first = fingerprint("handbook.article.create", &change);
        let second = fingerprint("handbook.article.create", &change);
        assert_eq!(first, second);
        assert_ne!(first, fingerprint("handbook.article.update", &change));
    }
}

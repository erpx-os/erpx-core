//! Postgres execution for the retained beta catch-all paths.
//!
//! `policy`/`usage` reuse the `beta_settings` owner reader, `invites` and
//! `feedback` reuse the `native_lane_34` owner readers, and the feedback
//! insert is the byte-identical statement the owner-write adapter already
//! executes for `me_beta_feedback_insert`. Cross-owner facts delegate to
//! composition ports; a missing port fails closed with its own
//! `*_PORT_UNAVAILABLE` code instead of inventing facts.
use crate::adapters::beta_catchall::application::{
    BetaBillingLinkPort, BetaBillingPort, BetaCatchallBackend, BetaCatchallFuture, BetaFilesPort,
    BetaInvitationIamPort, BetaInvitationMailPort, BetaInvitationRequest, BetaReportsPort,
};
use crate::adapters::beta_catchall::domain::{
    assemble_settings, billing_link_port_unavailable, billing_port_unavailable, branch_capacity,
    branch_unavailable, files_port_unavailable, invitation_iam_port_unavailable,
    invitation_mail_port_unavailable, legacy_checkout_disabled, member_capacity, member_exists,
    reports_port_unavailable, unavailable, validate_billing_link,
};
use crate::adapters::beta_settings::postgres::PgBetaSettingsQuery;
use crate::adapters::native_lane_34::application::{load as load_feedback, load_invitations};
use crate::adapters::native_lane_34::postgres::{PgBetaFeedbackQuery, PgBetaInvitationQuery};
use crate::adapters::native_owner_guard_sql::{ME_GD_BETA_BRANCH_CAPACITY, guard_statement};
use crate::adapters::native_owner_read_sql::{ME_RD_BETA_TEAM_CAPACITY, read_statement};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::Row;
use std::sync::Arc;

const FEEDBACK_INSERT_SQL: &str =
    "INSERT INTO beta_feedback(id,company_id,actor_id,body,created_at) VALUES($1,$2,$3,$4,$5)";

/// Organization registry kind `beta_branch_insert` (`?` form there,
/// translated here): binds `[id, slug, name, company, parent, branch]`.
const BRANCH_INSERT_SQL: &str = "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES($1,'branch',$2,$3,$4,$5,$6) ON CONFLICT DO NOTHING";
/// Organization registry kind `beta_department_insert`: binds
/// `[id, parent, company, branch]`.
const DEPARTMENT_INSERT_SQL: &str = "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES($1,'department','team','Team',$2,$3,$4) ON CONFLICT DO NOTHING";
/// Organization registry kind `org_read_branch_active` (`?` form there).
const BRANCH_ACTIVE_SQL: &str = "SELECT 1 FROM organization_nodes WHERE id=$1 AND company_id=$2 AND kind='branch' AND status='active'";
/// People Payroll registry kind
/// `people_payroll_rd_beta_invitation_existing_member`.
const EXISTING_MEMBER_SQL: &str =
    "SELECT 1 FROM hr_people WHERE company_id=$1 AND lower(email)=$2 AND user_id IS NOT NULL";
/// Manage ERPX owner-write kind `me_beta_invitation_insert`.
const INVITATION_INSERT_SQL: &str = "INSERT INTO beta_team_invitations(id,email,branch_id,invited_by,token_hash,expires_at,created_at,role) VALUES($1,$2,$3,$4,$5,$6,$7,$8)";
/// Identity registry kind `w_2e5c080fd56b` (`?` form there): binds
/// `[now, user, company]`.
const REVOKE_ASSIGNMENTS_SQL: &str = "UPDATE assignments SET revoked_at=$1,version=version+1 WHERE user_id=$2 AND company_id=$3 AND revoked_at IS NULL";
/// Manage ERPX owner-write kind `me_beta_membership_delete`.
const MEMBERSHIP_DELETE_SQL: &str = "DELETE FROM beta_members WHERE user_id=$1";
const BRANCH_EXISTS_SQL: &str = "SELECT 1 FROM organization_nodes WHERE id=$1 AND company_id=$2";

/// Translate the registry `?` placeholder form to positional `$N`.
/// Registry literals carry no `?` inside string literals.
fn dollar_form(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut rest = sql;
    let mut index = 1_usize;
    while let Some(at) = rest.find('?') {
        out.push_str(&rest[..at]);
        out.push('$');
        out.push_str(&index.to_string());
        rest = &rest[at + 1..];
        index += 1;
    }
    out.push_str(rest);
    out
}

fn tx_result<T>(result: Result<T, PgTransactionError<BusinessError>>) -> Result<T, BusinessError> {
    result.map_err(|error| match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    })
}

#[derive(Clone)]
pub struct PgBetaCatchallBackend {
    pool: DatabasePool,
    files: Option<Arc<dyn BetaFilesPort>>,
    reports: Option<Arc<dyn BetaReportsPort>>,
    billing: Option<Arc<dyn BetaBillingPort>>,
    billing_link: Option<Arc<dyn BetaBillingLinkPort>>,
    invitation_iam: Option<Arc<dyn BetaInvitationIamPort>>,
    invitation_mail: Option<Arc<dyn BetaInvitationMailPort>>,
}

impl PgBetaCatchallBackend {
    /// Manage-erpx facts only: settings fails closed on the first absent
    /// cross-owner port, feedback insert works standalone.
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pool,
            files: None,
            reports: None,
            billing: None,
            billing_link: None,
            invitation_iam: None,
            invitation_mail: None,
        }
    }

    /// Full settings assembly with every cross-owner port bound by
    /// composition from its owner crate.
    pub fn with_ports(
        pool: DatabasePool,
        files: Arc<dyn BetaFilesPort>,
        reports: Arc<dyn BetaReportsPort>,
        billing: Arc<dyn BetaBillingPort>,
    ) -> Self {
        Self {
            pool,
            files: Some(files),
            reports: Some(reports),
            billing: Some(billing),
            billing_link: None,
            invitation_iam: None,
            invitation_mail: None,
        }
    }

    /// Bind the identity IAM and invitation mail ports. Without both,
    /// `create_invitation` fails closed before any write; branch and
    /// revoke execute owner-locally (see module docs for the dropped
    /// workflow-commit receipt/guard machinery).
    pub fn with_invitation_ports(
        mut self,
        iam: Arc<dyn BetaInvitationIamPort>,
        mail: Arc<dyn BetaInvitationMailPort>,
    ) -> Self {
        self.invitation_iam = Some(iam);
        self.invitation_mail = Some(mail);
        self
    }

    /// Bind the billing-owner Stripe link port. Without it, `portal`
    /// billing links fail closed; the `checkout` refusal executes
    /// owner-locally regardless (it precedes every billing-owner read
    /// in TS).
    pub fn with_billing_link_port(mut self, link: Arc<dyn BetaBillingLinkPort>) -> Self {
        self.billing_link = Some(link);
        self
    }
}

impl BetaCatchallBackend for PgBetaCatchallBackend {
    fn settings<'a>(
        &'a self,
        company: &'a str,
        _user: &'a str,
        holding_id: &'a str,
        month: &'a str,
    ) -> BetaCatchallFuture<'a, Value> {
        Box::pin(async move {
            let facts = crate::adapters::beta_settings::application::load(
                &PgBetaSettingsQuery::new(self.pool.clone()),
                company,
                month,
            )
            .await?;
            let invites =
                load_invitations(&PgBetaInvitationQuery::new(self.pool.clone()), company).await?;
            let feedback_page =
                load_feedback(&PgBetaFeedbackQuery::new(self.pool.clone()), company).await?;
            let files = match &self.files {
                Some(port) => port.storage(company).await?,
                None => return Err(files_port_unavailable()),
            };
            let reports = match &self.reports {
                Some(port) => port.reports(company).await?,
                None => return Err(reports_port_unavailable()),
            };
            let billing = match &self.billing {
                Some(port) => port.billing_status(holding_id).await?,
                None => return Err(billing_port_unavailable()),
            };
            assemble_settings(
                facts,
                files,
                invites.items,
                feedback_page.items,
                reports,
                billing,
            )
        })
    }

    fn insert_feedback<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        key: &'a str,
        body: &'a str,
        now_ms: i64,
    ) -> BetaCatchallFuture<'a, String> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = company.to_owned();
        let user = user.to_owned();
        let key = key.to_owned();
        let body = body.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let user = user.clone();
                let key = key.clone();
                let body = body.clone();
                Box::pin(async move {
                    sqlx::query(FEEDBACK_INSERT_SQL)
                        .bind(key.as_str())
                        .bind(company.as_str())
                        .bind(user.as_str())
                        .bind(body.as_str())
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    Ok(key)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }

    fn create_branch<'a>(
        &'a self,
        company: &'a str,
        _user: &'a str,
        key: &'a str,
        name: &'a str,
    ) -> BetaCatchallFuture<'a, Value> {
        let id = format!("branch-{key}");
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = company.to_owned();
        let name = name.to_owned();
        Box::pin(async move {
            let predicate = guard_statement(ME_GD_BETA_BRANCH_CAPACITY)
                .map(|statement| format!("SELECT {}", dollar_form(statement.sql)))
                .ok_or_else(unavailable)?;
            let id_for_tx = id.clone();
            tx_result(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    let name = name.clone();
                    let id = id_for_tx.clone();
                    let predicate = predicate.clone();
                    Box::pin(async move {
                        // Replay: TS commit returns the stored result
                        // before guard evaluation; the `{id}` result is
                        // reconstructible from the key alone.
                        let seen = sqlx::query(BRANCH_EXISTS_SQL)
                            .bind(id.as_str())
                            .bind(company.as_str())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        if seen.is_some() {
                            return Ok(json!({"id": id}));
                        }
                        let row = sqlx::query_with(
                            sqlx::AssertSqlSafe(predicate),
                            sqlx::postgres::PgArguments::default(),
                        )
                        .bind(company.as_str())
                        .bind(company.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                        let ok = row
                            .as_ref()
                            .map(|row| row.try_get::<Option<bool>, _>(0).map_err(|_| unavailable()))
                            .transpose()?;
                        if ok.flatten() != Some(true) {
                            return Err(branch_capacity().into());
                        }
                        let department = format!("department-{id}");
                        sqlx::query(BRANCH_INSERT_SQL)
                            .bind(id.as_str())
                            .bind(id.as_str())
                            .bind(name.as_str())
                            .bind(company.as_str())
                            .bind(company.as_str())
                            .bind(id.as_str())
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        sqlx::query(DEPARTMENT_INSERT_SQL)
                            .bind(department.as_str())
                            .bind(id.as_str())
                            .bind(company.as_str())
                            .bind(id.as_str())
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        Ok(json!({"id": id}))
                    })
                })
                .await,
            )
        })
    }

    fn create_invitation<'a>(
        &'a self,
        invitation: BetaInvitationRequest<'a>,
    ) -> BetaCatchallFuture<'a, Value> {
        let BetaInvitationRequest {
            company,
            user,
            holding_id,
            holding_slug,
            key,
            email,
            branch_id,
            role,
            now_ms,
        } = invitation;
        let iam = self.invitation_iam.clone();
        let mail = self.invitation_mail.clone();
        let iam_missing = self.invitation_iam.is_none();
        let pool = self.pool.clone();
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = company.to_owned();
        let user = user.to_owned();
        let holding_id = holding_id.to_owned();
        let holding_slug = holding_slug.to_owned();
        let key = key.to_owned();
        let email = email.to_owned();
        let branch_id = branch_id.to_owned();
        let role = role.to_owned();
        Box::pin(async move {
            let (Some(iam), Some(mail)) = (iam, mail) else {
                return Err(if iam_missing {
                    invitation_iam_port_unavailable()
                } else {
                    invitation_mail_port_unavailable()
                });
            };
            let material = mail.join_material(&holding_id, &holding_slug, &key).await?;
            if material.token_hash.is_empty()
                || material.token_hash.chars().count() > 128
                || !material.url.starts_with("https://")
            {
                return Err(unavailable());
            }
            let invitation_id = format!("invite-{key}");
            let capacity_sql = read_statement(ME_RD_BETA_TEAM_CAPACITY)
                .map(|statement| statement.sql)
                .ok_or_else(unavailable)?;
            let read_company = company.clone();
            let read_branch = branch_id.clone();
            let read_email = email.clone();
            tx_result(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = read_company.clone();
                    let branch_id = read_branch.clone();
                    let email = read_email.clone();
                    Box::pin(async move {
                        let row = sqlx::query(capacity_sql)
                            .bind(company.as_str())
                            .bind(now_ms)
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        let ok = row
                            .as_ref()
                            .map(|row| {
                                row.try_get::<Option<bool>, _>("ok")
                                    .map_err(|_| unavailable())
                            })
                            .transpose()?;
                        if ok.flatten() != Some(true) {
                            return Err(member_capacity().into());
                        }
                        let branch = sqlx::query(BRANCH_ACTIVE_SQL)
                            .bind(branch_id.as_str())
                            .bind(company.as_str())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        if branch.is_none() {
                            return Err(branch_unavailable().into());
                        }
                        let existing = sqlx::query(EXISTING_MEMBER_SQL)
                            .bind(company.as_str())
                            .bind(email.as_str())
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        if existing.is_some() {
                            return Err(member_exists().into());
                        }
                        Ok(())
                    })
                })
                .await,
            )?;
            iam.validate(&company, &user, &invitation_id, &email, &branch_id, &role)
                .await?;
            let expires_at = now_ms + 7 * 86_400_000;
            let insert_unit = PgUnitOfWork::new(pool.clone());
            let insert_user = user.clone();
            let insert_email = email.clone();
            let insert_branch = branch_id.clone();
            let insert_role = role.clone();
            let insert_id = invitation_id.clone();
            let token_hash = material.token_hash.clone();
            tx_result(
                insert_unit
                    .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                        let insert_id = insert_id.clone();
                        let insert_email = insert_email.clone();
                        let insert_branch = insert_branch.clone();
                        let insert_user = insert_user.clone();
                        let token_hash = token_hash.clone();
                        let insert_role = insert_role.clone();
                        Box::pin(async move {
                            sqlx::query(INVITATION_INSERT_SQL)
                                .bind(insert_id.as_str())
                                .bind(insert_email.as_str())
                                .bind(insert_branch.as_str())
                                .bind(insert_user.as_str())
                                .bind(token_hash.as_str())
                                .bind(expires_at)
                                .bind(now_ms)
                                .bind(insert_role.as_str())
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?;
                            Ok(())
                        })
                    })
                    .await,
            )?;
            let review = iam
                .review(&company, &user, &invitation_id, &email, &branch_id, &role)
                .await?;
            let mail_key = format!("beta-invite-{holding_id}-{key}");
            mail.send_invitation(&email, &material.url, &mail_key, &holding_id, &holding_slug)
                .await?;
            let Value::Object(mut object) = review else {
                return Err(unavailable());
            };
            object.insert("invitationId".into(), Value::String(invitation_id));
            Ok(Value::Object(object))
        })
    }

    fn revoke_member<'a>(
        &'a self,
        company: &'a str,
        _user: &'a str,
        _key: &'a str,
        target: &'a str,
        now_ms: i64,
    ) -> BetaCatchallFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = company.to_owned();
        let target = target.to_owned();
        Box::pin(async move {
            tx_result(
                unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    let target = target.clone();
                    Box::pin(async move {
                        sqlx::query(REVOKE_ASSIGNMENTS_SQL)
                            .bind(now_ms)
                            .bind(target.as_str())
                            .bind(company.as_str())
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        sqlx::query(MEMBERSHIP_DELETE_SQL)
                            .bind(target.as_str())
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        Ok(json!({"id": target}))
                    })
                })
                .await,
            )
        })
    }

    fn create_billing_link<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        holding_id: &'a str,
        slug: &'a str,
        action: &'a str,
    ) -> BetaCatchallFuture<'a, Value> {
        let link = self.billing_link.clone();
        Box::pin(async move {
            // TS `billingLink` first statement: checkout is refused
            // before the customer row, Stripe calls, or (owner-locally)
            // the port-presence check.
            if action == "checkout" {
                return Err(legacy_checkout_disabled());
            }
            let Some(link) = link else {
                return Err(billing_link_port_unavailable());
            };
            let result = link
                .billing_link(company, user, holding_id, slug, action)
                .await?;
            validate_billing_link(&result)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::dollar_form;
    use crate::adapters::native_owner_guard_sql::{ME_GD_BETA_BRANCH_CAPACITY, guard_statement};
    use crate::adapters::native_owner_read_sql::{ME_RD_BETA_TEAM_CAPACITY, read_statement};

    #[test]
    fn dollar_form_translates_registry_placeholders() {
        assert_eq!(dollar_form("a?b?c"), "a$1b$2c");
        assert_eq!(dollar_form("no binds"), "no binds");
        let guard = guard_statement(ME_GD_BETA_BRANCH_CAPACITY).expect("branch guard");
        let translated = dollar_form(guard.sql);
        assert!(!translated.contains('?'));
        assert_eq!(translated.matches('$').count(), 2);
        let capacity = read_statement(ME_RD_BETA_TEAM_CAPACITY).expect("capacity read");
        assert_eq!(dollar_form(capacity.sql), capacity.sql);
    }
}

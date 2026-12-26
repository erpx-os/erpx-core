//! Bare-workspace PostgreSQL reads for `GET /pms` (exact path).
//!
//! Executes the frozen owner statements from [`super::native_read_sql`]
//! (the retired TS literals with `?` placeholders, numbered here to
//! `$1..$n` in order) on the caller's serializable unit, with the exact
//! positional binds the retained TS adapters used. No statement is taken
//! from the wire; an unknown kind or arity mismatch fails closed.
use crate::adapters::native_read_sql::{
    PMS_RD_ALL_RECORDS, PMS_RD_BOOKING_EMAILS, PMS_RD_CALENDAR_RECORDS, PMS_RD_CHARGE_CORRECTIONS,
    PMS_RD_CONFIGURATION_RECORDS, PMS_RD_DASHBOARD_RECORDS, PMS_RD_DOCUMENTS,
    PMS_RD_GUEST_ACCOUNT_SUMS, PMS_RD_OPERATION_RELATED_RECORDS, PMS_RD_OPERATIONS_PAGE,
    PMS_RD_PMS_CHOICES, PMS_RD_PMS_CHOICES_BLOCK, PMS_RD_RECORD_DETAIL,
    PMS_RD_REFUND_DETAIL_RECEIPTS, PMS_RD_SECTION_PAGE, PMS_RD_SECTION_RELATED_RECORDS,
    PMS_RD_STRIPE_PAYMENTS_PROPERTY, PMS_RD_STRIPE_REFUNDS_PROPERTY, PMS_RD_TRANSFER_REQUESTS,
    read_statement,
};
use crate::adapters::room_board::{record_row, serializable};
use crate::application::pms_workspace::{
    PmsOperationsPage, PmsWorkspaceCrossOwner, PmsWorkspaceData, PmsWorkspaceOps,
    PmsWorkspaceRepository, PmsWorkspaceSection, pms_workspace,
};
use crate::application::room_board::{PmsBoardEntitlementPort, PmsBoardFuture, PmsStaffDirectory};
use crate::domain::pms_workspace::{
    PmsWorkspaceChoicesKind, PmsWorkspaceListSection, PmsWorkspaceSelection, read_invalid,
};
use crate::domain::room_board::{PmsBoardActor, PmsBoardSetup, PmsPropertyRow, PmsRecord};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Map, Value};
use sqlx::{AssertSqlSafe, Column, PgConnection, Row, postgres::PgRow};

type Error = PgTransactionError<BusinessError>;

/// Numbered Postgres form of one frozen `?` statement. The registry tests
/// pin `?` count to `bind_count` for every kind used here, so sequential
/// numbering is exact; any drift fails closed via [`plan`].
pub(crate) fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut next = 1usize;
    for ch in sql.chars() {
        if ch == '?' {
            out.push('$');
            out.push_str(&next.to_string());
            next += 1;
        } else {
            out.push(ch);
        }
    }
    out
}

fn plan(kind: &str) -> Result<String, Error> {
    let statement = read_statement(kind).ok_or_else(|| Error::from(read_invalid()))?;
    if statement.sql.matches('?').count() != statement.bind_count {
        return Err(read_invalid().into());
    }
    Ok(numbered(statement.sql))
}

/// Generic JSON row for companion sections (documents, transfers, …).
/// Column kinds narrow in order: jsonb value, text, bigint, double,
/// boolean; an undecodable column fails the read closed.
fn row_value(row: &PgRow) -> Result<Value, Error> {
    let mut map = Map::new();
    for column in row.columns() {
        let name = column.name().to_owned();
        let index = column.ordinal();
        let value = if let Ok(Some(v)) = row.try_get::<Option<Value>, _>(index) {
            v
        } else if let Ok(Some(v)) = row.try_get::<Option<String>, _>(index) {
            Value::String(v)
        } else if let Ok(Some(v)) = row.try_get::<Option<i64>, _>(index) {
            Value::from(v)
        } else if let Ok(Some(v)) = row.try_get::<Option<f64>, _>(index) {
            match serde_json::Number::from_f64(v) {
                Some(number) => Value::Number(number),
                None => return Err(read_invalid().into()),
            }
        } else if let Ok(Some(v)) = row.try_get::<Option<bool>, _>(index) {
            Value::from(v)
        } else if row
            .try_get::<Option<Value>, _>(index)
            .map_err(Error::from)?
            .is_none()
            && row
                .try_get::<Option<String>, _>(index)
                .map_err(Error::from)?
                .is_none()
        {
            Value::Null
        } else {
            return Err(read_invalid().into());
        };
        map.insert(name, value);
    }
    Ok(Value::Object(map))
}

/// One typed positional bind. Text binds stay text (the frozen SQL casts
/// `::jsonb` where JSON is expected); JSON-encoded `Value` binds would
/// quote plain text parameters.
enum Bind {
    Text(String),
    OptText(Option<String>),
    Bool(bool),
    Int(i64),
}

fn text(value: &str) -> Bind {
    Bind::Text(value.to_owned())
}

async fn value_rows(c: &mut PgConnection, kind: &str, binds: &[Bind]) -> Result<Vec<Value>, Error> {
    let rows = fetch_rows(c, kind, binds).await?;
    rows.iter().map(row_value).collect()
}

async fn record_rows(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Bind],
) -> Result<Vec<PmsRecord>, Error> {
    let rows = fetch_rows(c, kind, binds).await?;
    rows.iter().map(record_row).collect()
}

async fn id_rows(c: &mut PgConnection, kind: &str, binds: &[Bind]) -> Result<Vec<String>, Error> {
    let rows = fetch_rows(c, kind, binds).await?;
    rows.iter()
        .map(|row| row.try_get::<String, _>(0).map_err(Error::from))
        .collect()
}

async fn fetch_rows(c: &mut PgConnection, kind: &str, binds: &[Bind]) -> Result<Vec<PgRow>, Error> {
    let sql = plan(kind)?;
    let mut query = sqlx::query(AssertSqlSafe(sql.as_str()));
    for bind in binds {
        query = match bind {
            Bind::Text(value) => query.bind(value),
            Bind::OptText(value) => query.bind(value),
            Bind::Bool(value) => query.bind(value),
            Bind::Int(value) => query.bind(value),
        };
    }
    Ok(query.fetch_all(&mut *c).await?)
}

/// Same share locks as the mounted room board, plus `pms_documents` for
/// the workspace document section (front-desk precedent).
pub async fn lock_workspace_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query("LOCK TABLE pms_properties,pms_records,pms_documents IN SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}

const PAGE_SIZE: usize = 50;

fn page_ids(rows: Vec<String>) -> (Vec<String>, bool) {
    let has_next = rows.len() > PAGE_SIZE;
    (rows.into_iter().take(PAGE_SIZE).collect(), has_next)
}

async fn has_stays(c: &mut PgConnection, property_id: &str) -> Result<bool, Error> {
    serializable(c).await?;
    let present: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM pms_records WHERE property_id=$1 AND kind='stay')",
    )
    .bind(property_id)
    .fetch_one(&mut *c)
    .await?;
    Ok(present)
}

async fn setup_facts_row(c: &mut PgConnection, property_id: &str) -> Result<PmsBoardSetup, Error> {
    serializable(c).await?;
    let row = sqlx::query(
        "SELECT EXISTS(SELECT 1 FROM pms_records WHERE property_id=$1 AND kind='room_type') has_room_types, \
         EXISTS(SELECT 1 FROM pms_records WHERE property_id=$1 AND kind='room' AND data_json::jsonb->>'active'='true') has_active_rooms, \
         EXISTS(SELECT 1 FROM pms_records WHERE property_id=$1 AND kind='rate' AND data_json::jsonb->>'active'='true') has_active_rates",
    )
    .bind(property_id)
    .fetch_one(&mut *c)
    .await?;
    Ok(PmsBoardSetup {
        has_room_types: row.try_get("has_room_types")?,
        has_active_rooms: row.try_get("has_active_rooms")?,
        has_active_rates: row.try_get("has_active_rates")?,
    })
}

/// SQL repository adapter bound to the caller's retained serializable unit.
pub struct PgPmsWorkspaceRead<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgPmsWorkspaceRead<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }
}

impl PmsWorkspaceRepository for PgPmsWorkspaceRead<'_> {
    type Error = Error;

    fn properties<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
    ) -> PmsBoardFuture<'a, Vec<PmsPropertyRow>, Self::Error> {
        Box::pin(async move {
            crate::adapters::room_board::read_room_properties(
                self.connection,
                company_id,
                branch_id,
            )
            .await
        })
    }

    fn dashboard<'a>(
        &'a mut self,
        property_id: &'a str,
        business_date: &'a str,
    ) -> PmsBoardFuture<'a, (Vec<PmsRecord>, bool), Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            let binds = [
                text(property_id),
                text(business_date),
                text(business_date),
                text(property_id),
            ];
            let records = record_rows(self.connection, PMS_RD_DASHBOARD_RECORDS, &binds).await?;
            let present = has_stays(self.connection, property_id).await?;
            Ok((records, present))
        })
    }

    fn operations<'a>(
        &'a mut self,
        ops: &'a PmsWorkspaceOps<'a>,
    ) -> PmsBoardFuture<'a, PmsOperationsPage, Self::Error> {
        let PmsWorkspaceOps {
            property_id,
            business_date,
            kind,
            status,
            q,
            from,
            to,
            page,
            selected_id,
        } = *ops;
        Box::pin(async move {
            serializable(self.connection).await?;
            let offset = i64::from(page) * PAGE_SIZE as i64;
            let binds = [
                text(property_id),
                text(kind),
                text(status),
                text(status),
                text(status),
                text(business_date),
                text(status),
                text(business_date),
                text(status),
                text(to),
                text(from),
                text(to),
                text(from),
                text(q),
                text(q),
                Bind::Int(offset),
            ];
            let rows = id_rows(self.connection, PMS_RD_OPERATIONS_PAGE, &binds).await?;
            let (ids, has_next) = page_ids(rows);
            let mut seeds = ids.clone();
            if let Some(selected) = selected_id {
                seeds.push(selected.to_owned());
            }
            let seeds_json =
                serde_json::to_string(&seeds).map_err(|_| Error::from(read_invalid()))?;
            let related_binds = [
                text(property_id),
                text(&seeds_json),
                text(property_id),
                text(property_id),
                text(property_id),
            ];
            let records = record_rows(
                self.connection,
                PMS_RD_OPERATION_RELATED_RECORDS,
                &related_binds,
            )
            .await?;
            Ok(PmsOperationsPage {
                records,
                ids,
                has_next,
                from: from.to_owned(),
                to: to.to_owned(),
            })
        })
    }

    fn section<'a>(
        &'a mut self,
        query: &'a PmsWorkspaceSection<'a>,
    ) -> PmsBoardFuture<'a, PmsOperationsPage, Self::Error> {
        let PmsWorkspaceSection {
            property_id,
            business_date,
            section,
            kind,
            status,
            q,
            building,
            floor,
            type_id,
            from,
            to,
            page,
            selected_id,
        } = *query;
        Box::pin(async move {
            serializable(self.connection).await?;
            let offset = i64::from(page) * PAGE_SIZE as i64;
            let binds = [
                text(property_id),
                text(kind),
                text(status),
                text(status),
                text(q),
                text(q),
                text(building),
                text(building),
                text(floor),
                text(floor),
                text(type_id),
                text(type_id),
                text(from),
                text(to),
                Bind::Int(offset),
            ];
            let rows = id_rows(self.connection, PMS_RD_SECTION_PAGE, &binds).await?;
            let (ids, has_next) = page_ids(rows);
            let mut seeds = ids.clone();
            if let Some(selected) = selected_id {
                seeds.push(selected.to_owned());
            }
            let seeds_json =
                serde_json::to_string(&seeds).map_err(|_| Error::from(read_invalid()))?;
            // Retained `sectionRelatedRecords` binds (29): root sections are
            // never rooms/housekeeping, so roomView binds stay false.
            let inventory_view = section == PmsWorkspaceListSection::Inventory;
            let night_view = section == PmsWorkspaceListSection::NightAudit;
            let guest_accounts = section == PmsWorkspaceListSection::GuestAccounts;
            let related_binds = [
                text(property_id),
                text(&seeds_json),
                text(property_id),
                text(property_id),
                text(property_id),
                Bind::Bool(false),
                Bind::Bool(inventory_view),
                Bind::Bool(night_view),
                text(business_date),
                text(property_id),
                Bind::Bool(false),
                text(property_id),
                Bind::Bool(inventory_view),
                text(from),
                text(to),
                text(from),
                text(to),
                text(property_id),
                Bind::Bool(inventory_view),
                Bind::Bool(inventory_view),
                text(property_id),
                Bind::Bool(false),
                Bind::Bool(night_view),
                Bind::Bool(false),
                Bind::Bool(false),
                Bind::Bool(guest_accounts),
                Bind::Bool(night_view),
                Bind::Bool(night_view),
                text(property_id),
            ];
            let records = record_rows(
                self.connection,
                PMS_RD_SECTION_RELATED_RECORDS,
                &related_binds,
            )
            .await?;
            Ok(PmsOperationsPage {
                records,
                ids,
                has_next,
                from: from.to_owned(),
                to: to.to_owned(),
            })
        })
    }

    fn choices<'a>(
        &'a mut self,
        property_id: &'a str,
        kind: PmsWorkspaceChoicesKind,
        q: &'a str,
        selected_id: Option<&'a str>,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            let (statement_kind, kind_text) = match kind {
                PmsWorkspaceChoicesKind::Block => (PMS_RD_PMS_CHOICES_BLOCK, "block"),
                PmsWorkspaceChoicesKind::Guest => (PMS_RD_PMS_CHOICES, "guest"),
            };
            let selected = selected_id.unwrap_or_default();
            let binds = [
                text(property_id),
                text(kind_text),
                text(q),
                text(q),
                text(property_id),
                text(kind_text),
                text(selected),
            ];
            record_rows(self.connection, statement_kind, &binds).await
        })
    }

    fn calendar<'a>(
        &'a mut self,
        property_id: &'a str,
        from: &'a str,
        to: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            let binds = [
                text(property_id),
                text(to),
                text(from),
                text(to),
                text(from),
                text(to),
                text(from),
            ];
            record_rows(self.connection, PMS_RD_CALENDAR_RECORDS, &binds).await
        })
    }

    fn detail<'a>(
        &'a mut self,
        property_id: &'a str,
        id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            let binds = [text(property_id), text(id), text(property_id)];
            record_rows(self.connection, PMS_RD_RECORD_DETAIL, &binds).await
        })
    }

    fn configuration<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            let binds = [text(property_id), text(property_id)];
            record_rows(self.connection, PMS_RD_CONFIGURATION_RECORDS, &binds).await
        })
    }

    fn all_records<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<PmsRecord>, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            let binds = [text(property_id)];
            record_rows(self.connection, PMS_RD_ALL_RECORDS, &binds).await
        })
    }

    fn setup_facts<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, PmsBoardSetup, Self::Error> {
        Box::pin(async move { setup_facts_row(self.connection, property_id).await })
    }

    fn documents<'a>(
        &'a mut self,
        property_id: &'a str,
        account_ids: Option<Vec<String>>,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            let membership = match &account_ids {
                Some(ids) => {
                    Some(serde_json::to_string(ids).map_err(|_| Error::from(read_invalid()))?)
                }
                None => None,
            };
            let binds = [
                text(property_id),
                Bind::OptText(membership.clone()),
                Bind::OptText(membership),
            ];
            value_rows(self.connection, PMS_RD_DOCUMENTS, &binds).await
        })
    }

    fn transfer_requests<'a>(
        &'a mut self,
        company_id: &'a str,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            let binds = [text(company_id), text(property_id)];
            value_rows(self.connection, PMS_RD_TRANSFER_REQUESTS, &binds).await
        })
    }

    fn charge_corrections<'a>(
        &'a mut self,
        company_id: &'a str,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            // Root route is never front mode and passes no extra fact ids.
            let binds = [text(company_id), text(property_id)];
            value_rows(self.connection, PMS_RD_CHARGE_CORRECTIONS, &binds).await
        })
    }

    fn booking_emails<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            let binds = [text(property_id)];
            value_rows(self.connection, PMS_RD_BOOKING_EMAILS, &binds).await
        })
    }

    fn stripe_payments<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            let binds = [text(property_id)];
            value_rows(self.connection, PMS_RD_STRIPE_PAYMENTS_PROPERTY, &binds).await
        })
    }

    fn counter_refunds<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            let binds = [text(property_id)];
            value_rows(self.connection, PMS_RD_STRIPE_REFUNDS_PROPERTY, &binds).await
        })
    }

    fn booking_refunds<'a>(
        &'a mut self,
        company_id: &'a str,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<serde_json::Value>, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            let binds = [text(company_id), text(property_id)];
            value_rows(self.connection, PMS_RD_REFUND_DETAIL_RECEIPTS, &binds).await
        })
    }

    fn guest_account_sums<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, serde_json::Value, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            let binds = [text(property_id)];
            let mut rows = value_rows(self.connection, PMS_RD_GUEST_ACCOUNT_SUMS, &binds).await?;
            Ok(rows
                .pop()
                .unwrap_or_else(|| serde_json::json!({"due": 0, "advance": 0, "deposit": 0})))
        })
    }
}

/// Bare-workspace read on the caller's authorizer-bound unit: lock the
/// workspace sources, then run the owner use case against
/// [`PgPmsWorkspaceRead`]. Composition supplies the actor, beta flag and
/// the cross-owner / staff / entitlement ports resolved behind its
/// authorizer; this helper owns no session or scope.
pub struct PmsWorkspaceReadRequest<'a, X, S, E> {
    pub beta: bool,
    pub selection: &'a PmsWorkspaceSelection,
    pub cross_owner: &'a mut X,
    pub staff_directory: &'a mut S,
    pub entitlement: &'a mut E,
    pub now: i64,
}

pub async fn read_pms_workspace<X, S, E>(
    connection: &mut PgConnection,
    actor: &PmsBoardActor,
    request: PmsWorkspaceReadRequest<'_, X, S, E>,
) -> Result<PmsWorkspaceData, Error>
where
    X: PmsWorkspaceCrossOwner<Error = BusinessError>,
    S: PmsStaffDirectory<Error = BusinessError>,
    E: PmsBoardEntitlementPort<Error = BusinessError>,
{
    let PmsWorkspaceReadRequest {
        beta,
        selection,
        cross_owner,
        staff_directory,
        entitlement,
        now,
    } = request;
    lock_workspace_sources(connection).await?;
    let mut repository = PgPmsWorkspaceRead::new(connection);
    pms_workspace(
        actor,
        beta,
        selection,
        &mut repository,
        cross_owner,
        staff_directory,
        entitlement,
        now,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbered_placeholders_are_sequential() {
        assert_eq!(
            numbered("SELECT ? , ?::jsonb , ?"),
            "SELECT $1 , $2::jsonb , $3"
        );
        assert_eq!(numbered("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn every_workspace_statement_plans_with_exact_arity() {
        for (kind, binds) in [
            (PMS_RD_ALL_RECORDS, 1),
            (PMS_RD_CONFIGURATION_RECORDS, 2),
            (PMS_RD_DASHBOARD_RECORDS, 4),
            (PMS_RD_CALENDAR_RECORDS, 7),
            (PMS_RD_RECORD_DETAIL, 3),
            (PMS_RD_PMS_CHOICES, 7),
            (PMS_RD_PMS_CHOICES_BLOCK, 7),
            (PMS_RD_OPERATIONS_PAGE, 16),
            (PMS_RD_OPERATION_RELATED_RECORDS, 5),
            (PMS_RD_SECTION_PAGE, 15),
            (PMS_RD_SECTION_RELATED_RECORDS, 29),
            (PMS_RD_DOCUMENTS, 3),
            (PMS_RD_TRANSFER_REQUESTS, 2),
            (PMS_RD_CHARGE_CORRECTIONS, 2),
            (PMS_RD_BOOKING_EMAILS, 1),
            (PMS_RD_STRIPE_PAYMENTS_PROPERTY, 1),
            (PMS_RD_STRIPE_REFUNDS_PROPERTY, 1),
            (PMS_RD_REFUND_DETAIL_RECEIPTS, 2),
            (PMS_RD_GUEST_ACCOUNT_SUMS, 1),
        ] {
            let statement = read_statement(kind).expect("workspace statement");
            assert_eq!(statement.bind_count, binds, "{kind}");
            let sql = plan(kind).expect("plan");
            assert!(!sql.contains('?'), "{kind} still has placeholders");
            for n in 1..=binds {
                assert!(sql.contains(&format!("${n}")), "{kind} missing ${n}");
            }
        }
        assert!(plan("pms_rd_workspace_bogus").is_err());
    }

    #[test]
    fn page_ids_follow_retained_51_row_rule() {
        let rows: Vec<String> = (0..51).map(|n| n.to_string()).collect();
        let (ids, has_next) = page_ids(rows);
        assert_eq!(ids.len(), 50);
        assert!(has_next);
        let (ids, has_next) = page_ids(vec!["a".into()]);
        assert_eq!(ids, ["a"]);
        assert!(!has_next);
    }
}

//! Identity-owned person identities on the caller's Holding connection.
//!
//! Native port of the retained `personIdentityIds` read
//! (`adapters/iam-person.ts`, served by the lane 11 owner over HTTP until
//! now). The TypeScript adapter returned `[]` for an empty id list without
//! any read, and otherwise delegated to lane 11; both halves are kept.
//!
//! Plan reuse (no SQL is retyped here): the statements are built by
//! [`super::native_lane_11::postgres::identity_ids_sql`] (byte-identical to
//! the former TypeScript literal) and the projection is
//! [`super::native_lane_11::domain::identity_ids`]. The closed
//! `PC_INSPECTOR_MEMBER_PERSON` / `PC_INSPECTOR_MEMBER_ALIASES` plans are
//! single-person lookups and the `PC_SAME_PERSON_*` plans are two-user
//! predicates (`iam_same_person`); neither matches the multi-id alias
//! expansion, so they are not substituted here. The read runs on the
//! caller's connection; no pool is taken, no transaction is opened and
//! nothing is written.
//!
//! Retained semantics:
//! * Every `iam_members.user_id` in the Company sharing a `person_id` with
//!   an input user is an identity. The lane 11 statement carries no status
//!   predicate, so suspended and superseded aliases expand exactly as
//!   retained (unlike the principals successor read). A null `person_id`
//!   expands to nothing beyond the input itself.
//! * Ordering is the lane 11 projection: distinct inputs in first-seen
//!   order, then distinct SQL aliases in first-seen order. An input that
//!   has no member row in the Company (missing user, or a member of a
//!   foreign Company only) contributes no aliases but is always preserved
//!   as itself; the expense forbidden/saved sets rely on that.
//! * An invalid Company or id list (over `MAX_IDS`, empty members, control
//!   characters or quotes) fails with the lane 11 `invalid()` error; SQL
//!   and projection failures fail with `unavailable()`. There is no
//!   fallback read.
use super::native_lane_11::domain::{
    identity_ids, invalid, unavailable, valid_company, validate_ids,
};
use super::native_lane_11::postgres::identity_ids_sql;
use erpx_people_payroll_server::public::expense_route::{ExpenseIdentityPort, ExpensePortFuture};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{PgConnection, Row};

/// Whether `company`/`ids` may reach SQL: `Ok(false)` is the retained
/// empty-list short-circuit (no read, empty result).
fn bounds(company: &str, ids: &[String]) -> Result<bool, BusinessError> {
    if ids.is_empty() {
        return Ok(false);
    }
    if !valid_company(company) {
        return Err(invalid());
    }
    validate_ids(ids)?;
    Ok(true)
}

/// The lane 11 projection: inputs first-seen, then aliases first-seen,
/// deduplicated, failing closed if an input identity was lost.
fn project(ids: &[String], aliases: Vec<String>) -> Result<Vec<String>, BusinessError> {
    Ok(identity_ids(ids, aliases).validated(ids)?.identity_ids)
}

/// Every linked person identity for `ids` in `company`, on the caller's
/// connection (see the module docs for ordering and failure mapping).
pub async fn person_identity_ids(
    connection: &mut PgConnection,
    company: &str,
    ids: &[String],
) -> Result<Vec<String>, BusinessError> {
    if !bounds(company, ids)? {
        return Ok(Vec::new());
    }
    let mut statement = sqlx::query(sqlx::AssertSqlSafe(identity_ids_sql(ids.len()))).bind(company);
    for id in ids {
        statement = statement.bind(id.as_str());
    }
    let rows = statement
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let aliases = rows
        .iter()
        .map(|row| {
            row.try_get::<String, _>("user_id")
                .map_err(|_| unavailable())
        })
        .collect::<Result<Vec<_>, BusinessError>>()?;
    project(ids, aliases)
}

/// Stateless Identity person-identity port for composition binds. The
/// holder carries no state between calls; every read runs on the
/// caller's connection and writes nothing.
#[derive(Clone, Copy, Debug, Default)]
pub struct PgPersonIdentityIds;

impl PgPersonIdentityIds {
    pub fn new() -> Self {
        Self
    }

    /// See [`person_identity_ids`].
    pub async fn identity_ids(
        &self,
        connection: &mut PgConnection,
        company: &str,
        ids: &[String],
    ) -> Result<Vec<String>, BusinessError> {
        person_identity_ids(connection, company, ids).await
    }
}

impl ExpenseIdentityPort for PgPersonIdentityIds {
    fn identity_ids<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        ids: &'a [String],
    ) -> ExpensePortFuture<'a, Vec<String>> {
        Box::pin(async move {
            person_identity_ids(connection, company_id, ids)
                .await
                .map_err(PgTransactionError::from)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::native_lane_11::domain::MAX_IDS;
    use super::*;
    use crate::people_fixture as fixture;

    #[test]
    fn bounds_keep_the_empty_short_circuit_and_fail_closed() {
        assert_eq!(bounds("company", &[]), Ok(false));
        assert_eq!(bounds("company", &["user-a".into()]), Ok(true));
        assert_eq!(bounds("bad/id", &["user-a".into()]), Err(invalid()));
        assert_eq!(bounds("", &["user-a".into()]), Err(invalid()));
        assert_eq!(bounds("company", &["bad'id".into()]), Err(invalid()));
        assert_eq!(
            bounds("company", &vec!["user-a".to_owned(); MAX_IDS + 1]),
            Err(invalid())
        );
    }

    #[test]
    fn projection_preserves_first_seen_order_and_self() {
        // Inputs first (deduped), then aliases (deduped).
        assert_eq!(
            project(
                &["u2".into(), "u1".into(), "u2".into()],
                vec!["u1".into(), "u3".into(), "u2".into(), "u3".into()],
            )
            .unwrap(),
            vec!["u2".to_owned(), "u1".to_owned(), "u3".to_owned()]
        );
        // Self plus its merged alias.
        assert_eq!(
            project(&["user".into()], vec!["user".into(), "alias".into()]).unwrap(),
            vec!["user".to_owned(), "alias".to_owned()]
        );
        // Missing or foreign-company user: no aliases, self preserved.
        assert_eq!(
            project(&["ghost".into()], vec![]).unwrap(),
            vec!["ghost".to_owned()]
        );
    }

    // -- DB-gated --------------------------------------------------------

    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
             ('company','user-a','local:user-a','person-1','active','local',1),\
             ('company','alias-a','local:alias-a','person-1','active','local',1),\
             ('company','user-b','local:user-b','person-2','active','local',1),\
             ('company','alias-b','local:alias-b','person-2','superseded','local',1),\
             ('company','solo','local:solo',NULL,'active','local',1),\
             ('foreign','user-a','local:user-a-f','person-9','active','local',1),\
             ('foreign','foreign-alias','local:foreign-alias','person-9','active','local',1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    fn sorted(mut ids: Vec<String>) -> Vec<String> {
        ids.sort();
        ids
    }

    #[tokio::test]
    async fn person_identity_ids_expand_same_person_aliases_in_company_scope() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut port = PgPersonIdentityIds::new();

            // Self plus merged same-person alias; the input leads.
            let ids = person_identity_ids(&mut connection, "company", &["user-a".into()])
                .await
                .unwrap();
            assert_eq!(ids.first().map(String::as_str), Some("user-a"));
            assert_eq!(sorted(ids), ["alias-a", "user-a"]);

            // Superseded aliases expand too: the retained statement has
            // no status predicate. Exercised through the expense trait.
            let bound = vec!["user-b".to_owned()];
            let ids =
                ExpenseIdentityPort::identity_ids(&mut port, &mut connection, "company", &bound)
                    .await
                    .unwrap();
            assert_eq!(sorted(ids), ["alias-b", "user-b"]);

            // Distinct inputs keep first-seen order ahead of aliases and
            // duplicates collapse.
            let ids = port
                .identity_ids(
                    &mut connection,
                    "company",
                    &[
                        "user-b".to_owned(),
                        "user-a".to_owned(),
                        "user-b".to_owned(),
                    ],
                )
                .await
                .unwrap();
            assert_eq!(ids[..2], ["user-b", "user-a"]);
            assert_eq!(sorted(ids), ["alias-a", "alias-b", "user-a", "user-b"]);

            // Empty input short-circuits with no read.
            assert_eq!(
                person_identity_ids(&mut connection, "company", &[])
                    .await
                    .unwrap(),
                Vec::<String>::new()
            );

            // Missing user and a null-person member keep only themselves.
            assert_eq!(
                person_identity_ids(&mut connection, "company", &["ghost".into()])
                    .await
                    .unwrap(),
                ["ghost"]
            );
            assert_eq!(
                person_identity_ids(&mut connection, "company", &["solo".into()])
                    .await
                    .unwrap(),
                ["solo"]
            );

            // Foreign Company scope: expansion stays in the asked Company,
            // and Company members never leak across it.
            let ids = person_identity_ids(&mut connection, "foreign", &["user-a".into()])
                .await
                .unwrap();
            assert_eq!(sorted(ids), ["foreign-alias", "user-a"]);
            assert_eq!(
                person_identity_ids(&mut connection, "company", &["foreign-alias".into()])
                    .await
                    .unwrap(),
                ["foreign-alias"]
            );
            assert_eq!(
                person_identity_ids(&mut connection, "foreign", &["user-b".into()])
                    .await
                    .unwrap(),
                ["user-b"]
            );

            // Invalid scope or id fails closed; nothing is guessed.
            assert_eq!(
                person_identity_ids(&mut connection, "bad/id", &["user-a".into()])
                    .await
                    .unwrap_err(),
                invalid()
            );
            assert_eq!(
                person_identity_ids(&mut connection, "company", &["bad'id".into()])
                    .await
                    .unwrap_err(),
                invalid()
            );
        })
        .await;
    }
}

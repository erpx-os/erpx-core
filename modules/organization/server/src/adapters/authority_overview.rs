//! Native owner handler for `GET /authority` (the catch-all overview).
//!
//! Completes the R3 slice in [`super::native_r3_authority`]: the seats/
//! history/policies/departments read (`PgAuthorityOverviewRead`) and the
//! exact projection (`project_overview`) already exist, but the
//! [`OverviewActor`] port had no concrete implementation — composition had
//! no owner-local way to answer appointment power or publish eligibility.
//! This module supplies it, field-for-field after the retained TS
//! `createDepartmentAuthorityReads.overview()` (`power()` / `publisher()` /
//! `flowPublisher`) over `adapters/department-authority-reads.ts`:
//!
//! - appointment power: the holding-owner short-circuit supplied by
//!   composition (`is_owner`), else the retained `authorityPower` core over
//!   the actor person and current power kinds (people-payroll read);
//! - publish eligibility: the retained `flowPublisher` core with the head
//!   and CEO person ids taken from the already-read overview seats and the
//!   actor's active-staff fact (exactly one roster row, the retained
//!   `activeStaff` catch-to-null semantics).
//!
//! The pure cores are reused from the wave-1 writes slice
//! ([`super::authority_writes`]) unmodified; this module adds only the
//! actor-facts read and their composition into the overview projection.
//! No lock, command, receipt or write is taken: the overview is a read.
use crate::adapters::authority_flow_preview::SQL_STAFF_PEOPLE;
use crate::adapters::authority_writes::{SQL_POWER_KINDS, authority_power, flow_publisher};
use crate::adapters::native_r3_authority::{
    AuthorityOverviewRead, OverviewActor, OverviewFacts, envelope, project_overview,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::Row;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

/// Verified WorkContext facts the overview eligibility decides on.
/// Composition supplies them from the session; no role/scope is inferred
/// here. `is_owner` is the retained `power()` owner short-circuit
/// (`role == 'holding_owner'` and assignment scope `holding`), resolved
/// by composition from the verified work context.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuthorityOverviewActorInput {
    pub company_id: String,
    pub user_id: String,
    pub is_owner: bool,
}

/// The actor-dependent facts behind `canAppointKinds` /
/// `canPublishDepartmentIds`, read on one snapshot.
#[derive(Clone, Debug, Default)]
pub struct OverviewActorFacts {
    /// People-payroll `SQL_AUTHORITY_ACTOR` person id, if any.
    pub actor_person_id: Option<String>,
    /// People-payroll current power kinds for that person.
    pub power_kinds: Vec<String>,
    /// Retained `activeStaff` success: exactly one roster row.
    pub actor_active: bool,
}

pub type OverviewActorFactsFuture<'a> =
    Pin<Box<dyn Future<Output = Result<OverviewActorFacts, BusinessError>> + Send + 'a>>;

/// Owner reader for the actor facts. [`PgAuthorityOverviewActorRead`] is
/// the Postgres implementation; tests may inject any bounded
/// implementation of the same port.
pub trait AuthorityOverviewActorRead: Send + Sync {
    fn read_actor_facts<'a>(
        &'a self,
        input: &'a AuthorityOverviewActorInput,
        now: i64,
    ) -> OverviewActorFactsFuture<'a>;
}

/// The computed [`OverviewActor`]: membership answers derived once from
/// the actor facts and the overview seats.
#[derive(Clone, Debug, Default)]
pub struct ComputedOverviewActor {
    pub can_appoint_kinds: Vec<String>,
    pub can_publish_department_ids: Vec<String>,
}

impl OverviewActor for ComputedOverviewActor {
    fn can_appoint(&self, kind: &str) -> bool {
        self.can_appoint_kinds.iter().any(|value| value == kind)
    }

    fn can_publish(&self, department_id: &str) -> bool {
        self.can_publish_department_ids
            .iter()
            .any(|value| value == department_id)
    }
}

fn seat_person(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// Field-for-field successor of the retained `overview()` eligibility:
/// `canAppointKinds` from `power()` per kind in `ceo`/`hr`/`head` order,
/// `canPublishDepartmentIds` from `flowPublisher` with head/CEO persons
/// taken from the overview seats (a missing seat or a vacant seat reads
/// as no head, admitting the CEO-while-vacant branch).
pub fn compute_overview_actor(
    input: &AuthorityOverviewActorInput,
    facts: &OverviewActorFacts,
    overview: &OverviewFacts,
) -> ComputedOverviewActor {
    let person = facts.actor_person_id.as_deref();
    let can_appoint_kinds: Vec<String> = ["ceo", "hr", "head"]
        .into_iter()
        .filter(|kind| authority_power(input.is_owner, person, &facts.power_kinds, kind).is_some())
        .map(str::to_owned)
        .collect();
    let mut heads: HashMap<String, Option<String>> = HashMap::new();
    let mut ceo_person_id: Option<String> = None;
    let mut ceo_seen = false;
    for seat in &overview.seats {
        let Some(kind) = seat.get("kind").and_then(Value::as_str) else {
            continue;
        };
        if kind == "head" {
            if let Some(scope) = seat.get("scope_id").and_then(Value::as_str) {
                heads.insert(scope.to_owned(), seat_person(seat, "person_id"));
            }
        } else if kind == "ceo"
            && !ceo_seen
            && seat.get("scope_id").and_then(Value::as_str) == Some(input.company_id.as_str())
        {
            ceo_seen = true;
            ceo_person_id = seat_person(seat, "person_id");
        }
    }
    let can_publish_department_ids: Vec<String> = overview
        .departments
        .iter()
        .filter_map(|row| row.get("id").and_then(Value::as_str))
        .filter(|id| {
            let head = heads.get(*id).and_then(|person| person.as_deref());
            flow_publisher(person, head, ceo_person_id.as_deref(), facts.actor_active).is_some()
        })
        .map(str::to_owned)
        .collect();
    ComputedOverviewActor {
        can_appoint_kinds,
        can_publish_department_ids,
    }
}

/// Fence, read facts and actor facts, project, envelope. Mirrors
/// `handle_overview`: the Company fence fails before any read. The two
/// reads are separate units, as in the retained TS ports.
pub async fn handle_authority_overview<
    R: AuthorityOverviewRead + ?Sized,
    A: AuthorityOverviewActorRead + ?Sized,
>(
    reader: &R,
    actor_reader: &A,
    input: &AuthorityOverviewActorInput,
    now: i64,
) -> Result<Value, BusinessError> {
    if input.company_id.is_empty() || input.company_id.chars().count() > 200 {
        return Err(BusinessError::invalid(
            "ORGANIZATION_AUTHORITY_READ_INVALID",
            "Use one bounded Organization authority read.",
        ));
    }
    let facts = reader.read(&input.company_id).await?;
    let actor_facts = actor_reader.read_actor_facts(input, now).await?;
    let actor = compute_overview_actor(input, &actor_facts, &facts);
    Ok(envelope(project_overview(facts, &actor)))
}

// -- adapters: real SQLx over the registry statements ------------------------

/// People-payroll lane-7 `SQL_AUTHORITY_ACTOR`, verbatim.
pub const SQL_ACTOR_PERSON: &str = "SELECT id FROM hr_people WHERE company_id=$1 AND iam_same_person(user_id,$2,company_id) AND status='active' AND merged_into_id IS NULL";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ORGANIZATION_AUTHORITY_READ_UNAVAILABLE",
        "The native Organization authority read is unavailable.",
    )
}

/// Postgres-backed actor-facts reader. Person, power kinds and the
/// Company roster read on one unit, so the eligibility answers form one
/// consistent snapshot. No lock is taken and no command is executed.
pub struct PgAuthorityOverviewActorRead {
    pool: DatabasePool,
}

impl PgAuthorityOverviewActorRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl AuthorityOverviewActorRead for PgAuthorityOverviewActorRead {
    fn read_actor_facts<'a>(
        &'a self,
        input: &'a AuthorityOverviewActorInput,
        now: i64,
    ) -> OverviewActorFactsFuture<'a> {
        let input = input.clone();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let input = input.clone();
                Box::pin(async move {
                    let company = input.company_id.as_str();
                    let person_row = sqlx::query(SQL_ACTOR_PERSON)
                        .bind(company)
                        .bind(input.user_id.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let actor_person_id = match person_row {
                        Some(row) => {
                            Some(row.try_get::<String, _>("id").map_err(|_| unavailable())?)
                        }
                        None => None,
                    };
                    let power_kinds = match actor_person_id.as_deref() {
                        Some(person) => {
                            let rows = sqlx::query(SQL_POWER_KINDS)
                                .bind(company)
                                .bind(company)
                                .bind(person)
                                .bind(now)
                                .fetch_all(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?;
                            let mut kinds = Vec::with_capacity(rows.len());
                            for row in &rows {
                                kinds.push(
                                    row.try_get::<String, _>("kind")
                                        .map_err(|_| unavailable())?,
                                );
                            }
                            kinds
                        }
                        None => Vec::new(),
                    };
                    let roster = sqlx::query(SQL_STAFF_PEOPLE)
                        .bind(company)
                        .bind(now)
                        .bind(now)
                        .bind(None::<&str>)
                        .bind(None::<&str>)
                        .bind(None::<&str>)
                        .bind(None::<&str>)
                        .bind(None::<&str>)
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let mut matches = 0usize;
                    for row in &roster {
                        let user: String = row.try_get("user_id").map_err(|_| unavailable())?;
                        if user == input.user_id {
                            matches += 1;
                        }
                    }
                    Ok(OverviewActorFacts {
                        actor_person_id,
                        power_kinds,
                        actor_active: matches == 1,
                    })
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_authority::OverviewFuture;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn input(is_owner: bool) -> AuthorityOverviewActorInput {
        AuthorityOverviewActorInput {
            company_id: "acme-co".into(),
            user_id: "u1".into(),
            is_owner,
        }
    }

    fn facts(person: Option<&str>, kinds: &[&str], active: bool) -> OverviewActorFacts {
        OverviewActorFacts {
            actor_person_id: person.map(str::to_owned),
            power_kinds: kinds.iter().map(|kind| (*kind).to_owned()).collect(),
            actor_active: active,
        }
    }

    fn overview() -> OverviewFacts {
        OverviewFacts {
            seats: vec![
                json!({"kind":"ceo","scope_id":"acme-co","person_id":"p-ceo","version":1}),
                json!({"kind":"head","scope_id":"d1","person_id":"p1","version":3}),
                json!({"kind":"head","scope_id":"d2","person_id":null,"version":1}),
                json!({"kind":"head","scope_id":"d3","person_id":"p3","version":1}),
            ],
            history: vec![],
            policies: vec![],
            departments: vec![
                json!({"id":"d1","display_name":"Engineering"}),
                json!({"id":"d2","display_name":"Sales"}),
                json!({"id":"d3","display_name":"Support"}),
            ],
        }
    }

    #[test]
    fn owner_short_circuits_appointment_power_for_every_kind() {
        let actor = compute_overview_actor(&input(true), &facts(None, &[], false), &overview());
        assert_eq!(actor.can_appoint_kinds, ["ceo", "hr", "head"]);
        assert!(actor.can_appoint("ceo") && actor.can_appoint("hr") && actor.can_appoint("head"));
        // No person / inactive: publish eligibility stays empty even for owner.
        assert!(actor.can_publish_department_ids.is_empty());
    }

    #[test]
    fn power_kinds_follow_the_retained_authority_power_core() {
        let hr = compute_overview_actor(
            &input(false),
            &facts(Some("p1"), &["hr"], true),
            &overview(),
        );
        assert_eq!(hr.can_appoint_kinds, ["head"]);
        let ceo = compute_overview_actor(
            &input(false),
            &facts(Some("p-ceo"), &["ceo"], true),
            &overview(),
        );
        assert_eq!(ceo.can_appoint_kinds, ["hr", "head"]);
        let nobody =
            compute_overview_actor(&input(false), &facts(None, &["ceo"], true), &overview());
        assert!(nobody.can_appoint_kinds.is_empty());
    }

    #[test]
    fn publish_eligibility_covers_head_and_ceo_while_vacant() {
        // Appointed head of d1.
        let head =
            compute_overview_actor(&input(false), &facts(Some("p1"), &[], true), &overview());
        assert_eq!(head.can_publish_department_ids, ["d1"]);
        // CEO: only the vacant-head department d2 (seat present, person null).
        let ceo =
            compute_overview_actor(&input(false), &facts(Some("p-ceo"), &[], true), &overview());
        assert_eq!(ceo.can_publish_department_ids, ["d2"]);
        // Inactive staff member publishes nowhere.
        let inactive =
            compute_overview_actor(&input(false), &facts(Some("p1"), &[], false), &overview());
        assert!(inactive.can_publish_department_ids.is_empty());
        // No person publishes nowhere.
        let anonymous = compute_overview_actor(&input(false), &facts(None, &[], true), &overview());
        assert!(anonymous.can_publish_department_ids.is_empty());
    }

    struct Reader {
        facts: OverviewFacts,
        calls: AtomicUsize,
    }

    impl AuthorityOverviewRead for Reader {
        fn read<'a>(&'a self, _: &'a str) -> OverviewFuture<'a> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let facts = self.facts.clone();
            Box::pin(async move { Ok(facts) })
        }
    }

    struct ActorReader {
        facts: OverviewActorFacts,
        calls: AtomicUsize,
    }

    impl AuthorityOverviewActorRead for ActorReader {
        fn read_actor_facts<'a>(
            &'a self,
            _: &'a AuthorityOverviewActorInput,
            _: i64,
        ) -> OverviewActorFactsFuture<'a> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let facts = self.facts.clone();
            Box::pin(async move { Ok(facts) })
        }
    }

    #[tokio::test]
    async fn handler_owner_sees_full_facts_through_one_read_each() {
        let reader = Reader {
            facts: overview(),
            calls: AtomicUsize::new(0),
        };
        let actors = ActorReader {
            facts: facts(None, &[], false),
            calls: AtomicUsize::new(0),
        };
        let value = handle_authority_overview(&reader, &actors, &input(true), 7)
            .await
            .unwrap();
        assert_eq!(
            value["data"]["canAppointKinds"],
            json!(["ceo", "hr", "head"])
        );
        assert_eq!(value["data"]["seats"].as_array().unwrap().len(), 4);
        assert_eq!(reader.calls.load(Ordering::SeqCst), 1);
        assert_eq!(actors.calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn handler_limited_actor_sees_only_publishable_head_facts() {
        let reader = Reader {
            facts: overview(),
            calls: AtomicUsize::new(0),
        };
        let actors = ActorReader {
            facts: facts(Some("p1"), &[], true),
            calls: AtomicUsize::new(0),
        };
        let value = handle_authority_overview(&reader, &actors, &input(false), 7)
            .await
            .unwrap();
        assert_eq!(value["data"]["canAppointKinds"], json!([]));
        assert_eq!(value["data"]["canPublishDepartmentIds"], json!(["d1"]));
        assert_eq!(value["data"]["seats"].as_array().unwrap().len(), 1);
        assert_eq!(value["data"]["seats"][0]["scope_id"], "d1");
        assert_eq!(value["data"]["departments"].as_array().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn handler_company_fence_fails_before_any_read() {
        let reader = Reader {
            facts: overview(),
            calls: AtomicUsize::new(0),
        };
        let actors = ActorReader {
            facts: facts(None, &[], false),
            calls: AtomicUsize::new(0),
        };
        let mut bad = input(true);
        bad.company_id = String::new();
        assert!(
            handle_authority_overview(&reader, &actors, &bad, 7)
                .await
                .is_err()
        );
        bad.company_id = "x".repeat(201);
        assert!(
            handle_authority_overview(&reader, &actors, &bad, 7)
                .await
                .is_err()
        );
        assert_eq!(reader.calls.load(Ordering::SeqCst), 0);
        assert_eq!(actors.calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn actor_statements_are_select_only_company_keyed_and_use_sqlx_binds() {
        for statement in [SQL_ACTOR_PERSON, SQL_POWER_KINDS, SQL_STAFF_PEOPLE] {
            assert!(
                statement
                    .trim_start()
                    .to_ascii_uppercase()
                    .starts_with("SELECT"),
                "actor read must be SELECT-only"
            );
            assert!(!statement.contains('?'), "binds must be sqlx placeholders");
        }
        assert!(SQL_ACTOR_PERSON.contains("company_id=$1"));
        assert!(SQL_POWER_KINDS.contains("company_id=$1"));
        assert!(SQL_STAFF_PEOPLE.contains("company_id=$1"));
    }
}

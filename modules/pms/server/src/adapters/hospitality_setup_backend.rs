//! Owner backend for `GET /hospitality/setup`: the composition-facing half
//! of the pin packet (r9 `hospitality-pinpacket` REPORT §1-§4), kept in this
//! crate so platform/composition only binds it.
//!
//! Composition supplies exactly two things per Holding: a pool (builds
//! `PgPmsSetupRead` + `PgHospitalitySetupFacts` here via `SetupBackend::new`)
//! and a `SetupActorResolver` (the authorizer unit; PMS has no
//! identity-access dependency, so the resolver extracts the sealed
//! `AuthorizedWorkContext` fields into `SetupActorFacts` inside its closure
//! and calls `mint_actor` — the mint-and-return shape, never pool reads
//! inside the authorizer connection). `setup_ports` replaces the §3
//! composition wiring verbatim. The optional `wrap` is the §4
//! canonical-destination-links pass on the data payload: this crate does
//! not depend on work-projection, so composition passes
//! `canonical_destination_links` as the wrap.
use crate::adapters::hospitality_setup_facts_postgres::{PgHospitalitySetupFacts, today_bangkok};
use crate::adapters::hospitality_setup_http::{
    HospitalitySetupHttpBackend, HospitalitySetupHttpFuture, HospitalitySetupHttpRequest,
};
use crate::adapters::hospitality_setup_postgres::PgPmsSetupRead;
use crate::application::hospitality_setup::{HospitalitySetup, HospitalitySetupPorts};
use crate::domain::hospitality_setup::SetupActor;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub type SetupActorFuture<'a> =
    Pin<Box<dyn Future<Output = Result<SetupActor, BusinessError>> + Send + 'a>>;

/// Mints the `SetupActor` for one request. Composition implements this with
/// the Holding authorizer (account proof -> selected-assignment access ->
/// sealed context) and returns owned actor data out of the closure.
pub trait SetupActorResolver: Send + Sync {
    fn resolve<'a>(&'a self, request: &'a HospitalitySetupHttpRequest<'a>) -> SetupActorFuture<'a>;
}

/// Sealed-context fields the resolver extracts inside the authorizer
/// closure: workspace lineage, beta policy, catalogue-expanded IAM
/// permissions, and expiry (pin packet §2 step 4 field sources).
#[derive(Clone, Debug, PartialEq)]
pub struct SetupActorFacts {
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub beta: bool,
    pub permissions: Vec<String>,
    pub expires_at_ms: i64,
}

fn missing_context() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "PMS_SETUP_CONTEXT_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your selected work context changed. Review the current workspace and role.",
    )
}

/// `SystemTime` millis (leave_r3 `now_ms` precedent); 0 before the epoch.
pub fn system_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Mint the exact-match `SetupActor` from sealed facts, bound to the
/// Holding/company composition resolved for the target. Holding or
/// company mismatch fails closed as missing context; an expired context
/// (`expires_at_ms <= now_ms`) reports a changed work context.
pub fn mint_actor(
    holding_id: &str,
    company_id: &str,
    facts: SetupActorFacts,
    now_ms: i64,
) -> Result<SetupActor, BusinessError> {
    if facts.holding_id != holding_id || facts.company_id != company_id {
        return Err(missing_context());
    }
    if facts.expires_at_ms <= now_ms {
        return Err(changed());
    }
    Ok(SetupActor {
        company_id: facts.company_id,
        branch_id: facts.branch_id,
        department_id: facts.department_id,
        beta: facts.beta,
        permissions: facts.permissions,
    })
}

/// §3 ports over an injected clock: the one required line
/// `Arc::new(move || today_bangkok(now_ms()))` over a cloned shared clock,
/// env ports mirroring the TS `NODE_ENV` /
/// `ERPX_POS_ROOM_CHARGE_PILOT_ENABLED` reads, account mapping defaults.
pub fn setup_ports_with_now(now_ms: Arc<dyn Fn() -> i64 + Send + Sync>) -> HospitalitySetupPorts {
    let today_clock = now_ms.clone();
    HospitalitySetupPorts {
        today_bangkok: Arc::new(move || today_bangkok(today_clock())),
        now_ms,
        environment: Arc::new(|| std::env::var("NODE_ENV").ok()),
        room_charge_pilot: Arc::new(|| std::env::var("ERPX_POS_ROOM_CHARGE_PILOT_ENABLED").ok()),
        ..HospitalitySetupPorts::default()
    }
}

/// §3 ports over the system clock.
pub fn setup_ports() -> HospitalitySetupPorts {
    setup_ports_with_now(Arc::new(system_now_ms))
}

/// Data-payload post-pass (composition passes canonical destination
/// links, pin packet §4).
pub type SetupWrap = Arc<dyn Fn(&mut Value) + Send + Sync>;

pub struct SetupBackend {
    setup: Arc<HospitalitySetup>,
    resolver: Arc<dyn SetupActorResolver>,
    wrap: Option<SetupWrap>,
}

impl SetupBackend {
    /// Per-Holding bind (§1): PMS-owned read + all 13 cross-owner facts on
    /// the same Holding pool, §3 ports, no wrap.
    pub fn new(pool: DatabasePool, resolver: Arc<dyn SetupActorResolver>) -> Self {
        Self::from_setup(
            Arc::new(HospitalitySetup::new(
                Arc::new(PgPmsSetupRead::new(pool.clone())),
                Arc::new(PgHospitalitySetupFacts::new(pool)),
                setup_ports(),
            )),
            resolver,
        )
    }

    pub fn from_setup(setup: Arc<HospitalitySetup>, resolver: Arc<dyn SetupActorResolver>) -> Self {
        Self {
            setup,
            resolver,
            wrap: None,
        }
    }

    pub fn with_wrap(mut self, wrap: SetupWrap) -> Self {
        self.wrap = Some(wrap);
        self
    }
}

impl HospitalitySetupHttpBackend for SetupBackend {
    fn hospitality_setup<'a>(
        &'a self,
        request: HospitalitySetupHttpRequest<'a>,
    ) -> HospitalitySetupHttpFuture<'a, Value> {
        Box::pin(async move {
            let actor = self.resolver.resolve(&request).await?;
            // Branch/property pass through untouched, `Some("")` included;
            // the application owns empty-string semantics (§2 step 5).
            let mut data = self
                .setup
                .hospitality_setup(
                    &actor,
                    request.branch.as_deref(),
                    request.property.as_deref(),
                )
                .await?;
            if let Some(wrap) = &self.wrap {
                wrap(&mut data);
            }
            Ok(data)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::hospitality_setup::{HospitalitySetupFacts, PmsSetupRead, SetupFuture};
    use crate::domain::hospitality_setup::{HotelSnapshot, Row, SetupProperty};
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use std::sync::Mutex;

    fn facts(holding: &str, company: &str) -> SetupActorFacts {
        SetupActorFacts {
            holding_id: holding.into(),
            company_id: company.into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            beta: false,
            permissions: vec!["pms.configure".into()],
            expires_at_ms: 2_000,
        }
    }

    #[test]
    fn mint_actor_maps_sealed_fields() {
        let actor = mint_actor(
            "holding-1",
            "company-1",
            facts("holding-1", "company-1"),
            1_000,
        )
        .unwrap();
        assert_eq!(actor.company_id, "company-1");
        assert_eq!(actor.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(actor.department_id, None);
        assert!(!actor.beta);
        assert!(actor.has_permission("pms.configure"));
    }

    #[test]
    fn mint_actor_rejects_holding_and_company_mismatch() {
        for f in [
            facts("holding-2", "company-1"),
            facts("holding-1", "company-2"),
        ] {
            let err = mint_actor("holding-1", "company-1", f, 1_000).unwrap_err();
            assert_eq!(err.code, "PMS_SETUP_CONTEXT_REQUIRED");
            assert_eq!(err.kind, FailureKind::Unauthenticated);
        }
    }

    #[test]
    fn mint_actor_rejects_expired_context() {
        let err = mint_actor(
            "holding-1",
            "company-1",
            facts("holding-1", "company-1"),
            2_000,
        )
        .unwrap_err();
        assert_eq!(err.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(err.kind, FailureKind::Conflict);
    }

    #[test]
    fn ports_wire_today_bangkok_over_shared_clock() {
        // 2026-01-01T00:00Z is still 2026-01-01 in Bangkok (UTC+7).
        let ports = setup_ports_with_now(Arc::new(|| 1_767_225_600_000));
        assert_eq!((ports.now_ms)(), 1_767_225_600_000);
        assert_eq!((ports.today_bangkok)(), "2026-01-01");
        assert_eq!((ports.today_bangkok)(), today_bangkok(1_767_225_600_000));
        assert_eq!((ports.account_code)("prepaidTax"), "PMS-PREPAID-TAX");
        assert_eq!((ports.environment)(), std::env::var("NODE_ENV").ok());
        assert_eq!(
            (ports.room_charge_pilot)(),
            std::env::var("ERPX_POS_ROOM_CHARGE_PILOT_ENABLED").ok()
        );
    }

    #[test]
    fn system_ports_have_live_clock_and_bangkok_date() {
        let ports = setup_ports();
        assert!((ports.now_ms)() > 0);
        assert_eq!((ports.today_bangkok)().len(), 10);
    }

    struct FakePms {
        branch: Arc<Mutex<String>>,
    }

    impl PmsSetupRead for FakePms {
        fn properties<'a>(
            &'a self,
            _company: &'a str,
            branch: &'a str,
        ) -> SetupFuture<'a, Vec<SetupProperty>> {
            *self.branch.lock().unwrap() = branch.to_owned();
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn hotel<'a>(
            &'a self,
            _actor: &'a SetupActor,
            _id: &'a str,
        ) -> SetupFuture<'a, HotelSnapshot> {
            Box::pin(async move { Err(crate::domain::hospitality_setup::hotel_missing()) })
        }
    }

    struct FakeFacts;

    impl HospitalitySetupFacts for FakeFacts {
        fn branches<'a>(
            &'a self,
            _c: &'a str,
            _b: Option<&'a str>,
            _b2: Option<&'a str>,
        ) -> SetupFuture<'a, Vec<Row>> {
            Box::pin(async move {
                let mut row = Row::new();
                row.insert("id".into(), Value::String("branch-1".into()));
                Ok(vec![row])
            })
        }
        fn commerce<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Option<Row>> {
            Box::pin(async move { Ok(None) })
        }
        fn settings<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Option<Row>> {
            Box::pin(async move { Ok(None) })
        }
        fn warehouses<'a>(&'a self, _c: &'a str, _b: &'a str) -> SetupFuture<'a, Vec<Row>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn registers<'a>(&'a self, _c: &'a str, _b: &'a str) -> SetupFuture<'a, Vec<Row>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn roles<'a>(
            &'a self,
            _c: &'a str,
            _n1: i64,
            _n2: i64,
            _b: &'a str,
        ) -> SetupFuture<'a, Vec<Row>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn periods<'a>(
            &'a self,
            _c: &'a str,
            _d: &'a str,
            _d2: &'a str,
        ) -> SetupFuture<'a, Vec<Row>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn charts<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Vec<Row>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn accounts<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Vec<Row>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn products<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Vec<Row>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn tables<'a>(&'a self, _c: &'a str, _b: &'a str) -> SetupFuture<'a, Vec<Row>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn stock<'a>(&'a self, _c: &'a str, _b: &'a str) -> SetupFuture<'a, Option<Row>> {
            Box::pin(async move { Ok(None) })
        }
        fn company_name<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Option<Row>> {
            Box::pin(async move { Ok(None) })
        }
    }

    struct Resolver(Option<SetupActor>);

    impl SetupActorResolver for Resolver {
        fn resolve<'a>(
            &'a self,
            _request: &'a HospitalitySetupHttpRequest<'a>,
        ) -> SetupActorFuture<'a> {
            match &self.0 {
                Some(actor) => {
                    let actor = actor.clone();
                    Box::pin(async move { Ok(actor) })
                }
                None => Box::pin(async move { Err(missing_context()) }),
            }
        }
    }

    fn backend(branch: Arc<Mutex<String>>, actor: Option<SetupActor>) -> SetupBackend {
        let ports = setup_ports_with_now(Arc::new(|| 1_767_225_600_000));
        let setup = Arc::new(HospitalitySetup::new(
            Arc::new(FakePms { branch }),
            Arc::new(FakeFacts),
            ports,
        ));
        SetupBackend::from_setup(setup, Arc::new(Resolver(actor))).with_wrap(Arc::new(
            |data: &mut Value| {
                data.as_object_mut()
                    .unwrap()
                    .insert("wrapped".into(), Value::Bool(true));
            },
        ))
    }

    fn actor() -> SetupActor {
        SetupActor {
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            beta: false,
            permissions: vec!["pms.configure".into()],
        }
    }

    async fn call(backend: &SetupBackend, branch: Option<String>) -> Result<Value, BusinessError> {
        let headers = HeaderMap::new();
        backend
            .hospitality_setup(HospitalitySetupHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                branch,
                property: None,
            })
            .await
    }

    #[tokio::test]
    async fn backend_mints_runs_and_wraps() {
        let seen = Arc::new(Mutex::new(String::new()));
        let data = call(&backend(seen.clone(), Some(actor())), None)
            .await
            .unwrap();
        assert_eq!(data["companyId"], "company-1");
        assert_eq!(data["date"], "2026-01-01");
        assert_eq!(data["wrapped"], true);
        assert_eq!(*seen.lock().unwrap(), "branch-1");
    }

    #[tokio::test]
    async fn backend_passes_empty_branch_through_untouched() {
        let seen = Arc::new(Mutex::new("unset".into()));
        let data = call(&backend(seen.clone(), Some(actor())), Some(String::new()))
            .await
            .unwrap();
        assert_eq!(data["branchId"], "");
        assert_eq!(*seen.lock().unwrap(), "");
    }

    #[tokio::test]
    async fn backend_propagates_resolver_denial() {
        let err = call(&backend(Arc::new(Mutex::new(String::new())), None), None)
            .await
            .unwrap_err();
        assert_eq!(err.code, "PMS_SETUP_CONTEXT_REQUIRED");
    }
}

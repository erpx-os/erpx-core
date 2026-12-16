//! PostgreSQL-backed Legal purchase controls: the commercial facts
//! behind the retained TS `legalPurchaseControls`
//! (`modules/legal/server/src/adapters/purchases.ts`).
//!
//! TS resolution, mirrored exactly:
//! - mode from `ERPX_LEGAL_PACKAGE_ENFORCEMENT` via the owner
//!   `resolve_ai_history_purchase_mode` rollout (disabled unless
//!   explicitly configured, never enabled outside local) — the same
//!   resolution both consumers already apply before calling this port;
//! - when the mode is not `disabled`, the retained current-authority
//!   probe for `legal.read` runs first: registry kind
//!   `legal_rd_purchase_authority_read` executed verbatim through
//!   `plan_legal_read` (binds `[assignmentId, userId, role, companyId,
//!   branchId, departmentId]`), a miss is `403 LEGAL_ACCESS_CHANGED`.
//!   The guard-write batch TS runs after that read
//!   (`workContextGuards`/`iamMutationGuards`/`clearWorkflowCommandAssertions`
//!   via `executeWithNativeEffects`) has no native writer and is
//!   read-equivalent-skipped, the same posture as the commercial
//!   people-purchase-controls port;
//! - one shared Company purchase/history snapshot over
//!   `["legal.contracts", "legal.documents", "legal.matters",
//!   "legal.obligations", "legal.access"]` via the existing commercial
//!   [`PgCapabilityDecisionReader::accesses`] (disabled reads no facts;
//!   shadow allows all and observes codes; enforced never throws on a
//!   denial here — only the exact presentation flags are returned);
//! - output keyed by the full capability code, each value the minimal
//!   `{newWork, settleExisting, history, revision}` object (codes
//!   dropped exactly as the TS projection).
//!
//! Consumers gate disabled mode themselves (the port is never called
//! then); a direct call in disabled mode serves the disabled contract
//! without the authority probe, exactly as TS skips it there. Legal
//! never re-derives grants itself: every fact above comes from the
//! commercial reader over the caller's connection.
use crate::adapters::native_read_plan::{LEGAL_RD_PURCHASE_AUTHORITY_READ, plan_legal_read};
use crate::application::auxiliary::{
    LegalAuxiliaryError, LegalAuxiliaryFuture, LegalPurchaseControlsPort,
};
use crate::domain::auxiliary::{
    AiHistoryPurchaseMode, LegalAuxiliaryActor, resolve_ai_history_purchase_mode,
};
use erpx_commercial_server::public::capability_decision::{
    PgCapabilityDecisionReader, PurchasedAccess, purchased_accesses,
};
use erpx_commercial_server::public::purchases::{
    CommercialCatalogue, CompanyPurchaseFacts, PackageEnforcementMode, current_package_catalogue,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind, TimestampMillis};
use serde_json::{Map, Value, json};
use sqlx::{AssertSqlSafe, PgConnection};
use std::{collections::BTreeMap, sync::Arc};

/// Capabilities in TS `legalPurchaseControls` order.
pub const LEGAL_PURCHASE_CAPABILITIES: [&str; 5] = [
    "legal.contracts",
    "legal.documents",
    "legal.matters",
    "legal.obligations",
    "legal.access",
];

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_PURCHASES_UNAVAILABLE",
        "Legal purchase controls are unavailable in this runtime.",
    )
}

fn access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "LEGAL_ACCESS_CHANGED",
        "Choose a current Legal assignment.",
    )
}

/// TS `minimal()` projection: only the four presentation fields.
fn minimal(access: &PurchasedAccess) -> Value {
    json!({
        "newWork": access.new_work,
        "settleExisting": access.settle_existing,
        "history": access.history,
        "revision": access.revision,
    })
}

/// `{capability: minimal}` for the five retained capabilities. A
/// missing capability fails closed; TS would read `undefined` there,
/// which no caller may turn into a fabricated control.
fn controls_value(accesses: &BTreeMap<String, PurchasedAccess>) -> Result<Value, BusinessError> {
    let mut object = Map::new();
    for capability in LEGAL_PURCHASE_CAPABILITIES {
        let Some(access) = accesses.get(capability) else {
            return Err(unavailable());
        };
        object.insert(capability.to_owned(), minimal(access));
    }
    Ok(Value::Object(object))
}

/// Disabled-mode controls: no facts are read (`purchased_accesses`
/// returns the explicit disabled contract before touching facts).
fn disabled_controls_value(
    catalogue: &CommercialCatalogue,
    company: &str,
) -> Result<Value, BusinessError> {
    let accesses = purchased_accesses(
        catalogue,
        &CompanyPurchaseFacts {
            grants: Vec::new(),
            history: Vec::new(),
        },
        company,
        &LEGAL_PURCHASE_CAPABILITIES.map(str::to_owned),
        PackageEnforcementMode::Disabled,
        TimestampMillis::new(0),
    )?;
    controls_value(&accesses)
}

fn enforcement_mode(mode: AiHistoryPurchaseMode) -> PackageEnforcementMode {
    match mode {
        AiHistoryPurchaseMode::Disabled => PackageEnforcementMode::Disabled,
        AiHistoryPurchaseMode::Shadow => PackageEnforcementMode::Shadow,
        AiHistoryPurchaseMode::Enforced => PackageEnforcementMode::Enforced,
    }
}

/// Renumber `?` placeholders to `$1..$n`, exactly as the sibling
/// `legal_work` registry execution does.
fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Retained `requireCurrentLegalCommandAuthority(.., 'legal.read')`
/// probe: the exact `legal_rd_purchase_authority_read` registry
/// statement on the caller's connection. A plan failure (binds outside
/// the retained shape) fails closed as `LEGAL_ACCESS_CHANGED` — the
/// probe never grants authority it could not plan.
async fn require_current_read(
    connection: &mut PgConnection,
    actor: &LegalAuxiliaryActor,
) -> Result<(), LegalAuxiliaryError> {
    let values = vec![
        Value::String(actor.assignment_id.as_str().to_owned()),
        Value::String(actor.user_id.as_str().to_owned()),
        Value::String(actor.role.clone()),
        Value::String(actor.company_id.as_str().to_owned()),
        actor.branch_id.as_ref().map_or(Value::Null, |value| {
            Value::String(value.as_str().to_owned())
        }),
        actor.department_id.as_ref().map_or(Value::Null, |value| {
            Value::String(value.as_str().to_owned())
        }),
    ];
    let planned = plan_legal_read(LEGAL_RD_PURCHASE_AUTHORITY_READ, &values)
        .map_err(|_| LegalAuxiliaryError::from(access_changed()))?;
    let mut query = sqlx::query_scalar::<_, bool>(AssertSqlSafe(numbered(&planned.sql)));
    for value in &planned.values {
        query = match value {
            Value::String(text_value) => query.bind(text_value.as_str()),
            Value::Null => query.bind(None::<&str>),
            _ => return Err(access_changed().into()),
        };
    }
    let allowed = query.fetch_one(&mut *connection).await?;
    if !allowed {
        return Err(access_changed().into());
    }
    Ok(())
}

/// Composition-bound [`LegalPurchaseControlsPort`] over the caller's
/// Holding connection. The catalogue and clock are composition facts;
/// the mode resolves per call from the trusted runtime environment
/// unless pinned with [`Self::with_mode`] (mirroring the consumers'
/// own pinned-mode setters).
pub struct PgLegalPurchaseControls {
    catalogue: Arc<CommercialCatalogue>,
    clock: Arc<dyn Clock + Send + Sync>,
    mode: Option<AiHistoryPurchaseMode>,
}

impl PgLegalPurchaseControls {
    pub fn new(catalogue: CommercialCatalogue, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        Self {
            catalogue: Arc::new(catalogue),
            clock,
            mode: None,
        }
    }

    pub fn with_current_catalogue(
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Result<Self, BusinessError> {
        Ok(Self::new(current_package_catalogue()?, clock))
    }

    /// Pin the enforcement mode instead of resolving it from the
    /// trusted process environment at read time.
    pub fn with_mode(mut self, mode: AiHistoryPurchaseMode) -> Self {
        self.mode = Some(mode);
        self
    }

    fn resolve_mode(&self) -> Result<AiHistoryPurchaseMode, BusinessError> {
        match self.mode {
            Some(mode) => Ok(mode),
            None => resolve_ai_history_purchase_mode(
                std::env::var("ERPX_LEGAL_PACKAGE_ENFORCEMENT")
                    .ok()
                    .as_deref(),
                std::env::var("ERPX_ENVIRONMENT").ok().as_deref(),
            ),
        }
    }
}

impl LegalPurchaseControlsPort for PgLegalPurchaseControls {
    fn controls<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a LegalAuxiliaryActor,
    ) -> LegalAuxiliaryFuture<'a, Value> {
        Box::pin(async move {
            let mode = self.resolve_mode()?;
            if mode == AiHistoryPurchaseMode::Disabled {
                return disabled_controls_value(&self.catalogue, actor.company_id.as_str())
                    .map_err(LegalAuxiliaryError::from);
            }
            require_current_read(connection, actor).await?;
            let accesses = PgCapabilityDecisionReader::new(
                actor.company_id.clone(),
                connection,
                &self.catalogue,
            )
            .accesses(
                &LEGAL_PURCHASE_CAPABILITIES.map(str::to_owned),
                enforcement_mode(mode),
                self.clock.now(),
            )
            .await?;
            controls_value(&accesses).map_err(LegalAuxiliaryError::from)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_read_plan::legal_read_plan_sql;
    use erpx_commercial_server::public::capability_decision::PurchasedAccessCodes;
    use erpx_commercial_server::public::purchases::PackageDecisionCode;

    fn access(
        new_work: bool,
        settle_existing: bool,
        history: bool,
        revision: &str,
    ) -> PurchasedAccess {
        PurchasedAccess {
            new_work,
            settle_existing,
            history,
            revision: revision.to_owned(),
            codes: PurchasedAccessCodes {
                new_work: PackageDecisionCode::Granted,
                settle_existing: PackageDecisionCode::PackageRequired,
                history: PackageDecisionCode::PackageDraining,
            },
        }
    }

    struct FixedClock;
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(1_700_000_000_000)
        }
    }

    #[test]
    fn capabilities_are_the_five_retained_in_ts_order() {
        assert_eq!(
            LEGAL_PURCHASE_CAPABILITIES,
            [
                "legal.contracts",
                "legal.documents",
                "legal.matters",
                "legal.obligations",
                "legal.access",
            ]
        );
    }

    #[test]
    fn controls_value_shapes_minimal_objects_keyed_by_capability() {
        let accesses: BTreeMap<String, PurchasedAccess> = LEGAL_PURCHASE_CAPABILITIES
            .iter()
            .map(|capability| {
                (
                    (*capability).to_owned(),
                    access(true, false, true, "rev-shared"),
                )
            })
            .collect();
        let value = controls_value(&accesses).expect("controls");
        let minimal = json!({
            "newWork": true,
            "settleExisting": false,
            "history": true,
            "revision": "rev-shared",
        });
        for capability in LEGAL_PURCHASE_CAPABILITIES {
            assert_eq!(value[capability], minimal, "{capability}");
        }
        // Codes never leak into the presentation object.
        assert_eq!(value["legal.access"].as_object().unwrap().len(), 4);
    }

    #[test]
    fn controls_value_missing_capability_fails_closed() {
        let accesses: BTreeMap<String, PurchasedAccess> = [(
            "legal.contracts".to_owned(),
            access(true, true, true, "rev"),
        )]
        .into_iter()
        .collect();
        let error = controls_value(&accesses).expect_err("missing capability");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "LEGAL_PURCHASES_UNAVAILABLE");
    }

    #[test]
    fn enforcement_mode_maps_every_legal_mode() {
        assert_eq!(
            enforcement_mode(AiHistoryPurchaseMode::Disabled),
            PackageEnforcementMode::Disabled
        );
        assert_eq!(
            enforcement_mode(AiHistoryPurchaseMode::Shadow),
            PackageEnforcementMode::Shadow
        );
        assert_eq!(
            enforcement_mode(AiHistoryPurchaseMode::Enforced),
            PackageEnforcementMode::Enforced
        );
    }

    #[test]
    fn disabled_controls_match_ts_disabled_contract() {
        let catalogue = current_package_catalogue().expect("catalogue");
        let value = disabled_controls_value(&catalogue, "acme-co").expect("disabled controls");
        let minimal = json!({
            "newWork": true,
            "settleExisting": true,
            "history": true,
            "revision": "disabled",
        });
        assert_eq!(
            value,
            json!({
                "legal.contracts": minimal,
                "legal.documents": minimal,
                "legal.matters": minimal,
                "legal.obligations": minimal,
                "legal.access": minimal,
            })
        );
    }

    #[test]
    fn pinned_mode_wins_over_environment_resolution() {
        let controls = PgLegalPurchaseControls::new(
            current_package_catalogue().expect("catalogue"),
            Arc::new(FixedClock),
        )
        .with_mode(AiHistoryPurchaseMode::Shadow);
        assert_eq!(
            controls.resolve_mode().expect("pinned mode"),
            AiHistoryPurchaseMode::Shadow
        );
    }

    #[test]
    fn authority_probe_plans_the_registry_kind_verbatim() {
        // TS binds [assignmentId, userId, role, companyId, branchId,
        // departmentId]; absent scope binds SQL NULL and fails closed.
        let values = vec![
            Value::String("assignment-one".into()),
            Value::String("user-one".into()),
            Value::String("legal_manager".into()),
            Value::String("company-one".into()),
            Value::Null,
            Value::String("department-one".into()),
        ];
        let planned =
            plan_legal_read(LEGAL_RD_PURCHASE_AUTHORITY_READ, &values).expect("authority plan");
        assert_eq!(
            planned.sql,
            legal_read_plan_sql(LEGAL_RD_PURCHASE_AUTHORITY_READ).unwrap()
        );
        assert_eq!(planned.values.len(), 6);
        assert!(
            planned
                .sql
                .contains("iam_role_allows(g.role,g.company_id,'legal.read')")
        );
        let numbered = numbered(&planned.sql);
        assert!(!numbered.contains('?'), "{numbered}");
        for index in 1..=6 {
            assert!(numbered.contains(&format!("${index}")), "{numbered}");
        }
    }
}

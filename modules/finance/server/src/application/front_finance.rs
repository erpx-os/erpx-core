//! Front catch-all finance executors (census G2/G6/P16): `moneyContext`,
//! `saveCurrencyPreference` and `frontTaxDocumentView` over finance-owned
//! ports. Order mirrors the retained TS: the preference ISO refine runs
//! before any store call (route schema before `ready`/commit); money
//! reads assemble in the domain; the tax view delegates to the existing
//! hospitality use case unchanged.
use crate::application::hospitality_tax_documents::{
    HospitalityTaxDocuments, TaxDocumentActor, TaxDocumentPorts,
};
use crate::domain::company_money::{CurrencyRules, ManualRate, PreferenceResult};
use crate::domain::front_finance::{
    FrontMoneyActor, assemble_money_context, validate_preference_currency,
};
use crate::domain::hospitality_tax_documents::TaxDocumentView;
use erpx_platform_shared_server::public::BusinessError;
use erpx_workflow_server::public::commands::CommandActor;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

pub type FrontMoneyFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// One money-context read bundle (retained `Promise.all` facts).
pub struct FrontMoneyReads {
    pub settings: Option<String>,
    pub preference: Option<String>,
    pub scales: BTreeMap<String, i64>,
    pub rates: Vec<ManualRate>,
    pub currencies: Vec<crate::domain::company_money::CurrencyView>,
}

/// Owner store port: context reads and the idempotent preference
/// commit (`money.preference.set`) on the caller's transaction.
pub trait FrontMoneyStore: Send {
    fn reads<'a>(&'a mut self, actor: &'a FrontMoneyActor)
    -> FrontMoneyFuture<'a, FrontMoneyReads>;
    fn commit_preference<'a>(
        &'a mut self,
        command_actor: &'a CommandActor,
        currency: &'a str,
        key: &'a str,
        now: i64,
    ) -> FrontMoneyFuture<'a, PreferenceResult>;
}

/// G2 `moneyContext(actor)`. The front ingress pins `canConfirmRate`
/// to `false` over the returned object; the holdings value computed
/// here stays the retained one.
pub async fn front_money_context<S: FrontMoneyStore>(
    store: &mut S,
    actor: &FrontMoneyActor,
) -> Result<crate::domain::company_money::MoneyContext, BusinessError> {
    let reads = store.reads(actor).await?;
    Ok(assemble_money_context(
        actor,
        reads.settings,
        reads.preference,
        reads.scales,
        reads.rates,
        reads.currencies,
    ))
}

/// P16 `saveCurrencyPreference(actor, {currency}, key)`. The ISO
/// refine (422 `INVALID_CURRENCY`, verbatim) gates every store call,
/// exactly as the retained route parsed `preferenceSchema` before
/// `saveCurrencyPreference`.
pub async fn front_save_money_preference<S: FrontMoneyStore>(
    store: &mut S,
    rules: &CurrencyRules,
    command_actor: &CommandActor,
    currency: &str,
    key: &str,
    now: i64,
) -> Result<PreferenceResult, BusinessError> {
    validate_preference_currency(rules, currency)?;
    store
        .commit_preference(command_actor, currency, key, now)
        .await
}

/// G6 `frontTaxDocumentView(actor, invoiceId, app)`. Delegates to the
/// existing use case: source must equal `app` (else the shared
/// `TAX_DOCUMENT_INVOICE_NOT_FOUND`) and `canReview` is pinned
/// `false`. The retained bad-uuid 500 stays at the front ingress,
/// which owns that quirk before this port is called.
pub async fn front_tax_document<P: TaxDocumentPorts>(
    ports: P,
    actor: &TaxDocumentActor,
    invoice_id: &str,
    app: &str,
) -> Result<TaxDocumentView, BusinessError> {
    HospitalityTaxDocuments::new(ports)
        .front_tax_document_view(actor, invoice_id, app)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::hospitality_tax_documents::{
        DecisionFacts, RecordFacts, TaxDocumentFuture, TaxDocumentRepository,
    };
    use crate::domain::company_money::{CurrencyDefinition, CurrencyView};
    use crate::domain::hospitality_tax_documents::{
        Document, Invoice, TaxDocumentCommand, TaxDocumentResult,
    };
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, UserId};
    use erpx_workflow_server::public::commands::{CommandField, WorkAuthority};

    fn rules() -> CurrencyRules {
        CurrencyRules::new(vec![
            CurrencyDefinition {
                code: "THB".to_owned(),
                scale: Some(2),
            },
            CurrencyDefinition {
                code: "USD".to_owned(),
                scale: Some(2),
            },
        ])
        .unwrap()
    }

    fn command_actor() -> CommandActor {
        CommandActor {
            user_id: UserId::new("u1").unwrap(),
            assignment_id: AssignmentId::new("a1").unwrap(),
            role: "cashier".to_owned(),
            company_id: CompanyId::new("c1").unwrap(),
            branch_id: CommandField::Null,
            department_id: CommandField::Null,
            authority: CommandField::Value(WorkAuthority {
                session_id: "s1".to_owned(),
                revision: 1,
                assignment_version: 1,
            }),
            iam: CommandField::Omitted,
            assignment_scope_kind: "holding".to_owned(),
            assignment_scope_node_id: None,
        }
    }

    #[derive(Default)]
    struct FakeStore {
        reads: Option<FrontMoneyReads>,
        committed: Option<(String, String, i64)>,
    }

    impl FrontMoneyStore for FakeStore {
        fn reads<'a>(
            &'a mut self,
            _actor: &'a FrontMoneyActor,
        ) -> FrontMoneyFuture<'a, FrontMoneyReads> {
            Box::pin(async move { Ok(self.reads.take().expect("reads bundle")) })
        }

        fn commit_preference<'a>(
            &'a mut self,
            _command_actor: &'a CommandActor,
            currency: &'a str,
            key: &'a str,
            now: i64,
        ) -> FrontMoneyFuture<'a, PreferenceResult> {
            Box::pin(async move {
                self.committed = Some((currency.to_owned(), key.to_owned(), now));
                Ok(PreferenceResult {
                    currency: currency.to_owned(),
                })
            })
        }
    }

    fn money_actor() -> FrontMoneyActor {
        FrontMoneyActor {
            user_id: "u1".to_owned(),
            company_id: "c1".to_owned(),
            branch_id: None,
            department_id: None,
            finance_approve: true,
        }
    }

    #[tokio::test]
    async fn money_context_assembles_store_reads() {
        let mut store = FakeStore {
            reads: Some(FrontMoneyReads {
                settings: Some("THB".to_owned()),
                preference: None,
                scales: BTreeMap::from([("THB".to_owned(), 2)]),
                rates: vec![],
                currencies: vec![CurrencyView {
                    code: "THB".to_owned(),
                    name: "Baht".to_owned(),
                    scale: Some(2),
                }],
            }),
            committed: None,
        };
        let context = front_money_context(&mut store, &money_actor())
            .await
            .unwrap();
        assert_eq!(context.company_id, "c1");
        assert_eq!(context.display_currency, "THB");
        assert!(context.can_confirm_rate);
        assert_eq!(context.scales.get("THB"), Some(&2));
        assert_eq!(context.currencies.len(), 1);
    }

    #[tokio::test]
    async fn preference_refine_gates_the_store() {
        let mut store = FakeStore::default();
        let actor = command_actor();
        let unknown =
            front_save_money_preference(&mut store, &rules(), &actor, "ZZZ", "key-123", 7)
                .await
                .unwrap_err();
        assert_eq!(unknown.code, "INVALID_CURRENCY");
        assert_eq!(unknown.message, "Use a current ISO 4217 code.");
        assert!(store.committed.is_none());

        let malformed =
            front_save_money_preference(&mut store, &rules(), &actor, "thb", "key-123", 7)
                .await
                .unwrap_err();
        assert_eq!(
            malformed.message,
            "Invalid string: must match pattern /^[A-Z]{3}$/"
        );
        assert!(store.committed.is_none());

        let saved = front_save_money_preference(&mut store, &rules(), &actor, "THB", "key-123", 7)
            .await
            .unwrap();
        assert_eq!(saved.currency, "THB");
        assert_eq!(
            store.committed,
            Some(("THB".to_owned(), "key-123".to_owned(), 7))
        );
    }

    struct StubRepository;
    impl TaxDocumentRepository for StubRepository {
        fn invoice<'a>(
            &'a mut self,
            _actor: &'a TaxDocumentActor,
            _invoice_id: &'a str,
        ) -> TaxDocumentFuture<'a, Option<Invoice>> {
            Box::pin(async move {
                Ok(Some(Invoice {
                    id: "00000000-0000-4000-8000-000000000001".to_owned(),
                    company_id: "c1".to_owned(),
                    source_type: "pos".to_owned(),
                    source_id: "sale-1".to_owned(),
                    currency: "THB".to_owned(),
                    total_minor: 1070,
                    tax_minor: 70,
                    status: "paid".to_owned(),
                    branch_id: Some("b1".to_owned()),
                }))
            })
        }
        fn document<'a>(
            &'a mut self,
            _invoice_id: &'a str,
            _document_id: &'a str,
        ) -> TaxDocumentFuture<'a, Option<Document>> {
            Box::pin(async move { Ok(None) })
        }
        fn documents<'a>(
            &'a mut self,
            _company_id: &'a str,
            _invoice_id: &'a str,
        ) -> TaxDocumentFuture<'a, Vec<Document>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn replay<'a>(
            &'a mut self,
            _actor: &'a TaxDocumentActor,
            _key: &'a str,
            _operation: &'a str,
            _record_id: &'a str,
            _command: &'a TaxDocumentCommand,
        ) -> TaxDocumentFuture<'a, Option<TaxDocumentResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn commit_record<'a>(
            &'a mut self,
            _facts: RecordFacts,
        ) -> TaxDocumentFuture<'a, TaxDocumentResult> {
            Box::pin(async move { unreachable!("view path") })
        }
        fn commit_decision<'a>(
            &'a mut self,
            _facts: DecisionFacts,
        ) -> TaxDocumentFuture<'a, TaxDocumentResult> {
            Box::pin(async move { unreachable!("view path") })
        }
    }

    struct StubPorts {
        repository: StubRepository,
    }

    impl TaxDocumentPorts for StubPorts {
        fn repository(&mut self) -> &mut dyn TaxDocumentRepository {
            &mut self.repository
        }
        fn ready<'a>(&'a mut self, _actor: &'a TaxDocumentActor) -> TaxDocumentFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn assert_enabled<'a>(
            &'a mut self,
            _actor: &'a TaxDocumentActor,
            _source: &'a str,
        ) -> TaxDocumentFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn has_permission(&self, actor: &TaxDocumentActor, permission: &str) -> bool {
            actor.has_permission(permission)
        }
        fn now(&self) -> i64 {
            0
        }
        fn new_id(&self) -> String {
            "doc-1".to_owned()
        }
    }

    fn tax_actor() -> TaxDocumentActor {
        TaxDocumentActor {
            user_id: "u1".to_owned(),
            company_id: "c1".to_owned(),
            branch_id: Some("b1".to_owned()),
            department_id: None,
            beta: false,
            permissions: vec!["pos.read".to_owned(), "finance.approve".to_owned()],
        }
    }

    #[tokio::test]
    async fn front_tax_view_pins_review_off_and_hides_other_app() {
        let ports = StubPorts {
            repository: StubRepository,
        };
        let view = front_tax_document(
            ports,
            &tax_actor(),
            "00000000-0000-4000-8000-000000000001",
            "pos",
        )
        .await
        .unwrap();
        assert_eq!(view.invoice.source_type, "pos");
        assert!(!view.can_review);
        assert!(view.can_record == false);

        let ports = StubPorts {
            repository: StubRepository,
        };
        let error = front_tax_document(
            ports,
            &tax_actor(),
            "00000000-0000-4000-8000-000000000001",
            "pms",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "TAX_DOCUMENT_INVOICE_NOT_FOUND");
    }
}

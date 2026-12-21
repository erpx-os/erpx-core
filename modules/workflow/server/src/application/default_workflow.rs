use crate::domain::default_workflow::{Catalogue, Origin, Plan, Selection, plan};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use std::future::Future;
use std::pin::Pin;

pub trait SelectionStore<C>: Send + Sync {
    fn current<'a>(
        &'a mut self,
        connection: &'a mut C,
        company: &'a CompanyId,
        product: &'a str,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<Option<Selection>, PgTransactionError<BusinessError>>>
                + Send
                + 'a,
        >,
    >;

    fn install<'a>(
        &'a mut self,
        connection: &'a mut C,
        company: &'a CompanyId,
        selection: &'a Selection,
    ) -> Pin<
        Box<dyn Future<Output = Result<bool, PgTransactionError<BusinessError>>> + Send + 'a>,
    >;
}

fn source_invalid() -> PgTransactionError<BusinessError> {
    PgTransactionError::Business(BusinessError::new(
        FailureKind::Unavailable,
        "DEFAULT_WORKFLOW_SOURCE_INVALID",
        "The stored default workflow selection is invalid.",
    ))
}

fn selection_missing() -> PgTransactionError<BusinessError> {
    PgTransactionError::Business(BusinessError::new(
        FailureKind::Unavailable,
        "DEFAULT_WORKFLOW_SELECTION_MISSING",
        "No active workflow selection is installed for this company and product.",
    ))
}

fn selection_stale() -> PgTransactionError<BusinessError> {
    PgTransactionError::Business(BusinessError::new(
        FailureKind::Unavailable,
        "DEFAULT_WORKFLOW_SELECTION_STALE",
        "The active workflow selection is no longer supported by the catalogue.",
    ))
}

impl SelectionStore<()> for () {
    fn current<'a>(
        &'a mut self,
        _connection: &'a mut (),
        _company: &'a CompanyId,
        _product: &'a str,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<Option<Selection>, PgTransactionError<BusinessError>>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async {
            Err(PgTransactionError::Business(BusinessError::new(
                FailureKind::Unavailable,
                "DEFAULT_WORKFLOW_STORE_UNAVAILABLE",
                "No default workflow selection store is bound.",
            )))
        })
    }

    fn install<'a>(
        &'a mut self,
        _connection: &'a mut (),
        _company: &'a CompanyId,
        _selection: &'a Selection,
    ) -> Pin<Box<dyn Future<Output = Result<bool, PgTransactionError<BusinessError>>> + Send + 'a>>
    {
        Box::pin(async {
            Err(PgTransactionError::Business(BusinessError::new(
                FailureKind::Unavailable,
                "DEFAULT_WORKFLOW_STORE_UNAVAILABLE",
                "No default workflow selection store is bound.",
            )))
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Outcome {
    Installed(Selection),
    Preserved(Selection),
    AlreadyDefault(Selection),
}

pub async fn initialize<C>(
    connection: &mut C,
    store: &mut impl SelectionStore<C>,
    company: &CompanyId,
    product: &str,
    catalogue: &Catalogue,
) -> Result<Outcome, PgTransactionError<BusinessError>> {
    let current = store.current(connection, company, product).await?;
    match plan(product, catalogue, current.as_ref()).map_err(PgTransactionError::Business)? {
        Plan::Install(default) => {
            let selection = Selection {
                product: default.product,
                workflow: default.workflow,
                version: default.version,
                origin: Origin::Default,
            };
            if store.install(connection, company, &selection).await? {
                return Ok(Outcome::Installed(selection));
            }
            let winner = store
                .current(connection, company, product)
                .await?
                .ok_or_else(source_invalid)?;
            match plan(product, catalogue, Some(&winner)).map_err(PgTransactionError::Business)? {
                Plan::Keep(existing) => Ok(Outcome::Preserved(existing)),
                Plan::Current(existing) => Ok(Outcome::AlreadyDefault(existing)),
                Plan::Install(_) => Err(source_invalid()),
            }
        }
        Plan::Keep(selection) => Ok(Outcome::Preserved(selection)),
        Plan::Current(selection) => Ok(Outcome::AlreadyDefault(selection)),
    }
}

pub async fn require_active_selection<C>(
    connection: &mut C,
    store: &mut impl SelectionStore<C>,
    company: &CompanyId,
    product: &str,
    catalogue: &Catalogue,
) -> Result<Selection, PgTransactionError<BusinessError>> {
    let current = store.current(connection, company, product).await?;
    let selection = current.ok_or_else(selection_missing)?;
    match plan(product, catalogue, Some(&selection)).map_err(PgTransactionError::Business)? {
        Plan::Keep(selection) => Ok(selection),
        Plan::Current(selection) => {
            let supported = catalogue
                .default_for(product)
                .map_err(PgTransactionError::Business)?;
            if selection.workflow == supported.workflow && selection.version == supported.version {
                Ok(selection)
            } else {
                Err(selection_stale())
            }
        }
        Plan::Install(_) => Err(source_invalid()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::default_workflow::WorkflowDefault;
    use std::collections::hash_map::Entry;
    use std::collections::HashMap;

    #[derive(Default)]
    struct MemoryStore {
        values: HashMap<(String, String), Selection>,
        installs: usize,
    }

    impl SelectionStore<()> for MemoryStore {
        fn current<'a>(
            &'a mut self,
            _connection: &'a mut (),
            company: &'a CompanyId,
            product: &'a str,
        ) -> Pin<
            Box<
                dyn Future<Output = Result<Option<Selection>, PgTransactionError<BusinessError>>>
                    + Send
                    + 'a,
            >,
        > {
            Box::pin(async move {
                Ok(self
                    .values
                    .get(&(company.as_str().to_owned(), product.to_owned()))
                    .cloned())
            })
        }

        fn install<'a>(
            &'a mut self,
            _connection: &'a mut (),
            company: &'a CompanyId,
            selection: &'a Selection,
        ) -> Pin<Box<dyn Future<Output = Result<bool, PgTransactionError<BusinessError>>> + Send + 'a>>
        {
            Box::pin(async move {
                self.installs += 1;
                match self
                    .values
                    .entry((company.as_str().to_owned(), selection.product.clone()))
                {
                    Entry::Vacant(slot) => {
                        slot.insert(selection.clone());
                        Ok(true)
                    }
                    Entry::Occupied(_) => Ok(false),
                }
            })
        }
    }

    struct RacingStore {
        installs: usize,
        reads: usize,
        winner: Selection,
    }

    impl SelectionStore<()> for RacingStore {
        fn current<'a>(
            &'a mut self,
            _connection: &'a mut (),
            _company: &'a CompanyId,
            _product: &'a str,
        ) -> Pin<
            Box<
                dyn Future<Output = Result<Option<Selection>, PgTransactionError<BusinessError>>>
                    + Send
                    + 'a,
            >,
        > {
            Box::pin(async move {
                self.reads += 1;
                Ok(if self.reads == 1 {
                    None
                } else {
                    Some(self.winner.clone())
                })
            })
        }

        fn install<'a>(
            &'a mut self,
            _connection: &'a mut (),
            _company: &'a CompanyId,
            _selection: &'a Selection,
        ) -> Pin<Box<dyn Future<Output = Result<bool, PgTransactionError<BusinessError>>> + Send + 'a>>
        {
            Box::pin(async move {
                self.installs += 1;
                Ok(false)
            })
        }
    }

    fn company() -> CompanyId {
        CompanyId::new("company-1").unwrap()
    }

    fn catalogue() -> Catalogue {
        Catalogue::new([WorkflowDefault::new("finance", "approve", 3).unwrap()]).unwrap()
    }

    #[tokio::test]
    async fn installs_once_and_is_idempotent() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        let first = initialize(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue(),
        )
        .await
        .unwrap();
        assert!(matches!(first, Outcome::Installed(ref taken) if taken.version == 3));
        let second = initialize(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue(),
        )
        .await
        .unwrap();
        assert!(matches!(second, Outcome::AlreadyDefault(_)));
        assert_eq!(store.installs, 1);
    }

    #[tokio::test]
    async fn preserves_published_customization_without_write() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            Selection {
                product: "finance".to_owned(),
                workflow: "custom".to_owned(),
                version: 2,
                origin: Origin::Published,
            },
        );
        let outcome = initialize(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue(),
        )
        .await
        .unwrap();
        assert!(matches!(outcome, Outcome::Preserved(ref taken) if taken.workflow == "custom"));
        assert_eq!(store.installs, 0);
    }

    #[tokio::test]
    async fn concurrent_published_choice_is_preserved_not_installed() {
        let mut connection = ();
        let mut store = RacingStore {
            installs: 0,
            reads: 0,
            winner: Selection {
                product: "finance".to_owned(),
                workflow: "custom".to_owned(),
                version: 2,
                origin: Origin::Published,
            },
        };
        let outcome = initialize(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue(),
        )
        .await
        .unwrap();
        assert!(
            matches!(outcome, Outcome::Preserved(ref taken) if taken.workflow == "custom" && taken.origin == Origin::Published),
            "{outcome:?}"
        );
        assert_eq!(store.installs, 1);
        assert_eq!(store.reads, 2);
    }

    #[tokio::test]
    async fn concurrent_default_choice_is_already_default_not_installed() {
        let mut connection = ();
        let mut store = RacingStore {
            installs: 0,
            reads: 0,
            winner: Selection {
                product: "finance".to_owned(),
                workflow: "approve".to_owned(),
                version: 3,
                origin: Origin::Default,
            },
        };
        let outcome = initialize(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue(),
        )
        .await
        .unwrap();
        assert!(
            matches!(outcome, Outcome::AlreadyDefault(ref taken) if taken.version == 3),
            "{outcome:?}"
        );
        assert_eq!(store.installs, 1);
        assert_eq!(store.reads, 2);
    }

    #[tokio::test]
    async fn fails_closed_without_catalogue_default() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        let error = initialize(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &Catalogue::default(),
        )
        .await
        .unwrap_err();
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.code, "DEFAULT_WORKFLOW_ABSENT");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(store.installs, 0);
    }

    #[tokio::test]
    async fn rejects_wrong_product_without_write() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            Selection {
                product: "people".to_owned(),
                workflow: "review".to_owned(),
                version: 1,
                origin: Origin::Published,
            },
        );
        let error = initialize(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue(),
        )
        .await
        .unwrap_err();
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.code, "DEFAULT_WORKFLOW_PRODUCT_MISMATCH");
        assert_eq!(store.installs, 0);
    }

    #[tokio::test]
    async fn require_rejects_missing_store() {
        let mut connection = ();
        let mut store = ();
        let error = require_active_selection(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue(),
        )
        .await
        .unwrap_err();
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.code, "DEFAULT_WORKFLOW_STORE_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[tokio::test]
    async fn require_rejects_missing_selection_without_install() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        let error = require_active_selection(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue(),
        )
        .await
        .unwrap_err();
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_MISSING");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(store.installs, 0);
        assert!(store.values.is_empty());
    }

    #[tokio::test]
    async fn require_rejects_selection_for_other_company_without_install() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        store.values.insert(
            ("company-2".to_owned(), "finance".to_owned()),
            Selection {
                product: "finance".to_owned(),
                workflow: "approve".to_owned(),
                version: 3,
                origin: Origin::Default,
            },
        );
        let error = require_active_selection(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue(),
        )
        .await
        .unwrap_err();
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_MISSING");
        assert_eq!(store.installs, 0);
    }

    #[tokio::test]
    async fn require_rejects_invalid_selection_without_install() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            Selection {
                product: "finance".to_owned(),
                workflow: "custom".to_owned(),
                version: 0,
                origin: Origin::Published,
            },
        );
        let error = require_active_selection(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue(),
        )
        .await
        .unwrap_err();
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.code, "DEFAULT_WORKFLOW_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(store.installs, 0);
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            Selection {
                product: "finance".to_owned(),
                workflow: String::new(),
                version: 2,
                origin: Origin::Published,
            },
        );
        let error = require_active_selection(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue(),
        )
        .await
        .unwrap_err();
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.code, "DEFAULT_WORKFLOW_INVALID");
        assert_eq!(store.installs, 0);
    }

    #[tokio::test]
    async fn require_rejects_invalid_product_without_install() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        store.values.insert(
            ("company-1".to_owned(), String::new()),
            Selection {
                product: String::new(),
                workflow: "custom".to_owned(),
                version: 1,
                origin: Origin::Published,
            },
        );
        let error = require_active_selection(
            &mut connection,
            &mut store,
            &company(),
            "",
            &catalogue(),
        )
        .await
        .unwrap_err();
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.code, "DEFAULT_WORKFLOW_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(store.installs, 0);
    }

    #[tokio::test]
    async fn require_rejects_wrong_product_without_install() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            Selection {
                product: "people".to_owned(),
                workflow: "review".to_owned(),
                version: 1,
                origin: Origin::Published,
            },
        );
        let error = require_active_selection(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue(),
        )
        .await
        .unwrap_err();
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.code, "DEFAULT_WORKFLOW_PRODUCT_MISMATCH");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(store.installs, 0);
    }

    #[tokio::test]
    async fn require_rejects_stale_default_version_without_install() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            Selection {
                product: "finance".to_owned(),
                workflow: "approve".to_owned(),
                version: 2,
                origin: Origin::Default,
            },
        );
        let error = require_active_selection(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue(),
        )
        .await
        .unwrap_err();
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_STALE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(store.installs, 0);
    }

    #[tokio::test]
    async fn require_rejects_stale_default_workflow_without_install() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            Selection {
                product: "finance".to_owned(),
                workflow: "legacy".to_owned(),
                version: 3,
                origin: Origin::Default,
            },
        );
        let error = require_active_selection(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue(),
        )
        .await
        .unwrap_err();
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SELECTION_STALE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(store.installs, 0);
    }

    #[tokio::test]
    async fn require_rejects_default_without_catalogue_default() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            Selection {
                product: "finance".to_owned(),
                workflow: "approve".to_owned(),
                version: 3,
                origin: Origin::Default,
            },
        );
        let error = require_active_selection(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &Catalogue::default(),
        )
        .await
        .unwrap_err();
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.code, "DEFAULT_WORKFLOW_ABSENT");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(store.installs, 0);
    }

    #[tokio::test]
    async fn require_rejects_default_with_ambiguous_catalogue() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            Selection {
                product: "finance".to_owned(),
                workflow: "a".to_owned(),
                version: 1,
                origin: Origin::Default,
            },
        );
        let ambiguous = Catalogue::new([
            WorkflowDefault::new("finance", "a", 1).unwrap(),
            WorkflowDefault::new("finance", "b", 1).unwrap(),
        ])
        .unwrap();
        let error = require_active_selection(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &ambiguous,
        )
        .await
        .unwrap_err();
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.code, "DEFAULT_WORKFLOW_AMBIGUOUS");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(store.installs, 0);
    }

    #[tokio::test]
    async fn require_accepts_current_default() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            Selection {
                product: "finance".to_owned(),
                workflow: "approve".to_owned(),
                version: 3,
                origin: Origin::Default,
            },
        );
        let selection = require_active_selection(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue(),
        )
        .await
        .unwrap();
        assert_eq!(selection.workflow, "approve");
        assert_eq!(selection.version, 3);
        assert_eq!(selection.origin, Origin::Default);
        assert_eq!(store.installs, 0);
    }

    #[tokio::test]
    async fn require_accepts_valid_published_choice() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            Selection {
                product: "finance".to_owned(),
                workflow: "custom".to_owned(),
                version: 2,
                origin: Origin::Published,
            },
        );
        let selection = require_active_selection(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue(),
        )
        .await
        .unwrap();
        assert_eq!(selection.workflow, "custom");
        assert_eq!(selection.version, 2);
        assert_eq!(selection.origin, Origin::Published);
        assert_eq!(store.installs, 0);
        let mut empty_connection = ();
        let mut empty_store = MemoryStore::default();
        empty_store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            Selection {
                product: "finance".to_owned(),
                workflow: "custom".to_owned(),
                version: 2,
                origin: Origin::Published,
            },
        );
        let selection = require_active_selection(
            &mut empty_connection,
            &mut empty_store,
            &company(),
            "finance",
            &Catalogue::default(),
        )
        .await
        .unwrap();
        assert_eq!(selection.workflow, "custom");
        assert_eq!(empty_store.installs, 0);
    }
}

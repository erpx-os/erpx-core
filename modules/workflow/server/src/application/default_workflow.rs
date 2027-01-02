use crate::domain::default_workflow::{Catalogue, Origin, Plan, Selection, plan};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use std::future::Future;
use std::pin::Pin;

pub type SelectionFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, PgTransactionError<BusinessError>>> + Send + 'a>>;

pub trait SelectionStore<C>: Send + Sync {
    fn current<'a>(
        &'a mut self,
        connection: &'a mut C,
        company: &'a CompanyId,
        product: &'a str,
    ) -> SelectionFuture<'a, Option<Selection>>;

    fn install<'a>(
        &'a mut self,
        connection: &'a mut C,
        company: &'a CompanyId,
        selection: &'a Selection,
    ) -> SelectionFuture<'a, bool>;

    fn replace<'a>(
        &'a mut self,
        connection: &'a mut C,
        company: &'a CompanyId,
        expected: &'a Selection,
        selection: &'a Selection,
    ) -> SelectionFuture<'a, bool> {
        if expected.origin != Origin::Default
            || selection.origin != Origin::Default
            || expected.product != selection.product
        {
            return Box::pin(async { Err(source_invalid()) });
        }
        self.install(connection, company, selection)
    }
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
            let installed = match &current {
                Some(expected) => {
                    store
                        .replace(connection, company, expected, &selection)
                        .await?
                }
                None => store.install(connection, company, &selection).await?,
            };
            if installed {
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
        Plan::Keep(selection) => {
            catalogue
                .default_for(product)
                .map_err(PgTransactionError::Business)?;
            Ok(Outcome::Preserved(selection))
        }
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
        Plan::Keep(selection) => {
            catalogue
                .default_for(product)
                .map_err(PgTransactionError::Business)?;
            Ok(selection)
        }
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
        Plan::Install(_) => Err(selection_stale()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::default_workflow::WorkflowDefault;
    use std::collections::HashMap;
    use std::collections::hash_map::Entry;

    #[derive(Default)]
    struct MemoryStore {
        values: HashMap<(String, String), Selection>,
        installs: usize,
        replaces: usize,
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
        ) -> Pin<
            Box<dyn Future<Output = Result<bool, PgTransactionError<BusinessError>>> + Send + 'a>,
        > {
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

        fn replace<'a>(
            &'a mut self,
            _connection: &'a mut (),
            company: &'a CompanyId,
            expected: &'a Selection,
            selection: &'a Selection,
        ) -> SelectionFuture<'a, bool> {
            Box::pin(async move {
                self.replaces += 1;
                let key = (company.as_str().to_owned(), selection.product.clone());
                let hit = self.values.get(&key) == Some(expected)
                    && expected.origin == Origin::Default
                    && selection.origin == Origin::Default
                    && expected.product == selection.product;
                if hit {
                    self.values.insert(key, selection.clone());
                }
                Ok(hit)
            })
        }
    }

    struct RacingStore {
        installs: usize,
        reads: usize,
        first: Option<Selection>,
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
                    self.first.clone()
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
        ) -> Pin<
            Box<dyn Future<Output = Result<bool, PgTransactionError<BusinessError>>> + Send + 'a>,
        > {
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

    fn retired() -> Selection {
        Selection {
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            version: 2,
            origin: Origin::Default,
        }
    }

    fn successor() -> Selection {
        Selection {
            product: "finance".to_owned(),
            workflow: "approve".to_owned(),
            version: 3,
            origin: Origin::Default,
        }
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
        assert_eq!(store.replaces, 0);
    }

    #[tokio::test]
    async fn upgrades_retired_default_version_once() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            retired(),
        );
        let first = initialize(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue(),
        )
        .await
        .unwrap();
        assert!(matches!(first, Outcome::Installed(ref taken) if *taken == successor()));
        assert_eq!(
            store.values.get(&("company-1".to_owned(), "finance".to_owned())),
            Some(&successor())
        );
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 1);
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
        assert_eq!(store.replaces, 1);
    }

    #[tokio::test]
    async fn upgrades_retired_default_workflow() {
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
        let outcome = initialize(
            &mut connection,
            &mut store,
            &company(),
            "finance",
            &catalogue(),
        )
        .await
        .unwrap();
        assert!(matches!(outcome, Outcome::Installed(ref taken) if *taken == successor()));
        assert_eq!(
            store.values.get(&("company-1".to_owned(), "finance".to_owned())),
            Some(&successor())
        );
        assert_eq!(store.installs, 0);
        assert_eq!(store.replaces, 1);
    }

    #[tokio::test]
    async fn replace_never_overwrites_published_or_changed_default() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        let id = company();
        let published = Selection {
            product: "finance".to_owned(),
            workflow: "custom".to_owned(),
            version: 2,
            origin: Origin::Published,
        };
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            published.clone(),
        );
        assert!(
            !store
                .replace(&mut connection, &id, &published, &successor())
                .await
                .unwrap()
        );
        assert_eq!(
            store.values.get(&("company-1".to_owned(), "finance".to_owned())),
            Some(&published)
        );
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            Selection {
                product: "finance".to_owned(),
                workflow: "approve".to_owned(),
                version: 9,
                origin: Origin::Default,
            },
        );
        assert!(
            !store
                .replace(&mut connection, &id, &retired(), &successor())
                .await
                .unwrap()
        );
        assert_eq!(
            store
                .values
                .get(&("company-1".to_owned(), "finance".to_owned()))
                .map(|taken| taken.version),
            Some(9)
        );
        let mut empty = MemoryStore::default();
        assert!(
            !empty
                .replace(&mut connection, &id, &retired(), &successor())
                .await
                .unwrap()
        );
        assert!(empty.values.is_empty());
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
            first: None,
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
            first: None,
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
    async fn concurrent_published_choice_wins_over_retired_replace() {
        let mut connection = ();
        let mut store = RacingStore {
            installs: 0,
            reads: 0,
            first: Some(retired()),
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
    async fn concurrent_successor_wins_over_retired_replace() {
        let mut connection = ();
        let mut store = RacingStore {
            installs: 0,
            reads: 0,
            first: Some(retired()),
            winner: successor(),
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
            matches!(outcome, Outcome::AlreadyDefault(ref taken) if *taken == successor()),
            "{outcome:?}"
        );
        assert_eq!(store.installs, 1);
        assert_eq!(store.reads, 2);
    }

    #[tokio::test]
    async fn concurrent_changed_retired_default_fails_closed() {
        let mut connection = ();
        let mut store = RacingStore {
            installs: 0,
            reads: 0,
            first: Some(retired()),
            winner: Selection {
                product: "finance".to_owned(),
                workflow: "legacy".to_owned(),
                version: 3,
                origin: Origin::Default,
            },
        };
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
        assert_eq!(error.code, "DEFAULT_WORKFLOW_SOURCE_INVALID");
        assert_eq!(error.kind, FailureKind::Unavailable);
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
        let error =
            require_active_selection(&mut connection, &mut store, &company(), "", &catalogue())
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
    async fn require_rejects_retired_default_as_stale_without_write() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            retired(),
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
        assert_eq!(store.replaces, 0);
        assert_eq!(
            store.values.get(&("company-1".to_owned(), "finance".to_owned())),
            Some(&retired())
        );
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
    }

    #[tokio::test]
    async fn require_rejects_published_without_published_default() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        let published = Selection {
            product: "finance".to_owned(),
            workflow: "custom".to_owned(),
            version: 2,
            origin: Origin::Published,
        };
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            published.clone(),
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
        assert_eq!(
            store.values.get(&("company-1".to_owned(), "finance".to_owned())),
            Some(&published)
        );
        let ambiguous = Catalogue::new([
            WorkflowDefault::new("finance", "a", 1).unwrap(),
            WorkflowDefault::new("finance", "b", 1).unwrap(),
        ])
        .unwrap();
        let error = require_active_selection(
            &mut connection, &mut store, &company(), "finance", &ambiguous,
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
    async fn reinstall_rejects_published_without_published_default() {
        let mut connection = ();
        let mut store = MemoryStore::default();
        let published = Selection {
            product: "finance".to_owned(),
            workflow: "custom".to_owned(),
            version: 2,
            origin: Origin::Published,
        };
        store.values.insert(
            ("company-1".to_owned(), "finance".to_owned()),
            published.clone(),
        );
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
        assert_eq!(store.replaces, 0);
        assert_eq!(
            store.values.get(&("company-1".to_owned(), "finance".to_owned())),
            Some(&published)
        );
    }
}

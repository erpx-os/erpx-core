//! Front company catalogue loading ported from
//! `application/front-quick-access.ts` (`createFrontQuickAccessService`).
//! Composition supplies the ports: workspace choices and active-company rows
//! (organization owner) and the per-company Front app entry (work-projection
//! `frontCompanyApp`). Only the entry's locations decide visibility, exactly
//! as in TS (`entry?.locations.length`).

use crate::domain::front_app::FrontAppKind;
use crate::domain::front_quick_access::FrontCompanyChoice;
use erpx_platform_shared_server::public::BusinessError;

/// The catalogue-relevant slice of a workspace choice. `Platform` mirrors the
/// TS platform-kind choice, which the catalogue filter drops.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FrontWorkspaceChoice {
    Holding {
        holding_slug: String,
        companies: Vec<FrontWorkspaceCompany>,
    },
    Platform,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontWorkspaceCompany {
    pub id: String,
    pub label: String,
}

/// One active-company row (`frontActiveCompanies`): the company id and its
/// current slug.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontActiveCompany {
    pub id: String,
    pub slug: String,
}

/// One Front location of a company entry (TS `FrontLocation`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontLocationFact {
    pub key: String,
    pub label: String,
    pub path: String,
}

/// The catalogue-relevant slice of a Front company app entry: its locations.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontCompanyAppFact {
    pub locations: Vec<FrontLocationFact>,
}

pub trait FrontCataloguePorts: Send + Sync {
    fn workspaces<'a>(
        &'a self,
    ) -> impl Future<Output = Result<Vec<FrontWorkspaceChoice>, BusinessError>> + Send + 'a;

    fn active_companies<'a>(
        &'a self,
        holding: &'a str,
        ids: &'a [String],
    ) -> impl Future<Output = Result<Vec<FrontActiveCompany>, BusinessError>> + Send + 'a;

    fn front_company_app<'a>(
        &'a self,
        holding: &'a str,
        slug: &'a str,
        app: FrontAppKind,
    ) -> impl Future<Output = Result<Option<FrontCompanyAppFact>, BusinessError>> + Send + 'a;
}

/// Port of `frontCompanyChoices(app)`: holding-kind choices only; a company
/// survives when an active row matches its id (the first matching row wins,
/// and its slug forms the `company:{holding}:{slug}` pin id) and its Front
/// app entry for `app` has at least one location. A failed entry lookup
/// drops the company (TS `.catch(() => null)`); workspace and active-company
/// failures propagate. Result order mirrors the choice/company order.
pub async fn front_company_choices<P: FrontCataloguePorts>(
    ports: &P,
    app: FrontAppKind,
) -> Result<Vec<FrontCompanyChoice>, BusinessError> {
    let mut candidates = Vec::new();
    for choice in ports.workspaces().await? {
        let FrontWorkspaceChoice::Holding {
            holding_slug,
            companies,
        } = choice
        else {
            continue;
        };
        let ids: Vec<String> = companies.iter().map(|company| company.id.clone()).collect();
        let rows = ports.active_companies(&holding_slug, &ids).await?;
        for company in &companies {
            if let Some(row) = rows.iter().find(|row| row.id == company.id) {
                candidates.push(FrontCompanyChoice {
                    id: format!("company:{holding_slug}:{}", row.slug),
                    label: company.label.clone(),
                    holding: holding_slug.clone(),
                    slug: row.slug.clone(),
                });
            }
        }
    }
    let mut choices = Vec::new();
    for company in candidates {
        let entry = ports
            .front_company_app(&company.holding, &company.slug, app)
            .await
            .ok()
            .flatten();
        if entry.is_some_and(|entry| !entry.locations.is_empty()) {
            choices.push(company);
        }
    }
    Ok(choices)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;
    use std::collections::HashMap;
    use std::sync::Mutex;

    struct Fake {
        workspaces: Result<Vec<FrontWorkspaceChoice>, &'static str>,
        active: HashMap<String, Result<Vec<FrontActiveCompany>, &'static str>>,
        apps: HashMap<(String, String), Result<Option<FrontCompanyAppFact>, &'static str>>,
        active_calls: Mutex<Vec<(String, Vec<String>)>>,
        app_calls: Mutex<Vec<(String, String, FrontAppKind)>>,
    }

    impl Default for Fake {
        fn default() -> Self {
            Self {
                workspaces: Ok(Vec::new()),
                active: HashMap::new(),
                apps: HashMap::new(),
                active_calls: Mutex::new(Vec::new()),
                app_calls: Mutex::new(Vec::new()),
            }
        }
    }

    fn err(message: &'static str) -> BusinessError {
        BusinessError::new(FailureKind::Conflict, "FAKE", message)
    }

    impl FrontCataloguePorts for Fake {
        async fn workspaces(&self) -> Result<Vec<FrontWorkspaceChoice>, BusinessError> {
            match &self.workspaces {
                Ok(choices) => Ok(choices.clone()),
                Err(message) => Err(err(message)),
            }
        }

        async fn active_companies(
            &self,
            holding: &str,
            ids: &[String],
        ) -> Result<Vec<FrontActiveCompany>, BusinessError> {
            self.active_calls
                .lock()
                .expect("lock")
                .push((holding.into(), ids.to_vec()));
            match self.active.get(holding) {
                Some(Ok(rows)) => Ok(rows.clone()),
                Some(Err(message)) => Err(err(message)),
                None => Ok(Vec::new()),
            }
        }

        async fn front_company_app(
            &self,
            holding: &str,
            slug: &str,
            app: FrontAppKind,
        ) -> Result<Option<FrontCompanyAppFact>, BusinessError> {
            self.app_calls
                .lock()
                .expect("lock")
                .push((holding.into(), slug.into(), app));
            match self.apps.get(&(holding.to_owned(), slug.to_owned())) {
                Some(Ok(entry)) => Ok(entry.clone()),
                Some(Err(message)) => Err(err(message)),
                None => Ok(None),
            }
        }
    }

    fn company(id: &str, label: &str) -> FrontWorkspaceCompany {
        FrontWorkspaceCompany {
            id: id.into(),
            label: label.into(),
        }
    }

    fn holding(slug: &str, companies: Vec<FrontWorkspaceCompany>) -> FrontWorkspaceChoice {
        FrontWorkspaceChoice::Holding {
            holding_slug: slug.into(),
            companies,
        }
    }

    fn active(id: &str, slug: &str) -> FrontActiveCompany {
        FrontActiveCompany {
            id: id.into(),
            slug: slug.into(),
        }
    }

    fn entry_with_location() -> Option<FrontCompanyAppFact> {
        Some(FrontCompanyAppFact {
            locations: vec![FrontLocationFact {
                key: "holding:co-1".into(),
                label: "Company-wide".into(),
                path: "holding".into(),
            }],
        })
    }

    fn standard_fake() -> Fake {
        let mut fake = Fake {
            workspaces: Ok(vec![
                holding(
                    "acme",
                    vec![company("co-1", "Beta Co"), company("co-2", "Gone Co")],
                ),
                FrontWorkspaceChoice::Platform,
                holding("north", vec![company("co-3", "Delta Co")]),
            ]),
            ..Fake::default()
        };
        fake.active.insert(
            "acme".into(),
            // co-2 has no active row; co-1's slug differs from its id.
            Ok(vec![active("co-1", "beta")]),
        );
        fake.active
            .insert("north".into(), Ok(vec![active("co-3", "delta")]));
        fake.apps
            .insert(("acme".into(), "beta".into()), Ok(entry_with_location()));
        fake.apps.insert(
            ("north".into(), "delta".into()),
            Ok(Some(FrontCompanyAppFact {
                locations: Vec::new(),
            })),
        );
        fake
    }

    #[tokio::test]
    async fn keeps_only_active_companies_with_locations() {
        let fake = standard_fake();
        let choices = front_company_choices(&fake, FrontAppKind::Pms)
            .await
            .expect("choices");
        assert_eq!(
            choices,
            vec![FrontCompanyChoice {
                id: "company:acme:beta".into(),
                label: "Beta Co".into(),
                holding: "acme".into(),
                slug: "beta".into(),
            }]
        );
        // Platform choices never reach the active-company read, and the app
        // kind is passed through to every entry lookup.
        assert_eq!(
            *fake.active_calls.lock().expect("lock"),
            vec![
                ("acme".into(), vec!["co-1".into(), "co-2".into()]),
                ("north".into(), vec!["co-3".into()]),
            ]
        );
        assert_eq!(
            *fake.app_calls.lock().expect("lock"),
            vec![
                ("acme".into(), "beta".into(), FrontAppKind::Pms),
                ("north".into(), "delta".into(), FrontAppKind::Pms),
            ]
        );
    }

    #[tokio::test]
    async fn first_matching_active_row_wins() {
        let mut fake = Fake {
            workspaces: Ok(vec![holding("acme", vec![company("co-1", "Beta")])]),
            ..Fake::default()
        };
        fake.active.insert(
            "acme".into(),
            Ok(vec![active("co-1", "first"), active("co-1", "second")]),
        );
        fake.apps
            .insert(("acme".into(), "first".into()), Ok(entry_with_location()));
        let choices = front_company_choices(&fake, FrontAppKind::Pos)
            .await
            .expect("choices");
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].id, "company:acme:first");
        assert_eq!(choices[0].slug, "first");
    }

    #[tokio::test]
    async fn failed_or_missing_entry_drops_the_company() {
        let mut fake = Fake {
            workspaces: Ok(vec![holding(
                "acme",
                vec![
                    company("co-1", "Beta"),
                    company("co-2", "Gamma"),
                    company("co-3", "Delta"),
                ],
            )]),
            ..Fake::default()
        };
        fake.active.insert(
            "acme".into(),
            Ok(vec![
                active("co-1", "beta"),
                active("co-2", "gamma"),
                active("co-3", "delta"),
            ]),
        );
        fake.apps
            .insert(("acme".into(), "beta".into()), Err("boom"));
        // gamma: no entry fact at all (None). delta: present with a location.
        fake.apps
            .insert(("acme".into(), "delta".into()), Ok(entry_with_location()));
        let choices = front_company_choices(&fake, FrontAppKind::Pms)
            .await
            .expect("choices");
        assert_eq!(
            choices
                .iter()
                .map(|choice| choice.id.as_str())
                .collect::<Vec<_>>(),
            vec!["company:acme:delta"]
        );
    }

    #[tokio::test]
    async fn workspace_and_active_failures_propagate() {
        let fake = Fake {
            workspaces: Err("no workspaces"),
            ..Fake::default()
        };
        let error = front_company_choices(&fake, FrontAppKind::Pms)
            .await
            .expect_err("workspace error");
        assert_eq!(error.message, "no workspaces");

        let mut fake = Fake {
            workspaces: Ok(vec![holding("acme", vec![company("co-1", "Beta")])]),
            ..Fake::default()
        };
        fake.active.insert("acme".into(), Err("no active"));
        let error = front_company_choices(&fake, FrontAppKind::Pms)
            .await
            .expect_err("active error");
        assert_eq!(error.message, "no active");
    }

    #[tokio::test]
    async fn empty_catalogue_stays_empty() {
        let fake = Fake {
            workspaces: Ok(vec![FrontWorkspaceChoice::Platform]),
            ..Fake::default()
        };
        assert_eq!(
            front_company_choices(&fake, FrontAppKind::Pos)
                .await
                .expect("choices"),
            Vec::<FrontCompanyChoice>::new()
        );
        assert!(fake.active_calls.lock().expect("lock").is_empty());
    }
}

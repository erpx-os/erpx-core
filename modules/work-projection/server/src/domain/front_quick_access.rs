//! Front company catalogue projection ported from
//! `domain/front-quick-access.ts` (`FrontCompanyChoice`, `frontCompanyItems`).
//! Pure mapping only; loading the catalogue lives in
//! `application/front_quick_access.rs`.

use crate::domain::front_app::front_visible_path;

/// Mirror of the TS `FrontCompanyChoice` shape.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontCompanyChoice {
    pub id: String,
    pub label: String,
    pub holding: String,
    pub slug: String,
}

/// The `QuickAccessItem` fields `frontCompanyItems` sets: the company id and
/// label, the visible company path, the `brand` tone, and the `company` icon.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontCompanyItem {
    pub id: String,
    pub title: String,
    pub href: String,
    pub tone: &'static str,
    pub icon: &'static str,
}

/// Port of `frontCompanyItems`.
pub fn front_company_items(companies: &[FrontCompanyChoice]) -> Vec<FrontCompanyItem> {
    companies
        .iter()
        .map(|company| FrontCompanyItem {
            id: company.id.clone(),
            title: company.label.clone(),
            href: front_visible_path(&company.holding, &company.slug, &[]),
            tone: "brand",
            icon: "company",
        })
        .collect()
}

/// The available pin ids for a catalogue: `frontCompanyItems(choices)` mapped
/// to their ids, as the save path computes `availableIds`.
pub fn front_company_choice_ids(companies: &[FrontCompanyChoice]) -> Vec<String> {
    companies.iter().map(|company| company.id.clone()).collect()
}

/// One Front shelf action (`domain/front-quick-access.ts`): its pin id and
/// the permissions that offer it. Only ids feed the catch-all quick-access
/// scopes; titles/icons stay presentation-side.
pub struct FrontActionFact {
    pub id: &'static str,
    pub permissions: &'static [&'static str],
}

const POS_ACTIONS: &[FrontActionFact] = &[
    FrontActionFact {
        id: "sale",
        permissions: &["pos.sell"],
    },
    FrontActionFact {
        id: "kitchen",
        permissions: &["pos.kitchen"],
    },
    FrontActionFact {
        id: "shifts",
        permissions: &["pos.sell"],
    },
    FrontActionFact {
        id: "history",
        permissions: &["pos.read"],
    },
];

const PMS_ACTIONS: &[FrontActionFact] = &[
    FrontActionFact {
        id: "dashboard",
        permissions: &["pms.read"],
    },
    FrontActionFact {
        id: "reservations",
        permissions: &["pms.reservations"],
    },
    FrontActionFact {
        id: "front-desk",
        permissions: &["pms.frontdesk"],
    },
    FrontActionFact {
        id: "rooms",
        permissions: &["pms.housekeeping", "pms.maintenance"],
    },
    FrontActionFact {
        id: "housekeeping",
        permissions: &["pms.housekeeping", "pms.inspect"],
    },
    FrontActionFact {
        id: "guest-accounts",
        permissions: &["pms.cashier"],
    },
    FrontActionFact {
        id: "cashier",
        permissions: &["pms.cashier"],
    },
    FrontActionFact {
        id: "night-audit",
        permissions: &["pms.audit"],
    },
];

fn front_actions(app: crate::domain::front_app::FrontAppKind) -> &'static [FrontActionFact] {
    use crate::domain::front_app::FrontAppKind;
    match app {
        FrontAppKind::Pos => POS_ACTIONS,
        FrontAppKind::Pms => PMS_ACTIONS,
    }
}

/// Port of `frontActionIds`: every action id for the app, in table order
/// (the legacy-session picker scope).
pub fn front_action_ids(app: crate::domain::front_app::FrontAppKind) -> Vec<String> {
    front_actions(app)
        .iter()
        .map(|action| action.id.to_owned())
        .collect()
}

/// The ids of `frontActionItems(app, actor, '')`: actions where at least
/// one listed permission holds. `has_permission` replaces the TS
/// `hasPermission(actor, permission)` catalogue check; composition binds
/// the exact identity-catalogue predicate.
pub fn front_action_item_ids(
    app: crate::domain::front_app::FrontAppKind,
    has_permission: impl Fn(&str) -> bool,
) -> Vec<String> {
    front_actions(app)
        .iter()
        .filter(|action| {
            action
                .permissions
                .iter()
                .any(|permission| has_permission(permission))
        })
        .map(|action| action.id.to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(id: &str, label: &str, holding: &str, slug: &str) -> FrontCompanyChoice {
        FrontCompanyChoice {
            id: id.into(),
            label: label.into(),
            holding: holding.into(),
            slug: slug.into(),
        }
    }

    #[test]
    fn items_map_label_to_title_and_visible_path() {
        let companies = vec![
            choice("company:acme:beta", "Beta Co", "acme", "beta"),
            choice("company:acme:gamma co", "Gamma", "acme", "gamma co"),
        ];
        assert_eq!(
            front_company_items(&companies),
            vec![
                FrontCompanyItem {
                    id: "company:acme:beta".into(),
                    title: "Beta Co".into(),
                    href: "/acme/beta".into(),
                    tone: "brand",
                    icon: "company",
                },
                FrontCompanyItem {
                    id: "company:acme:gamma co".into(),
                    title: "Gamma".into(),
                    href: "/acme/gamma%20co".into(),
                    tone: "brand",
                    icon: "company",
                },
            ]
        );
    }

    #[test]
    fn choice_ids_are_the_item_ids_in_order() {
        let companies = vec![
            choice("company:acme:beta", "Beta", "acme", "beta"),
            choice("company:north:delta", "Delta", "north", "delta"),
        ];
        assert_eq!(
            front_company_choice_ids(&companies),
            vec!["company:acme:beta", "company:north:delta"]
        );
        assert_eq!(front_company_items(&[]), Vec::<FrontCompanyItem>::new());
        assert_eq!(front_company_choice_ids(&[]), Vec::<String>::new());
    }

    #[test]
    fn action_tables_match_ts_catalogue() {
        use crate::domain::front_app::FrontAppKind;
        assert_eq!(
            super::front_action_ids(FrontAppKind::Pos),
            ["sale", "kitchen", "shifts", "history"]
        );
        assert_eq!(
            super::front_action_ids(FrontAppKind::Pms),
            [
                "dashboard",
                "reservations",
                "front-desk",
                "rooms",
                "housekeeping",
                "guest-accounts",
                "cashier",
                "night-audit"
            ]
        );
        // Any-of permissions: housekeeping alone offers rooms + housekeeping.
        assert_eq!(
            super::front_action_item_ids(FrontAppKind::Pms, |permission| {
                permission == "pms.housekeeping"
            }),
            ["rooms", "housekeeping"]
        );
        assert!(super::front_action_item_ids(FrontAppKind::Pos, |_| false).is_empty());
    }
}

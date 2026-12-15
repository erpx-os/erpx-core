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
}

//! Pure workspace-choice presentation (ports of
//! `domain/workspace-choices.ts` + `buildWorkspaceHoldingChoice` from
//! work-projection-ui `workspace-choice.ts`, as consumed by the retained
//! `workspaceChoices` / `workspaceChoicesForAssignment` application).
//!
//! Destinations are `workspaceHref(scope)` values whose
//! `canonicalUiHref` rewrite is the identity for plain
//! `/holdings/<slug>(/branches/<slug>)(/departments/<slug>)?/home`
//! shapes (pinned by `tests/unit/identity_access/workspace-choices.test.ts`).
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// One Holding identity (`WorkspaceHoldingIdentity`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HoldingIdentity {
    pub id: String,
    pub slug: String,
    pub display_name: String,
}

/// One assignment row (`AssignmentRow`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssignmentRow {
    pub role: String,
    pub company_id: String,
    pub company_name: String,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
}

/// One branch/department node row (`NodeRow`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NodeRow {
    pub id: String,
    pub kind: String,
    pub slug: String,
    pub display_name: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub branch_slug: Option<String>,
}

/// One Brand publication fact (`WorkspaceBrandFact`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BrandFact {
    pub scope_kind: String,
    pub scope_id: String,
    pub primary_publication_id: Option<String>,
}

/// A filtered assignment (`WorkspaceChoiceAssignment`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChoiceAssignment {
    pub company_id: String,
    pub company_name: String,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
}

/// `workspaceChoiceAssignments`: an assignment survives only when its
/// published role scopes include its scope kind.
pub fn filter_assignments(
    rows: &[AssignmentRow],
    scopes: &BTreeMap<String, BTreeMap<String, Vec<String>>>,
) -> Vec<ChoiceAssignment> {
    let mut out = Vec::new();
    for row in rows {
        let keep = scopes
            .get(&row.company_id)
            .and_then(|roles| roles.get(&row.role))
            .is_some_and(|kinds| kinds.iter().any(|kind| kind == &row.scope_kind));
        if keep {
            out.push(ChoiceAssignment {
                company_id: row.company_id.clone(),
                company_name: row.company_name.clone(),
                scope_kind: row.scope_kind.clone(),
                scope_node_id: row.scope_node_id.clone(),
            });
        }
    }
    out
}

/// JavaScript `encodeURIComponent`.
fn encode_uri_component(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::new();
    for &byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[(byte >> 4) as usize]));
            out.push(char::from(HEX[(byte & 15) as usize]));
        }
    }
    out
}

fn holding_href(slug: &str) -> String {
    format!("/holdings/{}/home", encode_uri_component(slug))
}

fn branch_href(slug: &str, branch_slug: &str) -> String {
    format!(
        "/holdings/{}/branches/{}/home",
        encode_uri_component(slug),
        encode_uri_component(branch_slug)
    )
}

fn department_href(slug: &str, branch_slug: Option<&str>, department_slug: &str) -> String {
    match branch_slug {
        Some(branch) => format!(
            "/holdings/{}/branches/{}/departments/{}/home",
            encode_uri_component(slug),
            encode_uri_component(branch),
            encode_uri_component(department_slug)
        ),
        None => format!(
            "/holdings/{}/departments/{}/home",
            encode_uri_component(slug),
            encode_uri_component(department_slug)
        ),
    }
}

/// TS `compareLabels`: label (base sensitivity) then id. Case-folded
/// comparison mirrors the switcher launcher's Rust port.
fn label_then_id(a_label: &str, a_id: &str, b_label: &str, b_id: &str) -> std::cmp::Ordering {
    a_label
        .to_lowercase()
        .cmp(&b_label.to_lowercase())
        .then_with(|| a_id.cmp(b_id))
}

struct BuiltCompany {
    id: String,
    label: String,
    holding_grant: bool,
    branches: Vec<Value>,
    departments: Vec<Value>,
}

/// Exact port of `buildWorkspaceHoldingChoice` (without the brand
/// overlay): companies keyed by first assignment appearance, branches
/// and departments filtered by grant visibility, everything sorted by
/// label then id. `None` when no company survives.
fn build_choice(
    holding_slug: &str,
    groups: &BTreeMap<String, Vec<ChoiceAssignment>>,
    order: &[String],
    nodes: &[NodeRow],
    include_inherited: bool,
) -> Option<Vec<BuiltCompany>> {
    let mut companies = Vec::new();
    for company_id in order {
        let grants = &groups[company_id];
        let company_name = grants
            .first()
            .map(|g| g.company_name.as_str())
            .unwrap_or("");
        if company_name.is_empty() {
            continue;
        }
        let holding_grant = grants.iter().any(|g| g.scope_kind == "holding");
        let branch_grants: BTreeSet<&str> = grants
            .iter()
            .filter(|g| g.scope_kind == "branch")
            .filter_map(|g| g.scope_node_id.as_deref().filter(|v| !v.is_empty()))
            .collect();
        let department_grants: BTreeSet<&str> = grants
            .iter()
            .filter(|g| g.scope_kind == "department")
            .filter_map(|g| g.scope_node_id.as_deref().filter(|v| !v.is_empty()))
            .collect();
        let company_nodes: Vec<&NodeRow> = nodes
            .iter()
            .filter(|n| n.company_id == *company_id)
            .collect();
        let branch_nodes: Vec<&NodeRow> = company_nodes
            .iter()
            .copied()
            .filter(|n| n.kind == "branch")
            .collect();
        let department_nodes: Vec<&NodeRow> = company_nodes
            .iter()
            .copied()
            .filter(|n| n.kind == "department")
            .collect();
        let visible_branch_ids: BTreeSet<&str> = branch_nodes
            .iter()
            .filter(|b| holding_grant || branch_grants.contains(b.id.as_str()))
            .map(|b| b.id.as_str())
            .collect();
        let fallback_departments: Vec<&NodeRow> = department_nodes
            .iter()
            .copied()
            .filter(|d| {
                if include_inherited {
                    holding_grant
                        || d.branch_id
                            .as_deref()
                            .is_some_and(|b| branch_grants.contains(b))
                        || department_grants.contains(d.id.as_str())
                } else {
                    department_grants.contains(d.id.as_str())
                        && (d.branch_id.is_none()
                            || !visible_branch_ids
                                .contains(d.branch_id.as_deref().unwrap_or_default()))
                }
            })
            .collect();
        let fallback_branch_ids: BTreeSet<&str> = fallback_departments
            .iter()
            .filter_map(|d| d.branch_id.as_deref())
            .collect();
        let mut branches: Vec<(String, String, Value)> = branch_nodes
            .iter()
            .filter(|b| {
                visible_branch_ids.contains(b.id.as_str())
                    || fallback_branch_ids.contains(b.id.as_str())
            })
            .map(|branch| {
                let selectable = visible_branch_ids.contains(branch.id.as_str());
                let mut departments: Vec<(String, String, Value)> = fallback_departments
                    .iter()
                    .filter(|d| d.branch_id.as_deref() == Some(branch.id.as_str()))
                    .map(|d| {
                        (
                            d.display_name.clone(),
                            d.id.clone(),
                            json!({
                                "kind": "department",
                                "id": d.id,
                                "label": d.display_name,
                                "destination": department_href(
                                    holding_slug,
                                    Some(d.branch_slug.as_deref().unwrap_or(branch.slug.as_str())),
                                    d.slug.as_str(),
                                ),
                            }),
                        )
                    })
                    .collect();
                departments.sort_by(|a, b| label_then_id(&a.0, &a.1, &b.0, &b.1));
                let mut object = Map::new();
                object.insert("kind".into(), Value::from("branch"));
                object.insert("id".into(), Value::from(branch.id.clone()));
                object.insert("label".into(), Value::from(branch.display_name.clone()));
                if selectable {
                    object.insert(
                        "destination".into(),
                        Value::from(branch_href(holding_slug, branch.slug.as_str())),
                    );
                }
                object.insert(
                    "departments".into(),
                    Value::Array(departments.into_iter().map(|(_, _, v)| v).collect()),
                );
                (
                    branch.display_name.clone(),
                    branch.id.clone(),
                    Value::Object(object),
                )
            })
            .collect();
        branches.sort_by(|a, b| label_then_id(&a.0, &a.1, &b.0, &b.1));
        let mut direct: Vec<(String, String, Value)> = fallback_departments
            .iter()
            .filter(|d| d.branch_id.is_none())
            .map(|d| {
                (
                    d.display_name.clone(),
                    d.id.clone(),
                    json!({
                        "kind": "department",
                        "id": d.id,
                        "label": d.display_name,
                        "destination": department_href(holding_slug, None, d.slug.as_str()),
                    }),
                )
            })
            .collect();
        direct.sort_by(|a, b| label_then_id(&a.0, &a.1, &b.0, &b.1));
        companies.push(BuiltCompany {
            id: company_id.clone(),
            label: company_name.to_owned(),
            holding_grant,
            branches: branches.into_iter().map(|(_, _, v)| v).collect(),
            departments: direct.into_iter().map(|(_, _, v)| v).collect(),
        });
    }
    if companies.is_empty() {
        return None;
    }
    companies.sort_by(|a, b| label_then_id(&a.label, &a.id, &b.label, &b.id));
    Some(companies)
}

/// TS `short(label)`: first letters of the first two words, upper
/// cased, capped at three chars, or an em dash when empty.
fn short(label: &str) -> String {
    let text: Vec<&str> = label.split_whitespace().take(2).collect();
    let joined: String = text.iter().filter_map(|word| word.chars().next()).collect();
    let upper: String = joined.chars().flat_map(|c| c.to_uppercase()).collect();
    let capped: String = upper.chars().take(3).collect();
    if capped.is_empty() {
        "—".to_owned()
    } else {
        capped
    }
}

fn brand_value(
    holding: &HoldingIdentity,
    label: &str,
    kind: &str,
    id: &str,
    brands: &[BrandFact],
) -> Value {
    let publication = brands
        .iter()
        .find(|b| b.scope_kind == kind && b.scope_id == id)
        .and_then(|b| b.primary_publication_id.clone());
    let mut object = Map::new();
    object.insert("label".into(), Value::from(label));
    object.insert("initials".into(), Value::from(short(label)));
    if let Some(publication) = publication {
        object.insert(
            "primaryUrl".into(),
            Value::from(format!(
                "/api/public/holdings/{}/media-publications/{}/content",
                encode_uri_component(&holding.slug),
                encode_uri_component(&publication)
            )),
        );
    }
    Value::Object(object)
}

/// Exact port of `workspaceChoicePresentation`: build the choice,
/// then overlay holding/branch brands. `None` mirrors the TS `null`.
pub fn workspace_choice(
    holding: &HoldingIdentity,
    assignments: &[ChoiceAssignment],
    nodes: &[NodeRow],
    brands: &[BrandFact],
    include_inherited_departments: bool,
) -> Option<Value> {
    let mut groups: BTreeMap<String, Vec<ChoiceAssignment>> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for assignment in assignments {
        if !groups.contains_key(&assignment.company_id) {
            order.push(assignment.company_id.clone());
        }
        groups
            .entry(assignment.company_id.clone())
            .or_default()
            .push(assignment.clone());
    }
    let companies = build_choice(
        &holding.slug,
        &groups,
        &order,
        nodes,
        include_inherited_departments,
    )?;
    let company_values: Vec<Value> = companies
        .iter()
        .map(|company| {
            let mut object = Map::new();
            object.insert("id".into(), Value::from(company.id.clone()));
            object.insert("label".into(), Value::from(company.label.clone()));
            if company.holding_grant {
                object.insert(
                    "destination".into(),
                    Value::from(holding_href(&holding.slug)),
                );
                object.insert(
                    "switchEndpoint".into(),
                    Value::from(format!(
                        "/api/v1/holdings/{}/companies/active",
                        encode_uri_component(&holding.slug)
                    )),
                );
            }
            let branches: Vec<Value> = company
                .branches
                .iter()
                .map(|branch| {
                    let mut branch = branch.clone();
                    if let Some(map) = branch.as_object_mut() {
                        let label = map
                            .get("label")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        let id = map
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        map.insert(
                            "brand".into(),
                            brand_value(holding, &label, "branch", &id, brands),
                        );
                    }
                    branch
                })
                .collect();
            object.insert("branches".into(), Value::Array(branches));
            object.insert(
                "departments".into(),
                Value::Array(company.departments.clone()),
            );
            Value::Object(object)
        })
        .collect();
    let mut object = Map::new();
    object.insert("kind".into(), Value::from("holding"));
    object.insert("holdingSlug".into(), Value::from(holding.slug.clone()));
    object.insert("label".into(), Value::from(holding.display_name.clone()));
    object.insert("companies".into(), Value::Array(company_values));
    object.insert(
        "brand".into(),
        brand_value(
            holding,
            &holding.display_name,
            "holding",
            &holding.id,
            brands,
        ),
    );
    Some(Value::Object(object))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity() -> HoldingIdentity {
        HoldingIdentity {
            id: "h001".into(),
            slug: "acme".into(),
            display_name: "Acme Group".into(),
        }
    }

    fn grant(company: &str, name: &str, kind: &str, node: Option<&str>) -> ChoiceAssignment {
        ChoiceAssignment {
            company_id: company.into(),
            company_name: name.into(),
            scope_kind: kind.into(),
            scope_node_id: node.map(str::to_owned),
        }
    }

    fn node(
        id: &str,
        kind: &str,
        slug: &str,
        label: &str,
        company: &str,
        branch: Option<&str>,
        branch_slug: Option<&str>,
    ) -> NodeRow {
        NodeRow {
            id: id.into(),
            kind: kind.into(),
            slug: slug.into(),
            display_name: label.into(),
            company_id: company.into(),
            branch_id: branch.map(str::to_owned),
            branch_slug: branch_slug.map(str::to_owned),
        }
    }

    #[test]
    fn holding_grant_exposes_company_and_branches_with_destinations() {
        let grants = vec![
            grant("acme-co", "Acme Company", "holding", None),
            grant("beacon-co", "Beacon Labs", "branch", Some("beacon-branch")),
        ];
        let nodes = vec![
            node(
                "z-branch", "branch", "z-branch", "Z Branch", "acme-co", None, None,
            ),
            node(
                "a-branch", "branch", "a-branch", "A Branch", "acme-co", None, None,
            ),
            node(
                "beacon-branch",
                "branch",
                "lab",
                "Lab",
                "beacon-co",
                None,
                None,
            ),
        ];
        let choice = workspace_choice(&identity(), &grants, &nodes, &[], false).unwrap();
        assert_eq!(choice["kind"], "holding");
        assert_eq!(choice["holdingSlug"], "acme");
        assert_eq!(choice["brand"]["initials"], "AG");
        let companies = choice["companies"].as_array().unwrap();
        assert_eq!(companies[0]["label"], "Acme Company");
        assert_eq!(companies[0]["destination"], "/holdings/acme/home");
        assert_eq!(
            companies[0]["switchEndpoint"],
            "/api/v1/holdings/acme/companies/active"
        );
        let labels: Vec<&str> = companies[0]["branches"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b["label"].as_str().unwrap())
            .collect();
        assert_eq!(labels, ["A Branch", "Z Branch"]);
        assert!(companies[1].get("destination").is_none());
        assert_eq!(
            companies[1]["branches"][0]["destination"],
            "/holdings/acme/branches/lab/home"
        );
    }

    #[test]
    fn direct_department_grant_shows_only_when_branch_not_selectable() {
        let grants = vec![grant(
            "company",
            "Company",
            "department",
            Some("department"),
        )];
        let nodes = vec![
            node(
                "branch", "branch", "bangkok", "Bangkok", "company", None, None,
            ),
            node(
                "department",
                "department",
                "operations",
                "Operations",
                "company",
                Some("branch"),
                Some("bangkok"),
            ),
            node(
                "other-department",
                "department",
                "finance",
                "Finance",
                "company",
                Some("branch"),
                Some("bangkok"),
            ),
        ];
        let choice = workspace_choice(&identity(), &grants, &nodes, &[], false).unwrap();
        let company = &choice["companies"][0];
        assert!(company.get("destination").is_none());
        let branch = &company["branches"][0];
        assert!(branch.get("destination").is_none());
        assert_eq!(
            branch["departments"],
            json!([{
                "kind": "department",
                "id": "department",
                "label": "Operations",
                "destination": "/holdings/acme/branches/bangkok/departments/operations/home",
            }])
        );
    }

    #[test]
    fn department_not_repeated_beneath_accessible_branch() {
        let grants = vec![
            grant("company", "Company", "branch", Some("branch")),
            grant("company", "Company", "department", Some("department")),
        ];
        let nodes = vec![
            node(
                "branch", "branch", "bangkok", "Bangkok", "company", None, None,
            ),
            node(
                "department",
                "department",
                "operations",
                "Operations",
                "company",
                Some("branch"),
                Some("bangkok"),
            ),
        ];
        let choice = workspace_choice(&identity(), &grants, &nodes, &[], false).unwrap();
        let branch = &choice["companies"][0]["branches"][0];
        assert_eq!(
            branch["destination"],
            "/holdings/acme/branches/bangkok/home"
        );
        assert_eq!(branch["departments"], json!([]));
    }

    #[test]
    fn inherited_departments_follow_the_true_variant() {
        let grants = vec![grant("company", "Company", "branch", Some("branch"))];
        let nodes = vec![
            node(
                "branch", "branch", "bangkok", "Bangkok", "company", None, None,
            ),
            node(
                "department",
                "department",
                "operations",
                "Operations",
                "company",
                Some("branch"),
                Some("bangkok"),
            ),
        ];
        let inherited = workspace_choice(&identity(), &grants, &nodes, &[], true).unwrap();
        assert_eq!(
            inherited["companies"][0]["branches"][0]["departments"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let plain = workspace_choice(&identity(), &grants, &nodes, &[], false).unwrap();
        assert_eq!(
            plain["companies"][0]["branches"][0]["departments"],
            json!([])
        );
    }

    #[test]
    fn brand_overlay_adds_initials_and_primary_url() {
        let grants = vec![grant("acme-co", "Acme Company", "holding", None)];
        let brands = vec![BrandFact {
            scope_kind: "holding".into(),
            scope_id: "h001".into(),
            primary_publication_id: Some("pub-1".into()),
        }];
        let choice = workspace_choice(&identity(), &grants, &[], &brands, false).unwrap();
        assert_eq!(choice["brand"]["initials"], "AG");
        assert_eq!(
            choice["brand"]["primaryUrl"],
            "/api/public/holdings/acme/media-publications/pub-1/content"
        );
    }

    #[test]
    fn empty_grants_and_role_scope_filter_yield_no_choice() {
        assert!(workspace_choice(&identity(), &[], &[], &[], false).is_none());
        let rows = vec![AssignmentRow {
            role: "department-only".into(),
            company_id: "co".into(),
            company_name: "Co".into(),
            scope_kind: "holding".into(),
            scope_node_id: None,
        }];
        let mut scopes = BTreeMap::new();
        scopes.insert(
            "co".to_owned(),
            BTreeMap::from([("department-only".to_owned(), vec!["department".to_owned()])]),
        );
        assert!(filter_assignments(&rows, &scopes).is_empty());
    }

    #[test]
    fn short_initials_match_ts() {
        assert_eq!(short("Acme Group"), "AG");
        assert_eq!(short("  beacon   labs inc "), "BL");
        assert_eq!(short(""), "—");
        assert_eq!(short("one"), "O");
    }
}

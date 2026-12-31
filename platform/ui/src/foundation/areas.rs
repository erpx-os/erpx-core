use super::{Row, company_selector::context_live};

pub(super) fn finance_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("finance")
        && (sections.iter().any(|section| section.id() == "finance")
            || tiles.iter().any(|tile| area_term(tile) == "finance"))
}

pub(super) fn sales_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("sales")
        && (sections.iter().any(|section| section.id() == "sales")
            || tiles.iter().any(|tile| area_term(tile) == "sales"))
}

pub(super) fn assets_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("assets")
        && (sections.iter().any(|section| section.id() == "assets")
            || tiles.iter().any(|tile| area_term(tile) == "assets"))
}

pub(super) fn pos_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("pos")
        && (sections.iter().any(|section| section.id() == "pos")
            || tiles.iter().any(|tile| area_term(tile) == "pos"))
}

pub(super) fn projects_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("projects")
        && (sections.iter().any(|section| section.id() == "projects")
            || tiles.iter().any(|tile| area_term(tile) == "projects"))
}

pub(super) fn support_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("support")
        && (sections.iter().any(|section| section.id() == "support")
            || tiles.iter().any(|tile| area_term(tile) == "support"))
}

pub(super) fn manufacturing_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("manufacturing")
        && (sections
            .iter()
            .any(|section| section.id() == "manufacturing")
            || tiles.iter().any(|tile| area_term(tile) == "manufacturing"))
}

pub(super) fn pms_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("pms")
        && (sections.iter().any(|section| section.id() == "pms")
            || tiles.iter().any(|tile| area_term(tile) == "pms"))
}

pub(super) fn crm_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("crm")
        && (sections.iter().any(|section| section.id() == "crm")
            || tiles.iter().any(|tile| area_term(tile) == "crm"))
}

pub(super) fn customer_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("customer_360")
        && (sections
            .iter()
            .any(|section| section.id() == "customer_360")
            || tiles.iter().any(|tile| area_term(tile) == "customer_360"))
}

pub(super) fn legal_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("legal")
        && (sections.iter().any(|section| section.id() == "legal")
            || tiles.iter().any(|tile| area_term(tile) == "legal"))
}

pub(super) fn portal_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("portal")
        && (sections.iter().any(|section| section.id() == "portal")
            || tiles.iter().any(|tile| area_term(tile) == "portal"))
}

pub(super) fn legal_portal_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("legal_portal")
        && (sections.iter().any(|section| section.id() == "legal_portal")
            || tiles.iter().any(|tile| area_term(tile) == "legal_portal"))
}

pub(super) fn quality_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("quality")
        && (sections.iter().any(|section| section.id() == "quality")
            || tiles.iter().any(|tile| area_term(tile) == "quality"))
}

pub(super) fn admin_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("admin")
        && (sections.iter().any(|section| section.id() == "admin")
            || tiles.iter().any(|tile| area_term(tile) == "admin"))
}

pub(super) fn it_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("identity_access")
        && (sections
            .iter()
            .any(|section| section.id() == "identity_access")
            || tiles
                .iter()
                .any(|tile| area_term(tile) == "identity_access"))
}

pub(super) fn people_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("people_payroll")
        && (sections
            .iter()
            .any(|section| section.id() == "people_payroll")
            || tiles.iter().any(|tile| area_term(tile) == "people_payroll"))
}

pub(super) fn supply_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("procurement")
        && (sections.iter().any(|section| section.id() == "procurement")
            || tiles.iter().any(|tile| area_term(tile) == "procurement"))
}

pub(super) fn learn_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("learning")
        && (sections.iter().any(|section| section.id() == "learning")
            || tiles.iter().any(|tile| area_term(tile) == "learning"))
}

pub(super) fn recruit_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("talent")
        && (sections.iter().any(|section| section.id() == "talent")
            || tiles.iter().any(|tile| area_term(tile) == "talent"))
}

pub(super) fn service_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("field_service")
        && (sections
            .iter()
            .any(|section| section.id() == "field_service")
            || tiles.iter().any(|tile| area_term(tile) == "field_service"))
}

pub(super) fn apps_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("collaboration")
        && (sections
            .iter()
            .any(|section| section.id() == "collaboration")
            || tiles.iter().any(|tile| area_term(tile) == "collaboration"))
}

pub(super) fn booking_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("booking")
        && (sections.iter().any(|section| section.id() == "booking")
            || tiles.iter().any(|tile| area_term(tile) == "booking"))
}

pub(super) fn agent_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("agent")
        && (sections.iter().any(|section| section.id() == "agent")
            || tiles.iter().any(|tile| area_term(tile) == "agent"))
}

pub(super) fn commercial_active(area: Option<&str>, sections: &[erpx_client::Section], tiles: &[AreaTile]) -> bool {
    area == Some("commercial")
        && (sections.iter().any(|section| section.id() == "commercial")
            || tiles.iter().any(|tile| area_term(tile) == "commercial"))
}

pub(super) fn catalog_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("catalogue")
        && (sections.iter().any(|section| section.id() == "catalogue")
            || tiles.iter().any(|tile| area_term(tile) == "catalogue"))
}

pub(super) fn insights_active(
    area: Option<&str>,
    sections: &[erpx_client::Section],
    tiles: &[AreaTile],
) -> bool {
    area == Some("insights")
        && (sections.iter().any(|section| section.id() == "insights")
            || tiles.iter().any(|tile| area_term(tile) == "insights"))
}

pub(super) fn toks(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(super) fn in_area(row: &Row, area: &str) -> bool {
    let terms = toks(area);
    if terms.is_empty() {
        return true;
    }
    let dest = format!(
        "{} {}",
        row.context,
        row.href.as_deref().unwrap_or_default()
    );
    let mut hay = toks(&dest);
    if hay.is_empty() {
        hay = toks(&format!("{} {}", row.title, row.context));
    }
    terms.iter().all(|term| hay.contains(term))
}

pub(super) fn area_rows(rows: &[Row], area: Option<&str>) -> Vec<Row> {
    rows.iter()
        .filter(|row| area.is_none_or(|term| in_area(row, term)))
        .cloned()
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct AreaTile {
    pub(super) label: String,
    pub(super) permissions: Vec<String>,
}

impl AreaTile {
    pub(super) fn caption(&self) -> String {
        self.permissions.join(" · ")
    }
}

pub(super) fn area_label(permission: &str) -> String {
    let prefix = permission
        .split('.')
        .next()
        .unwrap_or(permission)
        .replace('_', " ");
    let mut chars = prefix.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => prefix,
    }
}

pub(super) fn area_tiles(work: Option<&erpx_client::WorkContext>) -> Vec<AreaTile> {
    let Some(work) = work.filter(|work| context_live(work)) else {
        return Vec::new();
    };
    let mut tiles: Vec<AreaTile> = Vec::new();
    for permission in work.permissions() {
        if permission.starts_with("module.") {
            continue;
        }
        let label = area_label(permission);
        if let Some(tile) = tiles.iter_mut().find(|tile| tile.label == label) {
            tile.permissions.push(permission.clone());
        } else {
            tiles.push(AreaTile {
                label,
                permissions: vec![permission.clone()],
            });
        }
    }
    let legal_portal_entitled = work.permissions().iter().any(|permission| {
        permission.starts_with("legal.")
            || permission == "module.legal.read"
            || permission == "module.legal_portal.read"
    });
    if legal_portal_entitled && !tiles.iter().any(|tile| area_term(tile) == "legal_portal") {
        tiles.push(AreaTile {
            label: "Legal Portal".to_owned(),
            permissions: vec!["legal_portal.read".to_owned()],
        });
    }
    let insights_entitled = work
        .permissions()
        .iter()
        .any(|permission| permission == "executive.access");
    if insights_entitled && !tiles.iter().any(|tile| area_term(tile) == "insights") {
        tiles.push(AreaTile {
            label: "Insights".to_owned(),
            permissions: vec!["insights.read".to_owned()],
        });
    }
    let sales_entitled = work
        .permissions()
        .iter()
        .any(|permission| permission == "commerce.sales");
    if sales_entitled && !tiles.iter().any(|tile| area_term(tile) == "sales") {
        tiles.push(AreaTile {
            label: "Sales".to_owned(),
            permissions: vec!["sales.read".to_owned()],
        });
    }
    tiles
}

pub(super) fn area_term(tile: &AreaTile) -> String {
    tile.permissions
        .first()
        .map(|permission| {
            permission
                .split('.')
                .next()
                .unwrap_or(permission)
                .to_owned()
        })
        .unwrap_or_else(|| tile.label.to_lowercase())
}

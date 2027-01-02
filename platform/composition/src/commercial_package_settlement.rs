use erpx_commercial_server::public::package_obligations::{
    PackageSettlementActor, SettlementInput, native_service_package_required,
    settlement_actor_company_required,
};
use erpx_identity_access_server::public::platform_commercial_authority::CurrentPlatformCommercialAuthority;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, HoldingId, UserId,
};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

pub fn settlement_actor(
    authority: &CurrentPlatformCommercialAuthority,
    holding: HoldingId,
    company: CompanyId,
) -> Result<PackageSettlementActor, Error> {
    let selected = authority.selected();
    Ok(PackageSettlementActor {
        company_id: company,
        holding_id: holding,
        user_id: UserId::new(&selected.user_id)?,
        assignment_id: AssignmentId::new(&selected.assignment_id)?,
    })
}

pub fn sources_required() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "PACKAGE_OBLIGATION_SOURCES_REQUIRED",
        "The package owners must provide current settlement evidence before this change.",
    )
    .into()
}

pub fn lock_order(inputs: &[SettlementInput]) -> Vec<&'static str> {
    let any = |ids: &[&str]| inputs.iter().any(|input| ids.contains(&input.package_id.as_str()));
    let mut order = Vec::new();
    if any(&["work", "work-social", "work-routines"]) {
        order.push("work-operations");
    }
    if any(&["work", "work-social", "work-messages", "work-routines"]) {
        order.push("work-collaboration");
    }
    if any(&["supply", "supply-quality", "supply-advanced"]) {
        order.push("supply-procurement");
        order.push("supply-inventory");
        if any(&["supply", "supply-quality"]) {
            order.push("supply-quality");
        }
        order.push("supply-finance");
    }
    if any(&["pms", "pos-hotel-charge", "pms-minibar-linen"]) {
        order.push("pms");
    }
    if any(&["pos", "pms", "pos-restaurant", "pos-hotel-charge"]) {
        order.push("pos");
    }
    if any(&["pos"]) {
        order.push("pos-finance");
        order.push("pos-inventory");
    }
    if any(&["pms"]) {
        order.push("pms-finance");
        order.push("pms-inventory");
    }
    if any(&["pos-restaurant", "pos-hotel-charge", "pms-minibar-linen"]) {
        order.push("hospitality-finance");
        order.push("hospitality-inventory");
    }
    if any(&["support", "support-portal"]) {
        order.push("support");
    }
    if any(&["finance", "finance-advanced"]) {
        order.push("finance");
    }
    if any(&["manufacturing", "manufacturing-mrp"]) {
        order.push("manufacturing");
        order.push("manufacturing-quality");
        order.push("manufacturing-inventory");
        order.push("manufacturing-finance");
    }
    if any(&["learn"]) {
        order.push("learning");
        order.push("learning-people");
    }
    if any(&["recruit"]) {
        order.push("talent");
        order.push("talent-people");
    }
    if any(&["legal"]) {
        order.push("legal");
    }
    if any(&["assets", "assets-preventive", "assets-parts-costs"]) {
        order.push("assets");
        order.push("maintenance");
        order.push("assets-finance");
    }
    if any(&["projects", "projects-costs"]) {
        order.push("projects");
        order.push("projects-people");
        order.push("projects-finance");
    }
    if any(&["people", "people-workforce"]) {
        order.push("people");
        order.push("people-benefits");
        order.push("people-finance");
    }
    if any(&["people-payroll", "people-expenses"]) {
        order.push("people-addon");
        order.push("people-addon-finance");
    }
    if any(&["people-performance"]) {
        order.push("performance");
    }
    if any(&["people-benefits"]) {
        order.push("benefits");
        order.push("benefits-people");
        order.push("benefits-finance");
    }
    if any(&["sales-marketing"]) {
        order.push("marketing");
        order.push("marketing-crm");
        order.push("marketing-finance");
    }
    if any(&["sales-portal"]) {
        order.push("portal-authority");
        order.push("portal-customer");
    }
    if any(&["sales-ecommerce"]) {
        order.push("ecommerce");
        order.push("ecommerce-sales");
        order.push("ecommerce-inventory");
        order.push("ecommerce-finance");
    }
    if any(&["sales"]) {
        order.push("sales");
        order.push("sales-crm");
        order.push("sales-inventory");
        order.push("sales-finance");
    }
    order
}

fn require_actor_company(
    actor: Option<&PackageSettlementActor>,
    company_id: &str,
) -> Result<(), Error> {
    if actor.is_some_and(|actor| actor.company_id.as_str() != company_id) {
        return Err(settlement_actor_company_required());
    }
    Ok(())
}

pub async fn lock_commercial_settlement_sources(
    connection: &mut PgConnection,
    inputs: &[SettlementInput],
    actor: Option<&PackageSettlementActor>,
) -> Result<(), Error> {
    let Some(first) = inputs.first() else {
        return Err(sources_required());
    };
    require_actor_company(actor, &first.company_id)?;
    for key in lock_order(inputs) {
        match key {
            "supply-inventory" => {
                erpx_inventory_server::public::supply_package_obligations::lock_supply_inventory_package_sources(
                    connection,
                )
                .await?;
            }
            "legal" => {
                erpx_legal_server::public::package_obligations::lock_legal_package_obligation_sources(
                    connection,
                )
                .await?;
            }
            _ => {}
        }
    }
    Ok(())
}

pub async fn commercial_obligations(
    connection: &mut PgConnection,
    company: &CompanyId,
    package: &str,
    package_version: i64,
    now: i64,
    actor: Option<&PackageSettlementActor>,
) -> Result<i64, Error> {
    require_actor_company(actor, company.as_str())?;
    if matches!(package, "service" | "service-parts-assets") {
        return Err(native_service_package_required());
    }
    match (package, package_version) {
        ("legal", 1) => {
            erpx_legal_server::public::package_obligations::legal_package_obligation_outstanding(
                connection,
                company.as_str(),
                "legal",
                1,
                "legal",
                now,
            )
            .await
        }
        ("supply-advanced", 1) => {
            let report = erpx_inventory_server::public::supply_package_obligations::read_supply_inventory_package_obligations(
                connection,
                company.as_str(),
                package,
                1,
                "inventory",
                now,
            )
            .await?;
            i64::try_from(report.outstanding)
                .map_err(|_| erpx_commercial_server::public::package_obligations::invalid_package_obligation_total())?;
            Err(sources_required())
        }
        _ => Err(sources_required()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(package_id: &str) -> SettlementInput {
        SettlementInput {
            company_id: "company-a".into(),
            package_id: package_id.into(),
            package_version: 1,
        }
    }

    #[test]
    fn lock_order_preserves_ts_hospitality_sequence() {
        let order = lock_order(&[input("pos-hotel-charge")]);
        assert_eq!(
            order,
            ["pms", "pos", "hospitality-finance", "hospitality-inventory"]
        );
        let order = lock_order(&[input("supply"), input("legal")]);
        assert_eq!(
            order,
            [
                "supply-procurement",
                "supply-inventory",
                "supply-quality",
                "supply-finance",
                "legal"
            ]
        );
        let order = lock_order(&[input("supply-advanced")]);
        assert_eq!(
            order,
            ["supply-procurement", "supply-inventory", "supply-finance"]
        );
    }
}

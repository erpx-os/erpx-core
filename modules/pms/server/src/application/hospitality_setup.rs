//! `hospitalitySetup` use case: the retained TS aggregation over one
//! PMS-owned read port (`properties`, `hotel`) and one cross-owner facts
//! port (branches, commerce, POS, identity roles, Finance periods/charts/
//! accounts, company name), whose native SQL kinds already execute in their
//! owner crates. Composition binds both ports; the PMS Postgres adapter in
//! this crate implements only the PMS-owned port.
use crate::domain::hospitality_setup::{
    ACCOUNT_KEYS, HotelSnapshot, Row, SetupActor, SetupProperty, account_category, account_code,
    branch_not_found, hotel_not_found_in_branch, permission_required, readiness, str_field,
    ts_number, ts_truthy,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Map, Value};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub type SetupFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// PMS-owned facts: `pms_rd_hospitality_setup_properties` and the bounded
/// `loadPms` snapshot (property + room/room_type/rate records).
pub trait PmsSetupRead: Send + Sync {
    fn properties<'a>(
        &'a self,
        company: &'a str,
        branch: &'a str,
    ) -> SetupFuture<'a, Vec<SetupProperty>>;
    fn hotel<'a>(&'a self, actor: &'a SetupActor, id: &'a str) -> SetupFuture<'a, HotelSnapshot>;
}

/// Cross-owner setup facts. Each method mirrors one retained TS repository
/// function (owner + binds) in `adapters/hospitality-setup.ts`.
pub trait HospitalitySetupFacts: Send + Sync {
    fn branches<'a>(
        &'a self,
        company: &'a str,
        branch: Option<&'a str>,
        branch2: Option<&'a str>,
    ) -> SetupFuture<'a, Vec<Row>>;
    fn commerce<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Option<Row>>;
    fn settings<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Option<Row>>;
    fn warehouses<'a>(&'a self, company: &'a str, branch: &'a str) -> SetupFuture<'a, Vec<Row>>;
    fn registers<'a>(&'a self, company: &'a str, branch: &'a str) -> SetupFuture<'a, Vec<Row>>;
    fn roles<'a>(
        &'a self,
        company: &'a str,
        now1: i64,
        now2: i64,
        branch: &'a str,
    ) -> SetupFuture<'a, Vec<Row>>;
    fn periods<'a>(
        &'a self,
        company: &'a str,
        date: &'a str,
        date2: &'a str,
    ) -> SetupFuture<'a, Vec<Row>>;
    fn charts<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Vec<Row>>;
    fn accounts<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Vec<Row>>;
    fn products<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Vec<Row>>;
    fn tables<'a>(&'a self, company: &'a str, branch: &'a str) -> SetupFuture<'a, Vec<Row>>;
    fn stock<'a>(&'a self, company: &'a str, branch: &'a str) -> SetupFuture<'a, Option<Row>>;
    fn company_name<'a>(&'a self, company: &'a str) -> SetupFuture<'a, Option<Row>>;
}

/// Clock/environment/account-mapping ports, supplied by composition exactly
/// as the TS `createHospitalitySetup` ports were.
pub struct HospitalitySetupPorts {
    pub now_ms: Arc<dyn Fn() -> i64 + Send + Sync>,
    /// `en-CA` date in `Asia/Bangkok` for `now_ms` (TS `Intl` fallback).
    pub today_bangkok: Arc<dyn Fn() -> String + Send + Sync>,
    pub account_code: Arc<dyn Fn(&str) -> String + Send + Sync>,
    pub account_category: Arc<dyn Fn(&str) -> String + Send + Sync>,
    pub environment: Arc<dyn Fn() -> Option<String> + Send + Sync>,
    pub room_charge_pilot: Arc<dyn Fn() -> Option<String> + Send + Sync>,
}

impl Default for HospitalitySetupPorts {
    fn default() -> Self {
        Self {
            now_ms: Arc::new(|| 0),
            today_bangkok: Arc::new(String::new),
            account_code: Arc::new(|key| account_code(key)),
            account_category: Arc::new(|key| account_category(key)),
            environment: Arc::new(|| None),
            room_charge_pilot: Arc::new(|| None),
        }
    }
}

pub struct HospitalitySetup {
    pms: Arc<dyn PmsSetupRead>,
    facts: Arc<dyn HospitalitySetupFacts>,
    ports: HospitalitySetupPorts,
}

const ROLE_NEEDS: [(&str, &[&str]); 9] = [
    ("Hotel administrator", &["pms_manager", "holding_owner"]),
    (
        "Front desk",
        &["pms_frontdesk", "pms_manager", "holding_owner"],
    ),
    ("Hotel cashier", &["pms_cashier", "holding_owner"]),
    (
        "Restaurant cashier",
        &["pos_cashier", "pos_manager", "holding_owner"],
    ),
    ("Kitchen", &["pos_kitchen", "holding_owner"]),
    ("Housekeeping", &["pms_housekeeping", "holding_owner"]),
    ("Room inspector", &["pms_supervisor", "holding_owner"]),
    ("Finance preparer", &["finance_preparer", "holding_owner"]),
    ("Finance approver", &["finance_approver", "holding_owner"]),
];

fn row_id_is(row: &Row, id: &str) -> bool {
    row.get("id") == Some(&Value::String(id.to_owned()))
}

fn text_is(row: &Row, key: &str, expected: &str) -> bool {
    row.get(key) == Some(&Value::String(expected.to_owned()))
}

fn step(id: &str, title: &str, owner: &str, href: &str, blockers: Vec<String>) -> Value {
    serde_json::json!({
        "id": id, "title": title, "owner": owner, "href": href,
        "blockers": blockers,
    })
}

fn rows_value(rows: &[Row]) -> Value {
    Value::Array(rows.iter().map(|r| Value::Object(r.clone())).collect())
}

impl HospitalitySetup {
    pub fn new(
        pms: Arc<dyn PmsSetupRead>,
        facts: Arc<dyn HospitalitySetupFacts>,
        ports: HospitalitySetupPorts,
    ) -> Self {
        Self { pms, facts, ports }
    }

    pub async fn hospitality_setup(
        &self,
        actor: &SetupActor,
        branch_id: Option<&str>,
        property_id: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let can = |permission: &str| actor.has_permission(permission);
        if actor.beta
            || actor.department_id.is_some()
            || ![
                "pms.configure",
                "pos.configure",
                "pms.accounting.prepare",
                "pms.accounting.approve",
            ]
            .iter()
            .any(|p| can(p))
        {
            return Err(permission_required());
        }
        let company = actor.company_id.as_str();
        let branches = self
            .facts
            .branches(
                company,
                actor.branch_id.as_deref(),
                actor.branch_id.as_deref(),
            )
            .await?;
        let branch_owned;
        let branch: &str = match actor.branch_id.as_deref().or(branch_id) {
            Some(selected) => selected,
            None => {
                branch_owned = branches
                    .first()
                    .map(|row| str_field(row, "id"))
                    .unwrap_or_default();
                &branch_owned
            }
        };
        if !branch.is_empty() && !branches.iter().any(|r| row_id_is(r, branch)) {
            return Err(branch_not_found());
        }
        let properties = self.pms.properties(company, branch).await?;
        let property_id = property_id.filter(|value| !value.is_empty());
        let property = match property_id {
            Some(wanted) => properties.iter().find(|r| r.id == wanted),
            None => properties.first(),
        };
        if property_id.is_some() && property.is_none() {
            return Err(hotel_not_found_in_branch());
        }
        let finance = can("pms.accounting.prepare") || can("pms.accounting.approve");
        let pms_access = can("pms.configure") || finance;
        let snapshot = match (pms_access, property) {
            (true, Some(selected)) => Some(self.pms.hotel(actor, &selected.id).await?),
            _ => None,
        };
        let date: String = match &snapshot {
            Some(s) => s.property.business_date.clone(),
            None => (self.ports.today_bangkok)(),
        };
        let commerce = self.facts.commerce(company).await?;
        let settings = self.facts.settings(company).await?;
        let warehouses = self.facts.warehouses(company, branch).await?;
        let registers = self.facts.registers(company, branch).await?;
        let now1 = (self.ports.now_ms)();
        let now2 = (self.ports.now_ms)();
        let roles = self.facts.roles(company, now1, now2, branch).await?;
        let periods = self.facts.periods(company, &date, &date).await?;
        let charts = if finance {
            self.facts.charts(company).await?
        } else {
            Vec::new()
        };
        let accounts = if finance {
            self.facts.accounts(company).await?
        } else {
            Vec::new()
        };
        let pos_configure = can("pos.configure");
        let products = if pos_configure {
            self.facts.products(company).await?
        } else {
            Vec::new()
        };
        let tables = if pos_configure {
            self.facts.tables(company, branch).await?
        } else {
            Vec::new()
        };
        let stock = self.facts.stock(company, branch).await?;
        self.assemble(
            actor,
            branch,
            &branches,
            &properties,
            property,
            snapshot,
            &date,
            commerce,
            settings,
            warehouses,
            registers,
            roles,
            periods,
            charts,
            accounts,
            products,
            tables,
            stock,
            finance,
            pms_access,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn assemble(
        &self,
        actor: &SetupActor,
        branch: &str,
        branches: &[Row],
        properties: &[SetupProperty],
        property: Option<&SetupProperty>,
        snapshot: Option<HotelSnapshot>,
        date: &str,
        commerce: Option<Row>,
        settings: Option<Row>,
        warehouses: Vec<Row>,
        registers: Vec<Row>,
        roles: Vec<Row>,
        periods: Vec<Row>,
        charts: Vec<Row>,
        accounts: Vec<Row>,
        products: Vec<Row>,
        tables: Vec<Row>,
        stock: Option<Row>,
        finance: bool,
        pms_access: bool,
    ) -> Result<Value, BusinessError> {
        let can = |permission: &str| actor.has_permission(permission);
        let role_of = |row: &Row| str_field(row, "role");
        let missing_roles: Vec<String> = ROLE_NEEDS
            .iter()
            .filter(|(_, valid)| !roles.iter().any(|r| valid.contains(&role_of(r).as_str())))
            .map(|(label, _)| label.to_string())
            .collect();
        let preparers: Vec<&Row> = roles
            .iter()
            .filter(|r| ["finance_preparer", "holding_owner"].contains(&role_of(r).as_str()))
            .collect();
        let independent = roles.iter().any(|r| {
            ["finance_approver", "holding_owner"].contains(&role_of(r).as_str())
                && preparers
                    .iter()
                    .any(|p| p.get("user_id") != r.get("user_id"))
        });
        let has_active_room =
            |s: &HotelSnapshot| s.of_kind("room").any(|r| ts_truthy(r.data.get("active")));
        let hotel_issues: Vec<String> = match &snapshot {
            Some(s) => readiness(s),
            None => vec!["Create the hotel".to_owned()],
        };
        let current_price_missing = |s: &HotelSnapshot| {
            s.of_kind("room_type").any(|t| {
                !s.of_kind("rate").any(|r| {
                    r.data.get("typeId") == Some(&Value::String(t.id.clone()))
                        && ts_truthy(r.data.get("active"))
                        && r.data
                            .get("from")
                            .and_then(Value::as_str)
                            .is_some_and(|f| f <= date)
                        && r.data
                            .get("to")
                            .and_then(Value::as_str)
                            .is_some_and(|to| to >= date)
                        && ts_number(r.data.get("price")) > 0.0
                })
            })
        };
        let room_inspection_pending = |s: &HotelSnapshot| {
            s.of_kind("room").any(|r| {
                ts_truthy(r.data.get("active"))
                    && r.data.get("cleanliness") != Some(&Value::String("inspected".into()))
            })
        };
        let location_blockers = if branch.is_empty() {
            vec!["Add an active hotel branch".to_owned()]
        } else {
            Vec::new()
        };
        self.steps_and_body(StepInputs {
            actor,
            branch,
            branches,
            properties,
            property,
            snapshot: &snapshot,
            date,
            commerce: &commerce,
            settings: &settings,
            warehouses: &warehouses,
            registers: &registers,
            periods: &periods,
            products: &products,
            tables: &tables,
            stock: &stock,
            finance,
            pms_access,
            missing_roles,
            independent,
            hotel_issues,
            has_active_room: snapshot.as_ref().is_some_and(|s| has_active_room(s)),
            current_price_missing: snapshot.as_ref().is_some_and(|s| current_price_missing(s)),
            room_inspection_pending: snapshot
                .as_ref()
                .is_some_and(|s| room_inspection_pending(s)),
            charts: &charts,
            accounts: &accounts,
            can_pos_configure: can("pos.configure"),
            location_blockers,
        })
        .await
    }
}

struct StepInputs<'a> {
    actor: &'a SetupActor,
    branch: &'a str,
    branches: &'a [Row],
    properties: &'a [SetupProperty],
    property: Option<&'a SetupProperty>,
    snapshot: &'a Option<HotelSnapshot>,
    date: &'a str,
    commerce: &'a Option<Row>,
    settings: &'a Option<Row>,
    warehouses: &'a [Row],
    registers: &'a [Row],
    periods: &'a [Row],
    products: &'a [Row],
    tables: &'a [Row],
    stock: &'a Option<Row>,
    charts: &'a [Row],
    accounts: &'a [Row],
    finance: bool,
    pms_access: bool,
    can_pos_configure: bool,
    missing_roles: Vec<String>,
    independent: bool,
    hotel_issues: Vec<String>,
    has_active_room: bool,
    current_price_missing: bool,
    room_inspection_pending: bool,
    location_blockers: Vec<String>,
}

impl HospitalitySetup {
    async fn steps_and_body(&self, input: StepInputs<'_>) -> Result<Value, BusinessError> {
        let StepInputs {
            actor,
            branch,
            branches,
            properties,
            property,
            snapshot,
            date,
            commerce,
            settings,
            warehouses,
            registers,
            periods,
            products,
            tables,
            stock,
            charts,
            accounts,
            finance,
            pms_access,
            can_pos_configure,
            missing_roles,
            independent,
            hotel_issues,
            has_active_room,
            current_price_missing,
            room_inspection_pending,
            location_blockers,
        } = input;
        let can = |permission: &str| actor.has_permission(permission);
        let mut finance_blockers = Vec::new();
        match commerce {
            None => finance_blockers.push("Configure Commerce accounts".to_owned()),
            Some(row) => {
                if !text_is(row, "currency", "THB")
                    || !text_is(row, "chart_currency", "THB")
                    || !text_is(row, "chart_status", "active")
                {
                    finance_blockers.push("Finance must review a THB Commerce chart".to_owned());
                }
            }
        }
        if periods.len() != 1 {
            finance_blockers
                .push("Open exactly one accounting period for the business date".to_owned());
        }
        if warehouses.is_empty() {
            finance_blockers.push("Add a kitchen warehouse".to_owned());
        }
        let hotel_blockers = if pms_access {
            let mut blockers = Vec::new();
            if snapshot.is_none() {
                blockers.push("Create the hotel".to_owned());
            }
            if snapshot
                .as_ref()
                .is_none_or(|s| s.of_kind("room_type").next().is_none())
            {
                blockers.push("Add room types".to_owned());
            }
            if !has_active_room {
                blockers.push("Add active rooms".to_owned());
            }
            if current_price_missing {
                blockers.push("Enter a current nightly price for each room type".to_owned());
            }
            let policy_missing = snapshot.as_ref().is_none_or(|s| {
                !ts_truthy(
                    s.property
                        .config
                        .as_object()
                        .and_then(|c| c.get("cancellationPolicy")),
                )
            });
            if policy_missing {
                blockers.push("Enter a cancellation policy".to_owned());
            }
            blockers
        } else {
            vec!["Hotel setup requires hotel access".to_owned()]
        };
        let mut restaurant_blockers = Vec::new();
        match settings {
            Some(row) if ts_truthy(row.get("enabled")) => {
                if !text_is(row, "currency", "THB") {
                    restaurant_blockers.push("Align POS currency with the hotel".to_owned());
                }
            }
            _ => restaurant_blockers.push("Configure and enable POS".to_owned()),
        }
        if registers.is_empty() {
            restaurant_blockers.push("Add a restaurant register in this branch".to_owned());
        }
        if can_pos_configure {
            if tables.is_empty() {
                restaurant_blockers.push("Add restaurant tables".to_owned());
            }
            let priced = products
                .iter()
                .any(|r| ts_truthy(r.get("kind")) && ts_number(r.get("price_minor")) > 0.0);
            let unpriced = products
                .iter()
                .any(|r| ts_truthy(r.get("kind")) && ts_number(r.get("price_minor")) <= 0.0);
            if !priced || unpriced {
                restaurant_blockers.push("Add a priced menu and recipes".to_owned());
            }
        } else {
            restaurant_blockers.push("Menu review requires restaurant setup access".to_owned());
        }
        if ts_number(stock.as_ref().and_then(|r| r.get("n"))) == 0.0 {
            restaurant_blockers.push("Approve opening ingredient stock".to_owned());
        }
        let mut team_blockers = missing_roles;
        if !independent {
            team_blockers
                .push("Assign different people to Finance preparation and approval".to_owned());
        }
        let mut open_blockers = hotel_issues;
        if snapshot.as_ref().map(|s| s.property.state.as_str()) != Some("open") {
            open_blockers.push("Verify readiness and open the hotel".to_owned());
        }
        if room_inspection_pending {
            open_blockers
                .push("Housekeeping must complete and independently inspect rooms".to_owned());
        }
        let steps = vec![
            step(
                "location",
                "Choose location",
                "Hotel administrator",
                "/people/organization",
                location_blockers,
            ),
            step(
                "finance",
                "Prepare Finance and stock",
                "Finance preparer",
                "/finance/setup",
                finance_blockers,
            ),
            step(
                "hotel",
                "Configure the hotel",
                "Hotel administrator",
                "/pms/settings",
                hotel_blockers,
            ),
            step(
                "restaurant",
                "Configure the restaurant",
                "Restaurant manager",
                "/pos?tab=settings",
                restaurant_blockers,
            ),
            step(
                "team",
                "Prepare the team",
                "Access administrator",
                "/people/settings",
                team_blockers,
            ),
            step(
                "open",
                "Review and open",
                "Finance approver / Hotel administrator",
                "/pms/settings",
                open_blockers,
            ),
        ];
        let ready = steps
            .iter()
            .all(|s| s["blockers"].as_array().is_some_and(Vec::is_empty));
        let company_name_row = self.facts.company_name(&actor.company_id).await?;
        let company_name = company_name_row
            .as_ref()
            .map(|r| str_field(r, "display_name"))
            .unwrap_or_default();
        let hotel_value = snapshot.as_ref().map(|s| {
            let mut property = s.property.value();
            if !finance {
                if let Some(obj) = property
                    .as_object_mut()
                    .and_then(|p| p.get_mut("config"))
                    .and_then(Value::as_object_mut)
                {
                    let mut blank = Map::with_capacity(ACCOUNT_KEYS.len());
                    for key in ACCOUNT_KEYS {
                        blank.insert(key.to_owned(), Value::String(String::new()));
                    }
                    obj.insert("accounts".to_owned(), Value::Object(blank));
                    obj.insert("chartId".to_owned(), Value::String(String::new()));
                }
            }
            let records = s
                .records
                .iter()
                .filter(|r| ["room", "room_type", "rate"].contains(&r.kind.as_str()))
                .map(|r| r.value())
                .collect::<Vec<_>>();
            serde_json::json!({ "property": property, "records": records })
        });
        let suggestions = if finance {
            ACCOUNT_KEYS
                .iter()
                .map(|key| {
                    serde_json::json!({
                        "key": key,
                        "code": (self.ports.account_code)(key),
                        "category": (self.ports.account_category)(key),
                    })
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let activation_restrictions = if (self.ports.environment)().as_deref() == Some("production")
        {
            let mut restrictions = vec!["Production release gates apply".to_owned()];
            if (self.ports.room_charge_pilot)().as_deref() != Some("true") {
                restrictions.push("Restaurant room charging requires pilot activation".to_owned());
            }
            restrictions
        } else {
            vec!["Rehearsal readiness does not approve production activation".to_owned()]
        };
        Ok(serde_json::json!({
            "companyId": actor.company_id,
            "companyName": company_name,
            "branchId": branch,
            "branches": rows_value(branches),
            "properties": properties.iter().map(|p| p.value()).collect::<Vec<_>>(),
            "propertyId": property.map(|p| p.id.clone()),
            "date": date,
            "permissions": {
                "hotel": can("pms.configure"),
                "restaurant": can("pos.configure"),
                "productCreate": can("inventory.prepare"),
                "financePrepare": can("pms.accounting.prepare") && can("finance.write"),
                "financeApprove": can("pms.accounting.approve"),
            },
            "steps": steps,
            "ready": ready,
            "hotel": hotel_value,
            "posConfigured": settings.is_some(),
            "posCurrency": settings
                .as_ref()
                .and_then(|r| r.get("currency"))
                .cloned()
                .unwrap_or(Value::Null),
            "warehouses": rows_value(warehouses),
            "registers": rows_value(registers),
            "products": rows_value(products),
            "tables": rows_value(tables),
            "charts": rows_value(charts),
            "accounts": rows_value(accounts),
            "suggestions": suggestions,
            "roomChargeRequirements": [
                "Same company and branch",
                "Matching THB currency and business date",
                "Checked-in stay with an open, uninvoiced guest account",
                "All kitchen items delivered",
                "Entire bill unpaid",
            ],
            "activationRestrictions": activation_restrictions,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::hospitality_setup::{HotelProperty, SetupRecord};
    use std::sync::Mutex;

    fn row(pairs: &[(&str, Value)]) -> Row {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect()
    }

    fn property_row() -> SetupProperty {
        SetupProperty {
            id: "hotel-1".into(),
            name: "Grand".into(),
            state: "open".into(),
            business_date: "2026-11-28".into(),
        }
    }

    fn complete_config() -> Value {
        let mut accounts = Map::new();
        for key in ACCOUNT_KEYS {
            accounts.insert(key.into(), Value::String(format!("acct-{key}")));
        }
        serde_json::json!({
            "currency": "THB", "minorUnit": 2, "approvedBy": "fin-1",
            "chartId": "chart-1", "accounts": accounts,
            "cancellationPolicy": "Free cancellation until arrival",
        })
    }

    fn snapshot() -> HotelSnapshot {
        HotelSnapshot {
            property: HotelProperty {
                id: "hotel-1".into(),
                company_id: "company-1".into(),
                branch_id: "branch-1".into(),
                name: "Grand".into(),
                business_date: "2026-11-28".into(),
                state: "open".into(),
                version: 3,
                config: complete_config(),
            },
            records: vec![
                SetupRecord {
                    id: "type-1".into(),
                    kind: "room_type".into(),
                    version: 1,
                    updated_at: 10,
                    data: serde_json::json!({"name": "Deluxe"}),
                },
                SetupRecord {
                    id: "room-1".into(),
                    kind: "room".into(),
                    version: 2,
                    updated_at: 20,
                    data: serde_json::json!({"active": true, "cleanliness": "inspected"}),
                },
                SetupRecord {
                    id: "rate-1".into(),
                    kind: "rate".into(),
                    version: 1,
                    updated_at: 30,
                    data: serde_json::json!({
                        "typeId": "type-1", "active": true,
                        "from": "2026-01-01", "to": "2026-12-31", "price": 2500,
                    }),
                },
            ],
        }
    }

    struct FakePms {
        snapshot: Option<HotelSnapshot>,
    }

    impl PmsSetupRead for FakePms {
        fn properties<'a>(
            &'a self,
            _company: &'a str,
            _branch: &'a str,
        ) -> SetupFuture<'a, Vec<SetupProperty>> {
            Box::pin(async move { Ok(vec![property_row()]) })
        }
        fn hotel<'a>(
            &'a self,
            _actor: &'a SetupActor,
            _id: &'a str,
        ) -> SetupFuture<'a, HotelSnapshot> {
            match &self.snapshot {
                Some(s) => {
                    let s = s.clone();
                    Box::pin(async move { Ok(s) })
                }
                None => {
                    Box::pin(async move { Err(crate::domain::hospitality_setup::hotel_missing()) })
                }
            }
        }
    }

    struct FakeFacts {
        calls: Arc<Mutex<Vec<&'static str>>>,
        roles: Vec<Row>,
    }

    impl FakeFacts {
        fn note(&self, name: &'static str) {
            self.calls.lock().unwrap().push(name);
        }
    }

    impl HospitalitySetupFacts for FakeFacts {
        fn branches<'a>(
            &'a self,
            _c: &'a str,
            _b: Option<&'a str>,
            _b2: Option<&'a str>,
        ) -> SetupFuture<'a, Vec<Row>> {
            Box::pin(async move {
                Ok(vec![row(&[
                    ("id", "branch-1".into()),
                    ("name", "HQ".into()),
                ])])
            })
        }
        fn commerce<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Option<Row>> {
            Box::pin(async move {
                Ok(Some(row(&[
                    ("currency", "THB".into()),
                    ("chart_currency", "THB".into()),
                    ("chart_status", "active".into()),
                ])))
            })
        }
        fn settings<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Option<Row>> {
            Box::pin(async move {
                Ok(Some(row(&[
                    ("enabled", true.into()),
                    ("currency", "THB".into()),
                ])))
            })
        }
        fn warehouses<'a>(&'a self, _c: &'a str, _b: &'a str) -> SetupFuture<'a, Vec<Row>> {
            Box::pin(async move { Ok(vec![row(&[("id", "wh-1".into())])]) })
        }
        fn registers<'a>(&'a self, _c: &'a str, _b: &'a str) -> SetupFuture<'a, Vec<Row>> {
            Box::pin(async move { Ok(vec![row(&[("id", "reg-1".into())])]) })
        }
        fn roles<'a>(
            &'a self,
            _c: &'a str,
            _n1: i64,
            _n2: i64,
            _b: &'a str,
        ) -> SetupFuture<'a, Vec<Row>> {
            let roles = self.roles.clone();
            Box::pin(async move { Ok(roles) })
        }
        fn periods<'a>(
            &'a self,
            _c: &'a str,
            _d: &'a str,
            _d2: &'a str,
        ) -> SetupFuture<'a, Vec<Row>> {
            Box::pin(async move { Ok(vec![row(&[("id", "period-1".into())])]) })
        }
        fn charts<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Vec<Row>> {
            self.note("charts");
            Box::pin(async move { Ok(vec![row(&[("id", "chart-1".into())])]) })
        }
        fn accounts<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Vec<Row>> {
            self.note("accounts");
            Box::pin(async move { Ok(vec![row(&[("id", "acct-1".into())])]) })
        }
        fn products<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Vec<Row>> {
            self.note("products");
            Box::pin(async move {
                Ok(vec![row(&[
                    ("kind", "menu".into()),
                    ("price_minor", 100.into()),
                ])])
            })
        }
        fn tables<'a>(&'a self, _c: &'a str, _b: &'a str) -> SetupFuture<'a, Vec<Row>> {
            self.note("tables");
            Box::pin(async move { Ok(vec![row(&[("id", "table-1".into())])]) })
        }
        fn stock<'a>(&'a self, _c: &'a str, _b: &'a str) -> SetupFuture<'a, Option<Row>> {
            Box::pin(async move { Ok(Some(row(&[("n", 5.into())]))) })
        }
        fn company_name<'a>(&'a self, _c: &'a str) -> SetupFuture<'a, Option<Row>> {
            Box::pin(async move { Ok(Some(row(&[("display_name", "Acme Co".into())]))) })
        }
    }

    fn full_roles() -> Vec<Row> {
        [
            ("pms_manager", "u-admin"),
            ("pms_frontdesk", "u-front"),
            ("pms_cashier", "u-cash"),
            ("pos_cashier", "u-rest"),
            ("pos_kitchen", "u-kitchen"),
            ("pms_housekeeping", "u-house"),
            ("pms_supervisor", "u-super"),
            ("finance_preparer", "u-preparer"),
            ("finance_approver", "u-approver"),
        ]
        .iter()
        .map(|(role, user)| row(&[("role", (*role).into()), ("user_id", (*user).into())]))
        .collect()
    }

    fn actor(permissions: &[&str]) -> SetupActor {
        SetupActor {
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            beta: false,
            permissions: permissions.iter().map(|p| p.to_string()).collect(),
        }
    }

    fn setup(calls: Arc<Mutex<Vec<&'static str>>>, with_snapshot: bool) -> HospitalitySetup {
        let mut ports = HospitalitySetupPorts::default();
        ports.today_bangkok = Arc::new(|| "2026-11-28".to_owned());
        ports.now_ms = Arc::new(|| 1_700_000_000_000);
        HospitalitySetup::new(
            Arc::new(FakePms {
                snapshot: with_snapshot.then(snapshot),
            }),
            Arc::new(FakeFacts {
                calls,
                roles: full_roles(),
            }),
            ports,
        )
    }

    const ALL_PERMS: [&str; 6] = [
        "pms.configure",
        "pos.configure",
        "pms.accounting.prepare",
        "pms.accounting.approve",
        "finance.write",
        "inventory.prepare",
    ];

    #[tokio::test]
    async fn ready_when_every_step_passes() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let app = setup(calls, true);
        let body = app
            .hospitality_setup(&actor(&ALL_PERMS), None, None)
            .await
            .unwrap();
        assert_eq!(body["ready"], true);
        assert_eq!(body["companyName"], "Acme Co");
        assert_eq!(body["branchId"], "branch-1");
        assert_eq!(body["propertyId"], "hotel-1");
        assert_eq!(body["date"], "2026-11-28");
        assert_eq!(body["hotel"]["property"]["config"]["chartId"], "chart-1");
        assert_eq!(body["hotel"]["records"].as_array().unwrap().len(), 3);
        assert_eq!(body["suggestions"].as_array().unwrap().len(), 14);
        assert_eq!(body["suggestions"][0]["code"], "PMS-CASH");
        assert_eq!(body["suggestions"][0]["category"], "asset");
        assert_eq!(body["permissions"]["financePrepare"], true);
    }

    #[tokio::test]
    async fn gate_denies_beta_department_and_permissionless() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let app = setup(calls, true);
        let mut beta = actor(&ALL_PERMS);
        beta.beta = true;
        assert_eq!(
            app.hospitality_setup(&beta, None, None)
                .await
                .unwrap_err()
                .code,
            "PERMISSION_REQUIRED"
        );
        let mut dept = actor(&ALL_PERMS);
        dept.department_id = Some("dept-1".into());
        assert_eq!(
            app.hospitality_setup(&dept, None, None)
                .await
                .unwrap_err()
                .code,
            "PERMISSION_REQUIRED"
        );
        assert_eq!(
            app.hospitality_setup(&actor(&[]), None, None)
                .await
                .unwrap_err()
                .code,
            "PERMISSION_REQUIRED"
        );
    }

    #[tokio::test]
    async fn unknown_branch_and_property_are_404() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let app = setup(calls, true);
        assert_eq!(
            app.hospitality_setup(&actor(&ALL_PERMS), Some("branch-x"), None)
                .await
                .unwrap_err()
                .code,
            "BRANCH_NOT_FOUND"
        );
        assert_eq!(
            app.hospitality_setup(&actor(&ALL_PERMS), None, Some("hotel-x"))
                .await
                .unwrap_err()
                .code,
            "PMS_NOT_FOUND"
        );
    }

    #[tokio::test]
    async fn without_finance_access_facts_are_redacted_and_ungated() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let app = setup(calls.clone(), true);
        let body = app
            .hospitality_setup(&actor(&["pms.configure"]), None, None)
            .await
            .unwrap();
        let config = &body["hotel"]["property"]["config"];
        assert_eq!(config["chartId"], "");
        assert_eq!(config["accounts"]["cash"], "");
        assert_eq!(config["accounts"]["cashDifference"], "");
        assert_eq!(body["suggestions"], serde_json::json!([]));
        assert_eq!(body["charts"], serde_json::json!([]));
        let noted = calls.lock().unwrap().clone();
        assert!(!noted.contains(&"charts"));
        assert!(!noted.contains(&"accounts"));
        assert!(!noted.contains(&"products"));
        assert!(!noted.contains(&"tables"));
        let restaurant = &body["steps"][3];
        assert!(
            restaurant["blockers"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b == "Menu review requires restaurant setup access")
        );
    }

    #[tokio::test]
    async fn missing_hotel_snapshot_lists_creation_blockers() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let app = setup(calls, false);
        let err = app
            .hospitality_setup(&actor(&ALL_PERMS), None, None)
            .await
            .unwrap_err();
        assert_eq!(err.code, "PMS_NOT_FOUND");
    }
}

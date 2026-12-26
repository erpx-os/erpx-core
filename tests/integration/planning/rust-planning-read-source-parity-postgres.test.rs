//! Same-transaction live-vs-native parity for the Planning read-source tail
//! (`G4 / migrate.planning.read-source-port`).
//!
//! For each retained statement the exact TypeScript SQL (the registered plan
//! literal, frozen against the TypeScript source in the owner crate's unit
//! tests) is executed with the ordered values the live caller passes. The
//! owner-local native plan is bound through `bind()` and executed on the SAME
//! freshly opened transaction over the same fixture rows, including an
//! uncommitted write. Row projections must match. Nothing commits and no
//! caller is switched here (the TS readers were retired by W304).
#![allow(dead_code)]
#[path = "../../support/rust-postgres.rs"]
mod fixture;

use erpx_planning_server::public::read_source as plans;
use erpx_planning_server::public::{BindField, ReadScope, bind};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row, TypeInfo, ValueRef};

/// The retained authority, read at compile time. The owner crate's
/// `byte_parity_with_retained_typescript_statements` test binds every plan to
/// these exact files; this suite binds the same files again at suite scope.
/// W304 retired the TS readers: command sources and the allocated guards now
/// live inline in `adapters/scenarios.ts`, and the resource write guards are
/// native in `adapters/resources.rs`.
const TS_COMMANDS: &str =
    include_str!("../../../modules/planning/server/src/adapters/scenarios.ts");
const TS_RESOURCES: &str =
    include_str!("../../../modules/planning/server/src/adapters/scenarios.ts");
const NATIVE_RESOURCES: &str =
    include_str!("../../../modules/planning/server/src/adapters/resources.rs");

const DDL: &str = "\
CREATE TABLE organization_nodes(id text primary key,kind text,slug text,display_name text,parent_id text,company_id text,branch_id text,status text,hierarchy_revision bigint);\
CREATE TABLE commerce_products(id text primary key,company_id text,name text,status text,item_type text);\
CREATE TABLE commerce_warehouses(id text primary key,company_id text,name text,branch_id text,status text);\
CREATE TABLE manufacturing_specifications(id text primary key,company_id text,name text,output_product_id text);\
CREATE TABLE planning_scenarios(id text primary key,company_id text,branch_id text,warehouse_id text,specification_id text,specification_version bigint,demand_quantity_milli bigint,due_date text,capacity_minutes bigint,shortages_json text,context_json text,status text,created_by text,version bigint,created_at bigint,updated_at bigint);\
CREATE TABLE planning_recommendations(id text primary key,scenario_id text,scenario_version bigint,recommended_quantity_milli bigint,required_minutes bigint,feasible_date text,status text,created_by text,reviewed_by text,version bigint,created_at bigint,updated_at bigint);\
CREATE TABLE production_resources(id text primary key,company_id text,branch_id text,code text,name text,daily_minutes bigint,work_weekdays_json text,status text,version bigint,created_by text,created_at bigint,updated_at bigint);\
CREATE TABLE production_resource_calendar(resource_id text,work_date text,available_minutes bigint,reason text,version bigint,updated_by text,updated_at bigint,primary key(resource_id,work_date));\
CREATE TABLE planning_resource_allocations(id text primary key,scenario_id text,resource_id text,work_date text,minutes bigint,created_by text,created_at bigint,released_at bigint);\
CREATE TABLE manufacturing_specification_operations(id text primary key,specification_id text,resource_id text,ordinal bigint);\
CREATE TABLE manufacturing_specification_lines(id text primary key,specification_id text,product_id text);\
CREATE TABLE manufacturing_orders(id text primary key,company_id text,branch_id text,warehouse_id text,recommendation_id text,specification_id text,specification_version bigint,planned_quantity_milli bigint,created_by text,created_at bigint);\
CREATE TABLE assignments(id text primary key,user_id text,role text,company_id text,scope_kind text,scope_node_id text,valid_from bigint,valid_until bigint,revoked_at bigint);\
CREATE TABLE company_package_grants(company_id text,package_id text,package_version bigint,starts_at bigint,state text);\
CREATE TABLE company_package_history_rights(company_id text,package_id text,package_version bigint,source_grant_version bigint,source_event_id text,retained_at bigint);\
CREATE FUNCTION iam_assignment_active(text,bigint) RETURNS boolean LANGUAGE sql STABLE AS $$ SELECT EXISTS(SELECT 1 FROM assignments a WHERE a.id=$1 AND a.revoked_at IS NULL AND $2>=a.valid_from AND $2<a.valid_until) $$;\
CREATE FUNCTION iam_principal_active(text,text,bigint) RETURNS boolean LANGUAGE sql STABLE AS $$ SELECT EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=$1 AND a.company_id=$2 AND a.revoked_at IS NULL AND $3>=a.valid_from AND $3<a.valid_until) $$;\
CREATE FUNCTION iam_role_allows(text,text,text) RETURNS boolean LANGUAGE sql STABLE AS $$ SELECT EXISTS(SELECT 1 FROM assignments a WHERE a.role=$1 AND a.company_id=$2) AND $3='records.read' $$;\
INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES ('company','company','company','Company',NULL,'company',NULL,'active',1),('branch','branch','branch','Branch','company','company','branch','active',1),('branch-b','branch','branch-b','Branch B','company','company','branch-b','active',1),('foreign','company','foreign','Foreign',NULL,'foreign',NULL,'active',1);\
INSERT INTO commerce_products VALUES ('output','company','Bounded output','active','product'),('foreign-output','foreign','Foreign output','active','product');\
INSERT INTO commerce_warehouses VALUES ('warehouse','company','Warehouse','branch','active'),('warehouse-b','company','Warehouse B','branch-b','active'),('warehouse-f','foreign','Foreign warehouse','foreign','active');\
INSERT INTO manufacturing_specifications VALUES ('spec','company','Spec','output'),('spec-b','company','Spec B','output'),('spec-f','foreign','Foreign Spec','foreign-output');\
INSERT INTO planning_scenarios VALUES \
 ('scenario','company','branch','warehouse','spec',2,2000,'2026-10-04',120,'[{\"productId\":\"material\",\"requiredMilli\":4000,\"availableMilli\":1000,\"incomingMilli\":2000,\"shortageMilli\":1000}]','{}','calculated','planner',3,100,300),\
 ('scenario-b','company','branch-b','warehouse-b','spec-b',2,3000,'2026-10-05',60,'[]','{}','calculated','planner',4,100,200),\
 ('scenario-f','foreign','foreign','warehouse-f','spec-f',2,1000,'2026-10-06',30,'[]','{}','calculated','planner',1,100,100);\
INSERT INTO planning_recommendations VALUES \
 ('recommendation','scenario',1,2000,60,'2026-10-04','proposed','planner',NULL,2,100,300),\
 ('recommendation-b','scenario-b',1,3000,30,'2026-10-05','approved','other','reviewer',4,100,200),\
 ('recommendation-f','scenario-f',1,1000,15,'2026-10-06','proposed','planner',NULL,1,100,100);\
INSERT INTO production_resources VALUES \
 ('resource','company','branch','RES','Resource',480,'[1,2,3,4,5]','active',5,'planner',100,300),\
 ('resource-b','company','branch-b','RESB','Resource B',360,'[1,2,3]','archived',2,'planner',100,200),\
 ('resource-f','foreign','foreign','RESF','Foreign resource',480,'[]','active',1,'planner',100,100);\
INSERT INTO production_resource_calendar VALUES ('resource','2026-11-24',480,'shift',2,'planner',300),('resource','2026-11-25',0,'closed',1,'planner',200);\
INSERT INTO planning_resource_allocations VALUES ('allocation','scenario','resource','2026-11-24',30,'planner',100,NULL),('allocation-released','scenario','resource','2026-11-25',60,'planner',100,200);\
INSERT INTO manufacturing_specification_operations VALUES ('operation','spec','resource',1),('operation-b','spec-b','resource-b',2);\
INSERT INTO manufacturing_specification_lines VALUES ('line','spec','output'),('line-b','spec-b','output');\
INSERT INTO manufacturing_orders VALUES ('order','company','branch','warehouse','recommendation','spec',2,2000,'planner',100);\
INSERT INTO assignments VALUES ('planner','planner','planner','company','holding',NULL,0,9007199254740991,NULL);\
INSERT INTO company_package_grants VALUES ('company','manufacturing',1,0,'active'),('company','manufacturing-mrp',1,0,'active'),('foreign','manufacturing',1,0,'active');\
INSERT INTO company_package_history_rights VALUES ('company','manufacturing',1,1,'event-fixture',0);";

/// Convert the runtime `?` placeholders to Postgres `$n`. A `?` inside a
/// single-quoted literal (the retained jsonpath) is data, not a bind.
fn pg(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut quoted = false;
    let mut index = 1;
    let mut chars = sql.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            out.push(ch);
            if ch == '\'' {
                if chars.peek() == Some(&'\'') {
                    out.push(chars.next().unwrap());
                } else {
                    quoted = false;
                }
            }
        } else if ch == '\'' {
            quoted = true;
            out.push(ch);
        } else if ch == '?' {
            out.push('$');
            out.push_str(&index.to_string());
            index += 1;
        } else {
            out.push(ch);
        }
    }
    out
}

/// A bound value whose Postgres type follows the registered bind field.
#[derive(Clone, Debug)]
enum Value {
    Text(Option<String>),
    Int(Option<i64>),
}

impl Value {
    fn from_field(field: BindField, value: &Option<String>) -> Self {
        match field {
            BindField::Version | BindField::Minutes | BindField::AvailableMinutes | BindField::Now => {
                Value::Int(value.as_deref().and_then(|text| text.parse::<i64>().ok()))
            }
            _ => Value::Text(value.clone()),
        }
    }
}

/// Read every cell as text so text and bigint projections compare uniformly.
fn cell(row: &sqlx::postgres::PgRow, index: usize) -> Option<String> {
    if let Ok(value) = row.try_get::<Option<i64>, _>(index) {
        return value.map(|number| number.to_string());
    }
    // PG `sum(bigint)` projects numeric, which neither i64 nor text decodes;
    // without this decode both sides of such a case compare as None==None.
    // No decimal type is enabled in the workspace sqlx features and the root
    // manifest is out of scope, so decode the wire format (base-10000 digits)
    // directly from the raw value bytes.
    let raw = row
        .try_get_raw(index)
        .ok()
        .filter(|value| value.type_info().name() == "NUMERIC");
    if let Some(raw) = raw {
        if raw.is_null() {
            return None;
        }
        if let Ok(bytes) = raw.as_bytes() {
            return numeric_text(bytes);
        }
    }
    if let Ok(value) = row.try_get::<Option<f64>, _>(index) {
        return value.map(|number| {
            if number.fract() == 0.0 && number.abs() < 9.0e15 {
                (number as i64).to_string()
            } else {
                number.to_string()
            }
        });
    }
    row.try_get::<Option<String>, _>(index).unwrap_or(None)
}

/// Decode a Postgres numeric wire value (ndigits, weight, sign, scale, then
/// base-10000 digits) to its plain decimal text.
fn numeric_text(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 8 {
        return None;
    }
    let ndigits_raw = i16::from_be_bytes([bytes[0], bytes[1]]);
    if ndigits_raw < 0 {
        return None;
    }
    let ndigits = ndigits_raw as usize;
    // Reject truncated wire values before allocating or indexing by them.
    if bytes.len() < 8usize.checked_add(ndigits.checked_mul(2)?)? {
        return None;
    }
    let weight = i16::from_be_bytes([bytes[2], bytes[3]]);
    let sign = u16::from_be_bytes([bytes[4], bytes[5]]);
    let scale = i16::from_be_bytes([bytes[6], bytes[7]]) as i32;
    if sign == 0xC000 {
        return Some("NaN".to_owned());
    }
    if sign == 0xD000 {
        return Some("Infinity".to_owned());
    }
    if sign == 0xF000 {
        return Some("-Infinity".to_owned());
    }
    if sign != 0x0000 && sign != 0x4000 {
        return None;
    }
    let mut digits = Vec::with_capacity(ndigits);
    for i in 0..ndigits {
        let off = 8 + i * 2;
        let digit = i16::from_be_bytes([bytes[off], bytes[off + 1]]) as i32;
        // Base-10000 groups are always in 0..=9999 on the wire.
        if !(0..=9999).contains(&digit) {
            return None;
        }
        digits.push(digit);
    }
    let int_groups = (weight as i32 + 1).max(0) as usize;
    let mut out = String::new();
    if int_groups == 0 {
        out.push('0');
    } else {
        for (i, digit) in digits.iter().take(int_groups).enumerate() {
            out.push_str(&if i == 0 { digit.to_string() } else { format!("{digit:04}") });
        }
        for _ in digits.len()..int_groups {
            out.push_str("0000");
        }
        if out.is_empty() {
            out.push('0');
        }
        let trimmed = out.trim_start_matches('0');
        out = if trimmed.is_empty() { "0".to_owned() } else { trimmed.to_owned() };
    }
    // A negative display scale draws no fractional digits (Postgres output
    // ignores it; the digits and weight already encode the magnitude), and
    // casting it to usize would pad the fraction without bound.
    if scale > 0 {
        let scale = scale as usize;
        let mut frac = String::new();
        // When the first stored group sits below the 10^-4 place (weight
        // below -1), the intervening fractional groups are implicit zeros:
        // canonical PG wire omits them (0.00001 stores one group at weight
        // -2, not a zero group at -1 followed by one at -2).
        if weight < -1 {
            // Cap at the display scale: the fraction is truncated to
            // `scale` below, so leading groups past it cannot matter.
            let lead = ((-1 - weight as i32) as usize).saturating_mul(4).min(scale);
            frac.push_str(&"0".repeat(lead));
        }
        for digit in digits.iter().skip(int_groups) {
            frac.push_str(&format!("{digit:04}"));
        }
        frac.truncate(scale);
        while frac.len() < scale {
            frac.push('0');
        }
        out.push('.');
        out.push_str(&frac);
    }
    if sign == 0x4000 && !digits.iter().all(|&digit| digit == 0) {
        out.insert(0, '-');
    }
    Some(out)
}

#[test]
fn numeric_wire_decode_matches_postgres_text() {
    // ndigits, weight, sign, scale, then base-10000 digits (big-endian i16).
    let wire = |ndigits: i16, weight: i16, sign: u16, scale: i16, digits: &[i16]| {
        let mut bytes = Vec::new();
        for part in [ndigits, weight] {
            bytes.extend_from_slice(&part.to_be_bytes());
        }
        bytes.extend_from_slice(&sign.to_be_bytes());
        bytes.extend_from_slice(&scale.to_be_bytes());
        for digit in digits {
            bytes.extend_from_slice(&digit.to_be_bytes());
        }
        bytes
    };
    assert_eq!(numeric_text(&wire(1, 0, 0, 0, &[45])).as_deref(), Some("45"));
    assert_eq!(numeric_text(&wire(2, 1, 0, 0, &[1, 0])).as_deref(), Some("10000"));
    assert_eq!(numeric_text(&wire(3, 1, 0, 1, &[1, 2345, 6000])).as_deref(), Some("12345.6"));
    assert_eq!(numeric_text(&wire(1, 0, 0x4000, 0, &[7])).as_deref(), Some("-7"));
    assert_eq!(numeric_text(&wire(0, 0, 0, 0, &[])).as_deref(), Some("0"));
    assert_eq!(numeric_text(&wire(1, -1, 0, 2, &[4500])).as_deref(), Some("0.45"));
    assert_eq!(numeric_text(&wire(1, -1, 0x4000, 2, &[4500])).as_deref(), Some("-0.45"));
    assert_eq!(numeric_text(&wire(1, -1, 0, 3, &[10])).as_deref(), Some("0.001"));
    assert_eq!(numeric_text(&wire(2, 1, 0, -2, &[1, 2300])).as_deref(), Some("12300"));
    assert_eq!(numeric_text(&wire(0, 0, 0xD000, 0, &[])).as_deref(), Some("Infinity"));
    assert_eq!(numeric_text(&wire(0, 0, 0xF000, 0, &[])).as_deref(), Some("-Infinity"));
    // First stored group below the 10^-4 place: implicit zero groups lead.
    assert_eq!(numeric_text(&wire(1, -2, 0, 5, &[1000])).as_deref(), Some("0.00001"));
    assert_eq!(numeric_text(&wire(2, -2, 0, 12, &[1000, 2300])).as_deref(), Some("0.000010002300"));
    assert_eq!(numeric_text(&wire(1, -3, 0, 12, &[1])).as_deref(), Some("0.000000000001"));
    assert_eq!(numeric_text(&wire(1, -2, 0x4000, 5, &[1000])).as_deref(), Some("-0.00001"));
    assert_eq!(numeric_text(&wire(1, 0, 0x4000, 2, &[0])).as_deref(), Some("0.00"));
    // A group far below the display scale truncates to zeros at that scale.
    assert_eq!(numeric_text(&wire(1, -100, 0, 5, &[1000])).as_deref(), Some("0.00000"));
    // Corrupt wire values decode to None instead of panicking or shifting digits.
    assert_eq!(numeric_text(&wire(-1, 0, 0, 0, &[])), None);
    assert_eq!(numeric_text(&wire(2, 0, 0, 0, &[5])), None);
    assert_eq!(numeric_text(&wire(1, 0, 0, 0, &[10000])), None);
    assert_eq!(numeric_text(&wire(1, 0, 0, 0, &[-1])), None);
    assert_eq!(numeric_text(&wire(1, 0, 0x1234, 0, &[7])), None);
    assert_eq!(numeric_text(&[0, 0, 0]), None);
}

async fn execute(
    conn: &mut PgConnection,
    sql: &str,
    values: &[Value],
) -> Vec<Vec<Option<String>>> {
    // Guards are predicates inside the caller's atomic assertion; the native
    // Workflow assertion wraps them as a scalar. Do the same for this harness.
    let wrapped = if sql.starts_with("EXISTS(")
        || sql.starts_with("NOT EXISTS(")
        || sql.starts_with("COALESCE(")
    {
        format!("SELECT ({sql})::text AS ok")
    } else {
        sql.to_owned()
    };
    let mut query = sqlx::query(AssertSqlSafe(pg(&wrapped)));
    for value in values {
        query = match value {
            Value::Text(text) => query.bind(text.clone()),
            Value::Int(number) => query.bind(*number),
        };
    }
    query
        .fetch_all(&mut *conn)
        .await
        .unwrap_or_else(|error| panic!("failed SQL: {wrapped}\nerror: {error:?}"))
        .iter()
        .map(|row| (0..row.columns().len()).map(|index| cell(row, index)).collect())
        .collect()
}

struct Case<'a> {
    kind: &'static str,
    scope: ReadScope<'a>,
    /// The exact ordered values the retained TypeScript caller binds.
    live: Vec<Option<String>>,
}

fn cases<'a>() -> Vec<Case<'a>> {
    let s = |record, company, branch| ReadScope {
        record_id: record,
        company_id: Some(company),
        branch_id: branch,
        specification_id: Some("spec"),
        resource_id: Some("resource"),
        work_date: Some("2026-11-24"),
        from: Some("2026-01-01"),
        to: Some("2026-12-31"),
        version: Some(3),
        user_id: Some("planner"),
        minutes: Some(30),
        available_minutes: Some(480),
        department_id: Some("dept-fixture"),
        assignment_id: Some("planner"),
        role: Some("planner"),
        full: Some(true),
        now: Some("400"),
    };
    let t = |value: &str| Some(value.to_owned());
    // Guard cases bind the fixture's actual versions so the positive path is
    // exercised; the shared scope version (3) holds for no guard fixture row.
    fn ver<'b>(mut scope: ReadScope<'b>, version: i64) -> ReadScope<'b> {
        scope.version = Some(version);
        scope
    }
    fn usr<'b>(mut scope: ReadScope<'b>, user: &'b str) -> ReadScope<'b> {
        scope.user_id = Some(user);
        scope
    }
    fn res<'b>(mut scope: ReadScope<'b>, resource: &'b str) -> ReadScope<'b> {
        scope.resource_id = Some(resource);
        scope
    }
    vec![
        Case { kind: plans::RD_SCENARIOS, scope: s(Some("scenario"), "company", Some("branch")), live: vec![t("company"), t("branch"), t("branch")] },
        Case { kind: plans::RD_RECOMMENDATIONS, scope: s(Some("scenario"), "company", Some("branch")), live: vec![t("company"), t("branch"), t("branch")] },
        Case { kind: plans::RD_RESOURCES, scope: s(None, "company", Some("branch")), live: vec![t("company"), t("branch"), t("branch")] },
        Case { kind: plans::RD_CALENDAR, scope: s(None, "company", Some("branch")), live: vec![t("company"), t("branch"), t("branch")] },
        Case { kind: plans::RD_GUARD_ROUTING_RESOURCE, scope: s(None, "company", Some("branch")), live: vec![t("resource"), t("company"), t("branch"), t("branch")] },
        Case { kind: plans::RD_GUARD_COMPARISON, scope: s(Some("scenario"), "company", Some("branch")), live: vec![t("scenario"), t("company"), t("branch"), t("spec"), t("3")] },
        Case { kind: plans::RD_GUARD_UNRELEASED_SCENARIO, scope: s(Some("scenario"), "company", Some("branch")), live: vec![t("scenario"), t("company"), t("3")] },
        Case { kind: plans::RD_GUARD_INDEPENDENT_RECOMMENDATION, scope: usr(ver(s(Some("recommendation"), "company", Some("branch")), 2), "other"), live: vec![t("recommendation"), t("2"), t("other")] },
        Case { kind: plans::RD_GUARD_CAPACITY_RESERVATION, scope: s(None, "company", Some("branch")), live: vec![t("resource"), t("2026-11-24"), t("30"), t("480")] },
        Case { kind: plans::RD_GUARD_RESOURCE_VERSION, scope: ver(s(None, "company", Some("branch")), 5), live: vec![t("resource"), t("company"), t("branch"), t("5")] },
        Case { kind: plans::RD_GUARD_NO_ACTIVE_ALLOCATION, scope: res(s(None, "company", Some("branch")), "resource-b"), live: vec![t("resource-b")] },
        Case { kind: plans::RD_GUARD_ACTIVE_RESOURCE_VERSION, scope: ver(s(None, "company", Some("branch")), 5), live: vec![t("resource"), t("company"), t("5"), t("branch"), t("branch")] },
        Case { kind: plans::RD_GUARD_CALENDAR_VERSION, scope: ver(s(None, "company", Some("branch")), 2), live: vec![t("resource"), t("2026-11-24"), t("2")] },
        Case { kind: plans::RD_GUARD_RELEASED_CAPACITY, scope: s(None, "company", Some("branch")), live: vec![t("resource"), t("2026-11-24"), t("480")] },
        Case { kind: plans::RD_GUARD_ALLOCATED_RESOURCE_VERSION, scope: ver(s(None, "company", Some("branch")), 5), live: vec![t("resource"), t("company"), t("5")] },
        Case { kind: plans::RD_GUARD_ALLOCATED_CALENDAR_VERSION, scope: ver(s(None, "company", Some("branch")), 2), live: vec![t("resource"), t("2026-11-24"), t("2")] },
    ]
}

/// Every tail plan. The purchase-source relations (assignments, package
/// grants/history, specification lines/orders and the IAM active/role stub
/// functions) model the package and enforced executive-metric sources; the
/// single assignment row matches the planner assignment/user/role binds,
/// while the department position binds its own distinct fact.
fn tail_cases<'a>() -> Vec<Case<'a>> {
    let t = |value: &str| Some(value.to_owned());
    let scope = |record| ReadScope {
        record_id: record,
        company_id: Some("company"),
        branch_id: Some("branch"),
        specification_id: Some("spec"),
        resource_id: Some("resource"),
        work_date: Some("2026-11-24"),
        from: Some("2026-01-01"),
        to: Some("2026-12-31"),
        version: Some(3),
        user_id: Some("planner"),
        minutes: Some(30),
        available_minutes: Some(480),
        department_id: Some("dept-fixture"),
        assignment_id: Some("planner"),
        role: Some("planner"),
        full: Some(true),
        now: Some("400"),
    };
    let mut cases = vec![
        Case { kind: plans::RD_ATTACHMENT_SCENARIO_DESCRIPTOR, scope: scope(Some("scenario")), live: vec![t("scenario"), t("company")] },
        Case { kind: plans::RD_ATTACHMENT_SCENARIO_OPERATIONAL, scope: scope(Some("scenario")), live: vec![t("scenario"), t("company")] },
        Case { kind: plans::RD_GUARD_ATTACHMENT_SCENARIO_VERSION, scope: scope(Some("scenario")), live: vec![t("scenario"), t("company"), t("3")] },
        Case { kind: plans::RD_CAPACITY_OPERATIONS, scope: scope(None), live: vec![t("spec"), t("company")] },
        Case { kind: plans::RD_CAPACITY_CALENDAR, scope: scope(None), live: vec![t("resource"), t("2026-11-24")] },
        Case { kind: plans::RD_CAPACITY_ALLOCATED_MINUTES, scope: scope(None), live: vec![t("resource"), t("2026-11-24")] },
        // Full-obligation selector: the scope's non-zero minutes bind `true`.
        Case { kind: plans::RD_PACKAGE_OBLIGATIONS, scope: scope(None), live: vec![t("company"), t("true")] },
    ];
    for kind in [
        plans::RD_EXEC_METRIC_SHORTAGE_OPEN_MONTH,
        plans::RD_EXEC_METRIC_SHORTAGE_OPEN_STATUS,
        plans::RD_EXEC_METRIC_SHORTAGE_OPEN_BRANCH,
        plans::RD_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_OPEN_MONTH,
        plans::RD_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_OPEN_STATUS,
        plans::RD_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_OPEN_BRANCH,
        plans::RD_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_OPEN_MONTH,
        plans::RD_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_OPEN_STATUS,
        plans::RD_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_OPEN_BRANCH,
    ] {
        cases.push(Case {
            kind,
            scope: scope(None),
            live: vec![t("company"), t("branch"), t("branch"), t("2026-01-01"), t("2026-12-31")],
        });
    }
    for kind in [
        plans::RD_EXEC_METRIC_SHORTAGE_ENFORCED_MONTH,
        plans::RD_EXEC_METRIC_SHORTAGE_ENFORCED_STATUS,
        plans::RD_EXEC_METRIC_SHORTAGE_ENFORCED_BRANCH,
        plans::RD_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_ENFORCED_MONTH,
        plans::RD_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_ENFORCED_STATUS,
        plans::RD_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_ENFORCED_BRANCH,
        plans::RD_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_ENFORCED_MONTH,
        plans::RD_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_ENFORCED_STATUS,
        plans::RD_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_ENFORCED_BRANCH,
    ] {
        cases.push(Case {
            kind,
            scope: scope(None),
            // The department position binds its own fact; the fixture's
            // holding assignment admits it regardless of department.
            live: vec![
                t("dept-fixture"), t("planner"), t("planner"), t("planner"), t("company"), t("branch"),
                t("branch"), t("2026-01-01"), t("2026-12-31"),
            ],
        });
    }
    // Bindless snapshot source fragments embedded by callers as subqueries:
    // they bind nothing and run against the full fixture relation.
    for kind in [
        plans::RD_ATTACHMENT_SCENARIO_SOURCE,
        plans::RD_ATTACHMENT_RECOMMENDATION_SOURCE,
        plans::RD_PURCHASE_SCENARIO_SOURCE,
        plans::RD_PURCHASE_RECOMMENDATION_SOURCE,
        plans::RD_PURCHASE_RESOURCE_SOURCE,
    ] {
        cases.push(Case {
            kind,
            scope: scope(None),
            live: Vec::new(),
        });
    }
    cases
}

#[tokio::test]
async fn retained_typescript_reads_match_native_plans_on_one_transaction() {
    if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
        eprintln!("skipping Planning read-source parity: ERPX_TEST_ADMIN_URL absent");
        return;
    }
    // Compile-time authority binding: the W304 successors are present.
    assert!(TS_COMMANDS.contains("productionCommandSources"));
    assert!(TS_RESOURCES.contains("resources.guard-allocated-resource-version"));
    assert!(NATIVE_RESOURCES.contains("PgPlanningResources"));

    fixture::with_database(2, |pool| async move {
        sqlx::raw_sql(AssertSqlSafe(DDL.to_owned()))
            .execute(pool.raw())
            .await
            .unwrap();
        let mut conn = pool.raw().acquire().await.unwrap();
        let mut tx = conn.begin().await.unwrap();

        // An uncommitted write on this unit must be visible to both sides.
        sqlx::query("INSERT INTO planning_resource_allocations VALUES ('allocation-live','scenario','resource','2026-11-24',15,'planner',100,NULL)")
            .execute(&mut *tx)
            .await
            .unwrap();

        let all = cases();
        assert_eq!(all.len(), plans::PLANS.len(), "every registered plan is exercised");
        assert!(
            all.iter().all(|case| plans::kinds().any(|kind| kind == case.kind)),
            "cases must be registered plan kinds"
        );
        let mut case_kinds: Vec<&str> = all.iter().map(|case| case.kind).collect();
        case_kinds.sort_unstable();
        case_kinds.dedup();
        assert_eq!(case_kinds.len(), all.len(), "cases are not duplicated");
        let tail = tail_cases();
        assert!(
            tail.iter().all(|case| plans::tail_kinds().any(|kind| kind == case.kind)),
            "tail cases must be registered tail kinds"
        );
        assert!(
            tail.iter().any(|case| case.kind == plans::RD_GUARD_ATTACHMENT_SCENARIO_VERSION),
            "attachment version guard is exercised"
        );
        assert_eq!(tail.len(), plans::TAIL_PLANS.len(), "every tail plan is exercised");
        let mut tail_kinds: Vec<&str> = tail.iter().map(|case| case.kind).collect();
        tail_kinds.sort_unstable();
        tail_kinds.dedup();
        assert_eq!(tail_kinds.len(), tail.len(), "tail cases are not duplicated");
        let mut executed = 0;
        for case in all.into_iter().chain(tail) {
            let plan = plans::plan(case.kind).expect("registered plan");
            let bound = bind(case.kind, &case.scope).expect("bindable plan");
            assert_eq!(bound.binds, case.live, "{}: live call-site bind order", case.kind);

            let live_values: Vec<Value> = plan
                .binds
                .iter()
                .zip(case.live.iter())
                .map(|(field, value)| Value::from_field(*field, value))
                .collect();
            let native_values: Vec<Value> = plan
                .binds
                .iter()
                .zip(bound.binds.iter())
                .map(|(field, value)| Value::from_field(*field, value))
                .collect();

            let live_rows = execute(&mut tx, plan.sql, &live_values).await;
            let native_rows = execute(&mut tx, bound.sql, &native_values).await;
            assert_eq!(live_rows, native_rows, "{}: live and native rows must match", case.kind);
            assert!(!live_rows.is_empty(), "{}: fixture must produce a row", case.kind);
            // Lock the positive paths the parity equality alone cannot show:
            // a false==false guard would still pass the equality above.
            if matches!(
                case.kind,
                plans::RD_GUARD_ROUTING_RESOURCE
                    | plans::RD_GUARD_COMPARISON
                    | plans::RD_GUARD_UNRELEASED_SCENARIO
                    | plans::RD_GUARD_INDEPENDENT_RECOMMENDATION
                    | plans::RD_GUARD_CAPACITY_RESERVATION
                    | plans::RD_GUARD_RESOURCE_VERSION
                    | plans::RD_GUARD_NO_ACTIVE_ALLOCATION
                    | plans::RD_GUARD_ACTIVE_RESOURCE_VERSION
                    | plans::RD_GUARD_CALENDAR_VERSION
                    | plans::RD_GUARD_RELEASED_CAPACITY
                    | plans::RD_GUARD_ALLOCATED_RESOURCE_VERSION
                    | plans::RD_GUARD_ALLOCATED_CALENDAR_VERSION
                    | plans::RD_GUARD_ATTACHMENT_SCENARIO_VERSION
            ) {
                assert_eq!(live_rows, vec![vec![Some("true".to_owned())]], "{}: guard holds on the fixture", case.kind);
            }
            if case.kind == plans::RD_CAPACITY_ALLOCATED_MINUTES {
                assert_eq!(live_rows, vec![vec![Some("45".to_owned())]], "allocated minutes sum the fixture allocation plus the uncommitted live insert");
            }
            executed += 1;
        }
        assert_eq!(executed, plans::PLANS.len() + plans::TAIL_PLANS.len(), "every registered read plan executed");
        assert_eq!(
            plans::PLANS.len() + plans::TAIL_PLANS.len() + plans::WRITE_PLANS.len(),
            47,
            "16 caller-unit + 30 tail + 1 write kinds"
        );

        // The unscoped-branch form binds SQL NULL in both positions and keeps
        // the retained `(?::text IS NULL OR ...)` predicate intact.
        let scope = ReadScope {
            company_id: Some("company"),
            ..ReadScope::default()
        };
        let unscoped = bind(plans::RD_SCENARIOS, &scope).unwrap();
        assert_eq!(unscoped.binds, vec![Some("company".to_owned()), None, None]);
        assert!(unscoped.sql.contains("(?::text IS NULL OR p.branch_id=?)"));
        let plan = plans::plan(plans::RD_SCENARIOS).unwrap();
        let values: Vec<Value> = plan
            .binds
            .iter()
            .zip(unscoped.binds.iter())
            .map(|(field, value)| Value::from_field(*field, value))
            .collect();
        let rows = execute(&mut tx, plan.sql, &values).await;
        assert_eq!(rows.len(), 2, "unscoped company sees both branch scenarios");

        // The final registered kind is the attachment version step: a write,
        // so it runs after the read loop, still on this transaction. Bound
        // with its caller clock it steps the fixture scenario 3 -> 4.
        let step_plan = plans::plan(plans::WR_ATTACHMENT_SCENARIO_VERSION_STEP).unwrap();
        let step_scope = ReadScope {
            record_id: Some("scenario"),
            company_id: Some("company"),
            version: Some(3),
            now: Some("400"),
            ..ReadScope::default()
        };
        let step = bind(step_plan.kind, &step_scope).unwrap();
        assert_eq!(
            step.binds,
            vec![
                Some("400".to_owned()),
                Some("scenario".to_owned()),
                Some("company".to_owned()),
                Some("3".to_owned())
            ]
        );
        let step_values: Vec<Value> = step_plan
            .binds
            .iter()
            .zip(step.binds.iter())
            .map(|(field, value)| Value::from_field(*field, value))
            .collect();
        execute(&mut tx, step.sql, &step_values).await;
        let stepped = sqlx::query("SELECT version,updated_at FROM planning_scenarios WHERE id='scenario'")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(
            (stepped.get::<i64, _>(0), stepped.get::<i64, _>(1)),
            (4, 400),
            "version step bumps the version and stamps the caller clock"
        );
    })
    .await;
}

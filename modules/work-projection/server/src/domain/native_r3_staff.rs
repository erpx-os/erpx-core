//! Pure parity for the native staff route (R3, lane r15w35).
//!
//! Mirrors the retained staff handler chain exactly where this lane owns
//! it: the wrapper precedence in
//! `products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/staff/[[...path]]/route.ts`
//! (POST `staff/...` settings writes intercept before the retained
//! dispatch), the settings zod schemas
//! (`modules/operations/server/src/domain/staff-settings.ts`), the
//! `staffPeople` binds and `activeStaff` gate
//! (`modules/operations/server/src/application/staff-policy.ts`), and
//! the adapter's `canonicalDestinationLinks({data})` envelope. SQL,
//! authority and HTTP live in `adapters::native_r3_staff`; the retained
//! dispatch itself stays in the foreign WIP `adapters::staff_api`.

use crate::domain::destination_links::canonical_destination_links;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

/// TS `activeStaff` gate (`application/staff-policy.ts`): exactly one
/// active engagement may resolve, else the retained 409s.
pub fn active_staff_gate(row_count: usize) -> Result<(), BusinessError> {
    match row_count {
        1 => Ok(()),
        0 => Err(BusinessError::new(
            FailureKind::Conflict,
            "STAFF_LINK_REQUIRED",
            "An active employee or contractor engagement and account are required in this company.",
        )),
        _ => Err(BusinessError::new(
            FailureKind::Conflict,
            "STAFF_LINK_REQUIRED",
            "Multiple active engagements need correction before this action.",
        )),
    }
}

/// `canonicalDestinationLinks` parity for one dispatch result. The TS
/// adapter decorates the whole `{data}` envelope; `"data"` is not a
/// destination key, so decorating the payload here produces the same
/// wire bytes once the router wraps it in `{data}`.
pub fn canonical_staff_data(data: Value) -> Value {
    let mut value = data;
    canonical_destination_links(&mut value);
    value
}

/// TS `staffPeople` binds (`application/staff-policy.ts`):
/// `[company, now, now, dept, dept, level, level, level]`, filters as
/// SQL nulls when absent (the unfiltered Pg port binds the same shape).
pub fn staff_people_binds(
    company_id: &str,
    now: i64,
    department_id: Option<&str>,
    level_id: Option<&str>,
) -> Vec<Value> {
    let text = |value: Option<&str>| match value {
        Some(value) => Value::String(value.to_owned()),
        None => Value::Null,
    };
    vec![
        Value::String(company_id.to_owned()),
        serde_json::json!(now),
        serde_json::json!(now),
        text(department_id),
        text(department_id),
        text(level_id),
        text(level_id),
        text(level_id),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Map, json};

    pub fn validation(message: &'static str) -> BusinessError {
        BusinessError::invalid("VALIDATION_FAILED", message)
    }

    /// Gateway rewrite pin forwarding the public settings-write shapes to
    /// the mounted operations router (`native_staff_settings_http`):
    /// `/staff/staff/levels` becomes `/staff-settings/levels`, and so on.
    pub const STAFF_SETTINGS_REWRITE: &str = "/staff/staff/=/staff-settings/";

    /// One settings write intercepted by the retained `route.ts` wrapper.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum SettingsWrite {
        LevelCreate,
        LevelUpdate { id: String },
        LevelAssign { id: String },
        DepartmentHead { id: String },
    }

    impl SettingsWrite {
        /// Native operations command name (`route.ts` literals).
        pub fn operation(&self) -> &'static str {
            match self {
                Self::LevelCreate => "staff.level.create",
                Self::LevelUpdate { .. } => "staff.level.update",
                Self::LevelAssign { .. } => "staff.level.assign",
                Self::DepartmentHead { .. } => "staff.department.head",
            }
        }

        pub fn id(&self) -> Option<&str> {
            match self {
                Self::LevelCreate => None,
                Self::LevelUpdate { id }
                | Self::LevelAssign { id }
                | Self::DepartmentHead { id } => Some(id),
            }
        }

        /// Holding-relative native path on the operations router.
        pub fn native_path(&self) -> String {
            match self {
                Self::LevelCreate => "staff-settings/levels".to_owned(),
                Self::LevelUpdate { id } => format!("staff-settings/levels/{id}"),
                Self::LevelAssign { id } => format!("staff-settings/engagements/{id}/level"),
                Self::DepartmentHead { id } => format!("staff-settings/departments/{id}/head"),
            }
        }
    }

    /// Mirror of the `route.ts` POST intercept, in order. `path` is the
    /// segment list after `/staff/`; the wrapper only fires when
    /// `path[0] == "staff"` and otherwise falls through to the dispatch.
    pub fn classify_settings_write(path: &[String]) -> Option<SettingsWrite> {
        let segment = |index: usize| path.get(index).map(String::as_str);
        if segment(0) != Some("staff") {
            return None;
        }
        if segment(1) == Some("levels") && (2..=3).contains(&path.len()) {
            // TS: `p[2] ? "staff.level.update" : "staff.level.create"` — an
            // absent or empty third segment is a create.
            return Some(match segment(2).filter(|id| !id.is_empty()) {
                Some(id) => SettingsWrite::LevelUpdate { id: id.to_owned() },
                None => SettingsWrite::LevelCreate,
            });
        }
        if segment(1) == Some("engagements")
            && segment(3) == Some("level")
            && path.len() == 4
            && segment(2).is_some_and(|id| !id.is_empty())
        {
            return Some(SettingsWrite::LevelAssign {
                id: segment(2).unwrap().to_owned(),
            });
        }
        if segment(1) == Some("departments")
            && segment(3) == Some("head")
            && path.len() == 4
            && segment(2).is_some_and(|id| !id.is_empty())
        {
            return Some(SettingsWrite::DepartmentHead {
                id: segment(2).unwrap().to_owned(),
            });
        }
        None
    }

    // ---------------------------------------------------------------------------
    // settings body schemas (zod mirrors; unknown keys are stripped)
    // ---------------------------------------------------------------------------

    fn body_object(body: &Value) -> Result<&Map<String, Value>, BusinessError> {
        body.as_object()
            .ok_or_else(|| validation("Settings input must be an object."))
    }

    fn trimmed(
        body: &Map<String, Value>,
        field: &'static str,
        min: usize,
        max: usize,
        message: &'static str,
    ) -> Result<String, BusinessError> {
        let raw = body
            .get(field)
            .and_then(Value::as_str)
            .ok_or_else(|| validation(message))?;
        let value = raw.trim().to_owned();
        if !(min..=max).contains(&value.chars().count()) {
            return Err(validation(message));
        }
        Ok(value)
    }

    fn int_field(
        body: &Map<String, Value>,
        field: &'static str,
        min: i64,
        max: i64,
        message: &'static str,
    ) -> Result<i64, BusinessError> {
        let raw = body.get(field).ok_or_else(|| validation(message))?;
        // zod `.int()` accepts integral floats (`1.0`); `as_i64` alone would
        // reject them. Non-integral or out-of-range values stay invalid.
        let value = raw.as_i64().or_else(|| {
            let float = raw.as_f64()?;
            (float.is_finite() && float.fract() == 0.0 && float.abs() <= 9_007_199_254_740_991.0)
                .then(|| float as i64)
        });
        value
            .filter(|value| (min..=max).contains(value))
            .ok_or_else(|| validation(message))
    }

    fn non_empty(
        body: &Map<String, Value>,
        field: &'static str,
        message: &'static str,
    ) -> Result<String, BusinessError> {
        body.get(field)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| validation(message))
    }

    /// Parsed `levelSchema`: code trimmed, 1..=30 chars of
    /// `[A-Za-z0-9_-]`, uppercased; `active`/`expectedVersion` default.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct LevelInput {
        pub code: String,
        pub name: String,
        pub rank: i64,
        pub level_number: Option<i64>,
        pub active: bool,
        pub expected_version: i64,
    }

    impl LevelInput {
        pub fn wire(&self) -> Value {
            let mut wire = serde_json::json!({
                "code": self.code,
                "name": self.name,
                "rank": self.rank,
                "active": self.active,
                "expectedVersion": self.expected_version,
            });
            if let Some(level_number) = self.level_number {
                wire["levelNumber"] = serde_json::json!(level_number);
            }
            wire
        }
    }

    pub fn parse_level(body: &Value) -> Result<LevelInput, BusinessError> {
        let body = body_object(body)?;
        let code = trimmed(
            body,
            "code",
            1,
            30,
            "code must be 1 to 30 characters of letters, digits, '_' or '-'.",
        )?;
        if !code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        {
            return Err(validation(
                "code must be 1 to 30 characters of letters, digits, '_' or '-'.",
            ));
        }
        let name = trimmed(body, "name", 1, 100, "name must be 1 to 100 characters.")?;
        let rank = int_field(
            body,
            "rank",
            -10000,
            10000,
            "rank must be an integer between -10000 and 10000.",
        )?;
        // zod `.optional()` omits only an absent key; explicit `null` fails.
        let level_number = match body.get("levelNumber") {
            None => None,
            Some(_) => Some(int_field(
                body,
                "levelNumber",
                1,
                6,
                "levelNumber must be an integer between 1 and 6.",
            )?),
        };
        let active = match body.get("active") {
            None => true,
            Some(Value::Bool(value)) => *value,
            Some(_) => return Err(validation("active must be a boolean.")),
        };
        let expected_version = match body.get("expectedVersion") {
            None => 0,
            Some(_) => int_field(
                body,
                "expectedVersion",
                0,
                i64::MAX,
                "expectedVersion must be a non-negative integer.",
            )?,
        };
        Ok(LevelInput {
            code: code.to_ascii_uppercase(),
            name,
            rank,
            level_number,
            active,
            expected_version,
        })
    }

    /// Parsed `levelAssignmentSchema` (reason trimmed to 3..=1000).
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct LevelAssignment {
        pub level_id: String,
        pub expected_version: i64,
        pub reason: String,
    }

    impl LevelAssignment {
        pub fn wire(&self) -> Value {
            serde_json::json!({
                "levelId": self.level_id,
                "expectedVersion": self.expected_version,
                "reason": self.reason,
            })
        }
    }

    pub fn parse_level_assignment(body: &Value) -> Result<LevelAssignment, BusinessError> {
        let body = body_object(body)?;
        Ok(LevelAssignment {
            level_id: non_empty(body, "levelId", "levelId must be a non-empty string.")?,
            expected_version: int_field(
                body,
                "expectedVersion",
                1,
                i64::MAX,
                "expectedVersion must be a positive integer.",
            )?,
            reason: trimmed(
                body,
                "reason",
                3,
                1000,
                "reason must be between 3 and 1000 characters.",
            )?,
        })
    }

    /// Parsed `headSchema` (reason trimmed to 3..=1000).
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct DepartmentHead {
        pub person_id: String,
        pub expected_version: i64,
        pub reason: String,
    }

    impl DepartmentHead {
        pub fn wire(&self) -> Value {
            serde_json::json!({
                "personId": self.person_id,
                "expectedVersion": self.expected_version,
                "reason": self.reason,
            })
        }
    }

    pub fn parse_head(body: &Value) -> Result<DepartmentHead, BusinessError> {
        let body = body_object(body)?;
        Ok(DepartmentHead {
            person_id: non_empty(body, "personId", "personId must be a non-empty string.")?,
            expected_version: int_field(
                body,
                "expectedVersion",
                0,
                i64::MAX,
                "expectedVersion must be a non-negative integer.",
            )?,
            reason: trimmed(
                body,
                "reason",
                3,
                1000,
                "reason must be between 3 and 1000 characters.",
            )?,
        })
    }

    /// Validate one intercepted write body with its own schema and return
    /// the normalized wire body the native command re-parses.
    pub fn validate_settings_write(
        write: &SettingsWrite,
        body: &Value,
    ) -> Result<Value, BusinessError> {
        Ok(match write {
            SettingsWrite::LevelCreate | SettingsWrite::LevelUpdate { .. } => {
                parse_level(body)?.wire()
            }
            SettingsWrite::LevelAssign { .. } => parse_level_assignment(body)?.wire(),
            SettingsWrite::DepartmentHead { .. } => parse_head(body)?.wire(),
        })
    }

    fn segments(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|part| (*part).to_owned()).collect()
    }

    #[test]
    fn settings_write_precedence_mirrors_route_wrapper() {
        assert_eq!(
            classify_settings_write(&segments(&["staff", "levels"])),
            Some(SettingsWrite::LevelCreate)
        );
        assert_eq!(
            classify_settings_write(&segments(&["staff", "levels", "lvl-1"])),
            Some(SettingsWrite::LevelUpdate { id: "lvl-1".into() })
        );
        assert_eq!(
            classify_settings_write(&segments(&["staff", "engagements", "e1", "level"])),
            Some(SettingsWrite::LevelAssign { id: "e1".into() })
        );
        assert_eq!(
            classify_settings_write(&segments(&["staff", "departments", "d1", "head"])),
            Some(SettingsWrite::DepartmentHead { id: "d1".into() })
        );
        // Fall-through shapes stay with the retained dispatch (404).
        for path in [
            segments(&[]),
            segments(&["levels"]),
            segments(&["staff"]),
            segments(&["staff", "levels", "a", "b"]),
            segments(&["staff", "engagements", "e1"]),
            segments(&["staff", "engagements", "e1", "level", "x"]),
            segments(&["staff", "departments", "d1", "level"]),
            segments(&["notifications", "n1", "read"]),
        ] {
            assert_eq!(classify_settings_write(&path), None, "{path:?}");
        }
    }

    #[test]
    fn settings_write_operations_and_native_paths_match_operations_router() {
        let cases = [
            (
                SettingsWrite::LevelCreate,
                "staff.level.create",
                "staff-settings/levels",
            ),
            (
                SettingsWrite::LevelUpdate { id: "l1".into() },
                "staff.level.update",
                "staff-settings/levels/l1",
            ),
            (
                SettingsWrite::LevelAssign { id: "e1".into() },
                "staff.level.assign",
                "staff-settings/engagements/e1/level",
            ),
            (
                SettingsWrite::DepartmentHead { id: "d1".into() },
                "staff.department.head",
                "staff-settings/departments/d1/head",
            ),
        ];
        for (write, operation, path) in cases {
            assert_eq!(write.operation(), operation);
            assert_eq!(write.native_path(), path);
        }
        assert_eq!(STAFF_SETTINGS_REWRITE, "/staff/staff/=/staff-settings/");
    }

    #[test]
    fn level_schema_trims_uppercases_and_defaults() {
        let parsed = parse_level(&json!({
            "code": "  lvl-2 ", "name": "  Senior ", "rank": 5, "extra": true
        }))
        .unwrap();
        assert_eq!(parsed.code, "LVL-2");
        assert_eq!(parsed.name, "Senior");
        assert_eq!(parsed.level_number, None);
        assert!(parsed.active);
        assert_eq!(parsed.expected_version, 0);
        assert_eq!(parsed.wire()["code"], json!("LVL-2"));
        assert!(parsed.wire().get("levelNumber").is_none());

        let with_number = parse_level(&json!({
            "code": "L3", "name": "Lead", "rank": 1, "levelNumber": 3,
            "active": false, "expectedVersion": 2
        }))
        .unwrap();
        assert_eq!(with_number.wire()["levelNumber"], json!(3));
        assert_eq!(with_number.wire()["active"], json!(false));

        // zod `.int()` accepts integral floats; `.optional()` rejects null.
        let floats = parse_level(&json!({
            "code": "L4", "name": "Float", "rank": 1.0, "levelNumber": 2.0,
            "expectedVersion": 0.0
        }))
        .unwrap();
        assert_eq!(floats.rank, 1);
        assert_eq!(floats.level_number, Some(2));
        assert_eq!(
            parse_level(&json!({
                "code": "L4", "name": "Float", "rank": 1, "levelNumber": null
            }))
            .unwrap_err()
            .code,
            "VALIDATION_FAILED"
        );
    }

    #[test]
    fn level_schema_rejects_bad_code_rank_and_level_number() {
        for body in [
            json!({"code": "bad code!", "name": "X", "rank": 1}),
            json!({"code": "", "name": "X", "rank": 1}),
            json!({"code": "L1", "name": "X", "rank": 10001}),
            json!({"code": "L1", "name": "X", "rank": 1.5}),
            json!({"code": "L1", "name": "X", "rank": 1, "levelNumber": 7}),
            json!({"code": "L1", "name": " ", "rank": 1}),
            json!([]),
        ] {
            let error = parse_level(&body).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED", "{body}");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
    }

    #[test]
    fn assignment_and_head_schemas_trim_reason_and_bound_version() {
        let assignment = parse_level_assignment(
            &json!({"levelId": "l1", "expectedVersion": 2, "reason": "  why  "}),
        )
        .unwrap();
        assert_eq!(assignment.reason, "why");
        let head = parse_head(&json!({"personId": "p1", "expectedVersion": 0, "reason": "cover"}))
            .unwrap();
        assert_eq!(head.expected_version, 0);

        for body in [
            json!({"levelId": "", "expectedVersion": 1, "reason": "why"}),
            json!({"levelId": "l1", "expectedVersion": 0, "reason": "why"}),
            json!({"levelId": "l1", "expectedVersion": 1, "reason": "  ab "}),
        ] {
            assert_eq!(
                parse_level_assignment(&body).unwrap_err().code,
                "VALIDATION_FAILED",
                "{body}"
            );
        }
        assert_eq!(
            parse_head(&json!({"personId": "p1", "expectedVersion": -1, "reason": "why"}))
                .unwrap_err()
                .code,
            "VALIDATION_FAILED"
        );

        let write = SettingsWrite::LevelAssign { id: "e1".into() };
        assert_eq!(
            validate_settings_write(
                &write,
                &json!({"levelId": "l1", "expectedVersion": 1, "reason": "why"})
            )
            .unwrap()["levelId"],
            json!("l1")
        );
    }

    #[test]
    fn people_binds_match_ts_order_with_null_filters() {
        assert_eq!(
            staff_people_binds("c1", 42, Some("d1"), None),
            vec![
                json!("c1"),
                json!(42),
                json!(42),
                json!("d1"),
                json!("d1"),
                Value::Null,
                Value::Null,
                Value::Null,
            ]
        );
        assert_eq!(
            staff_people_binds("c1", 1, None, Some("l9"))[5],
            json!("l9")
        );
    }

    #[test]
    fn active_staff_gate_keeps_retained_409_wording() {
        assert!(active_staff_gate(1).is_ok());
        let none = active_staff_gate(0).unwrap_err();
        assert_eq!(none.code, "STAFF_LINK_REQUIRED");
        assert_eq!(
            none.message,
            "An active employee or contractor engagement and account are required in this company."
        );
        let many = active_staff_gate(2).unwrap_err();
        assert_eq!(
            many.message,
            "Multiple active engagements need correction before this action."
        );
        assert_eq!(many.kind, FailureKind::Conflict);
    }

    #[test]
    fn canonical_staff_data_matches_envelope_decoration() {
        let data =
            json!({"href": "/work?view=waiting", "items": [{"primaryHref": "/inbox/messages"}]});
        let decorated = canonical_staff_data(data.clone());
        assert_eq!(decorated["href"], json!("/work/waiting"));
        let envelope = crate::domain::destination_links::canonical_envelope(data);
        assert_eq!(decorated, envelope["data"]);
    }
}

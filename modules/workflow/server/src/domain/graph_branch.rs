use super::graph_condition::{
    ConditionFieldPolicy, ConditionLimits, ConditionRecord, GraphCondition, GraphConditionError,
    evaluate_condition,
};
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_BYTES: usize = 512 * 1024;
pub const MAX_BRANCHES: usize = 512;
pub const MAX_ID_CHARS: usize = 128;

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_BRANCH_INVALID",
        "Provide branches with unique ids and targets, guarded priorities, and exactly one fallback.",
    )
}

fn unsupported() -> BusinessError {
    BusinessError::invalid(
        "GRAPH_VERSION_UNSUPPORTED",
        "Provide a supported graph schema version.",
    )
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID_CHARS
        && !value.chars().any(|c| c.is_control() || c.is_whitespace())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BranchError {
    Invalid,
    GuardDenied {
        branch: String,
        source: GraphConditionError,
    },
    Tie {
        priority: i32,
        branches: Vec<String>,
    },
    NoMatch,
}

impl BranchError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Invalid => "GRAPH_BRANCH_INVALID",
            Self::GuardDenied { .. } => "GRAPH_BRANCH_GUARD_DENIED",
            Self::Tie { .. } => "GRAPH_BRANCH_TIE",
            Self::NoMatch => "GRAPH_BRANCH_NO_MATCH",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Branch {
    id: String,
    target: String,
    priority: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    guard: Option<GraphCondition>,
    fallback: bool,
}

impl Branch {
    pub fn guarded(
        id: &str,
        target: &str,
        priority: i32,
        guard: GraphCondition,
    ) -> Result<Self, BusinessError> {
        Self::build(id, target, priority, Some(guard), false)
    }

    pub fn fallback(id: &str, target: &str, priority: i32) -> Result<Self, BusinessError> {
        Self::build(id, target, priority, None, true)
    }

    fn build(
        id: &str,
        target: &str,
        priority: i32,
        guard: Option<GraphCondition>,
        fallback: bool,
    ) -> Result<Self, BusinessError> {
        if !valid_id(id) || !valid_id(target) {
            return Err(invalid());
        }
        if fallback == guard.is_some() {
            return Err(invalid());
        }
        Ok(Self {
            id: id.to_owned(),
            target: target.to_owned(),
            priority,
            guard,
            fallback,
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn target(&self) -> &str {
        &self.target
    }

    pub fn priority(&self) -> i32 {
        self.priority
    }

    pub fn guard(&self) -> Option<&GraphCondition> {
        self.guard.as_ref()
    }

    pub fn is_fallback(&self) -> bool {
        self.fallback
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    branch: String,
    target: String,
    priority: i32,
    fallback: bool,
}

impl Choice {
    pub fn branch(&self) -> &str {
        &self.branch
    }

    pub fn target(&self) -> &str {
        &self.target
    }

    pub fn priority(&self) -> i32 {
        self.priority
    }

    pub fn is_fallback(&self) -> bool {
        self.fallback
    }
}

fn canonical(branches: &mut [Branch]) {
    branches.sort_by(|left, right| {
        (left.fallback, left.priority, &left.id).cmp(&(right.fallback, right.priority, &right.id))
    });
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", try_from = "RawBranchPlan")]
pub struct BranchPlan {
    version: u32,
    branches: Vec<Branch>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawBranchPlan {
    version: u32,
    branches: Vec<Branch>,
}

impl TryFrom<RawBranchPlan> for BranchPlan {
    type Error = BusinessError;

    fn try_from(raw: RawBranchPlan) -> Result<Self, BusinessError> {
        let mut branches = raw.branches;
        canonical(&mut branches);
        let plan = Self {
            version: raw.version,
            branches,
        };
        plan.validate()?;
        Ok(plan)
    }
}

impl BranchPlan {
    pub fn new(mut branches: Vec<Branch>) -> Result<Self, BusinessError> {
        canonical(&mut branches);
        let plan = Self {
            version: SCHEMA_VERSION,
            branches,
        };
        plan.validate()?;
        Ok(plan)
    }

    pub fn parse(json: &str) -> Result<Self, BusinessError> {
        if json.len() > MAX_BYTES {
            return Err(invalid());
        }
        let raw: RawBranchPlan = serde_json::from_str(json).map_err(|_| invalid())?;
        Self::try_from(raw)
    }

    pub fn encode(&self) -> Result<String, BusinessError> {
        self.validate()?;
        let encoded = serde_json::to_string(self).map_err(|_| invalid())?;
        if encoded.len() > MAX_BYTES {
            return Err(invalid());
        }
        Ok(encoded)
    }

    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn branches(&self) -> &[Branch] {
        &self.branches
    }

    pub fn fallback(&self) -> Option<&Branch> {
        self.branches.iter().find(|branch| branch.fallback)
    }

    fn validate(&self) -> Result<(), BusinessError> {
        if self.version != SCHEMA_VERSION {
            return Err(unsupported());
        }
        if self.branches.len() < 2 || self.branches.len() > MAX_BRANCHES {
            return Err(invalid());
        }
        let mut ids: HashSet<&str> = HashSet::new();
        let mut targets: HashSet<&str> = HashSet::new();
        let mut fallbacks = 0usize;
        let mut guarded = 0usize;
        for branch in &self.branches {
            if !valid_id(&branch.id)
                || !valid_id(&branch.target)
                || !ids.insert(branch.id.as_str())
                || !targets.insert(branch.target.as_str())
            {
                return Err(invalid());
            }
            match (branch.fallback, &branch.guard) {
                (true, None) => fallbacks += 1,
                (false, Some(_)) => guarded += 1,
                _ => return Err(invalid()),
            }
        }
        if fallbacks != 1 || guarded == 0 {
            return Err(invalid());
        }
        Ok(())
    }

    pub fn select(
        &self,
        record: &ConditionRecord,
        policy: &ConditionFieldPolicy,
        limits: &ConditionLimits,
    ) -> Result<Choice, BranchError> {
        self.validate().map_err(|_| BranchError::Invalid)?;
        let mut ordered: Vec<&Branch> = self.branches.iter().collect();
        ordered.sort_by(|left, right| {
            (left.fallback, left.priority, &left.id).cmp(&(
                right.fallback,
                right.priority,
                &right.id,
            ))
        });
        let mut matched: Vec<&Branch> = Vec::new();
        for branch in &ordered {
            if branch.fallback {
                continue;
            }
            let guard = branch.guard.as_ref().ok_or(BranchError::Invalid)?;
            match evaluate_condition(guard, record, policy, limits) {
                Ok(true) => matched.push(branch),
                Ok(false) => {}
                Err(source) => {
                    return Err(BranchError::GuardDenied {
                        branch: branch.id.clone(),
                        source,
                    });
                }
            }
        }
        let Some(winner) = matched.first() else {
            return match self.fallback() {
                Some(branch) => Ok(Choice {
                    branch: branch.id.clone(),
                    target: branch.target.clone(),
                    priority: branch.priority,
                    fallback: true,
                }),
                None => Err(BranchError::NoMatch),
            };
        };
        let tied: Vec<String> = matched
            .iter()
            .filter(|branch| branch.priority == winner.priority)
            .map(|branch| branch.id.clone())
            .collect();
        if tied.len() > 1 {
            return Err(BranchError::Tie {
                priority: winner.priority,
                branches: tied,
            });
        }
        Ok(Choice {
            branch: winner.id.clone(),
            target: winner.target.clone(),
            priority: winner.priority,
            fallback: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::graph_condition::{ComparisonOperator, ConditionValue};
    use super::*;

    fn cmp(field: &str, operator: ComparisonOperator, value: ConditionValue) -> GraphCondition {
        GraphCondition::Comparison {
            field: field.to_string(),
            operator,
            value,
        }
    }

    fn amt_ge(value: i64) -> GraphCondition {
        cmp(
            "amt",
            ComparisonOperator::GreaterThanOrEqual,
            ConditionValue::Integer(value),
        )
    }

    fn record(amount: i64) -> Vec<(String, ConditionValue)> {
        vec![
            ("amt".to_string(), ConditionValue::Integer(amount)),
            ("st".to_string(), ConditionValue::Text("open".to_string())),
        ]
    }

    fn policy() -> ConditionFieldPolicy {
        ConditionFieldPolicy::new(&["amt", "st", "note"]).with_denied(&["secret"])
    }

    fn guarded(id: &str, target: &str, priority: i32, guard: GraphCondition) -> Branch {
        Branch::guarded(id, target, priority, guard).unwrap()
    }

    fn fb(id: &str, target: &str) -> Branch {
        Branch::fallback(id, target, 0).unwrap()
    }

    fn raw(
        id: &str,
        target: &str,
        priority: i32,
        guard: Option<GraphCondition>,
        fallback: bool,
    ) -> Branch {
        Branch {
            id: id.to_string(),
            target: target.to_string(),
            priority,
            guard,
            fallback,
        }
    }

    fn plan(branches: Vec<Branch>) -> BranchPlan {
        BranchPlan::new(branches).unwrap()
    }

    fn select(plan: &BranchPlan, amount: i64) -> Result<Choice, BranchError> {
        plan.select(&record(amount), &policy(), &ConditionLimits::default())
    }

    fn code(result: Result<BranchPlan, BusinessError>) -> &'static str {
        result.unwrap_err().code
    }

    fn standard() -> BranchPlan {
        plan(vec![
            guarded("b-late", "t-late", 20, amt_ge(40)),
            fb("b-fb", "t-fb"),
            guarded("b-early", "t-early", 10, amt_ge(40)),
        ])
    }

    #[test]
    fn lowest_priority_match_wins() {
        let choice = select(&standard(), 42).unwrap();
        assert_eq!(choice.branch(), "b-early");
        assert_eq!(choice.target(), "t-early");
        assert_eq!(choice.priority(), 10);
        assert!(!choice.is_fallback());
    }

    #[test]
    fn fallback_priority_does_not_shadow_match() {
        let choice = select(&standard(), 42).unwrap();
        assert_eq!(choice.branch(), "b-early");
        assert_ne!(choice.branch(), "b-fb");
    }

    #[test]
    fn fallback_when_no_guard_matches() {
        let choice = select(&standard(), 1).unwrap();
        assert_eq!(choice.branch(), "b-fb");
        assert_eq!(choice.target(), "t-fb");
        assert_eq!(choice.priority(), 0);
        assert!(choice.is_fallback());
    }

    #[test]
    fn input_order_does_not_change_choice_or_encoding() {
        let first = standard();
        let second = plan(vec![
            guarded("b-early", "t-early", 10, amt_ge(40)),
            guarded("b-late", "t-late", 20, amt_ge(40)),
            fb("b-fb", "t-fb"),
        ]);
        assert_eq!(first, second);
        assert_eq!(first.encode().unwrap(), second.encode().unwrap());
        assert_eq!(select(&first, 42), select(&second, 42));
        assert_eq!(select(&first, 1), select(&second, 1));
        let ids: Vec<&str> = first.branches().iter().map(|b| b.id()).collect();
        assert_eq!(ids, vec!["b-early", "b-late", "b-fb"]);
        assert_eq!(first.version(), SCHEMA_VERSION);
        assert_eq!(first.fallback().unwrap().id(), "b-fb");
        assert!(first.fallback().unwrap().is_fallback());
        assert_eq!(first.branches()[0].guard(), Some(&amt_ge(40)));
    }

    #[test]
    fn tie_at_winning_priority_fails() {
        let plan = plan(vec![
            guarded("b-b", "t-b", 10, amt_ge(40)),
            fb("b-fb", "t-fb"),
            guarded("b-a", "t-a", 10, amt_ge(40)),
        ]);
        let error = select(&plan, 42).unwrap_err();
        assert_eq!(
            error,
            BranchError::Tie {
                priority: 10,
                branches: vec!["b-a".to_string(), "b-b".to_string()],
            }
        );
        assert_eq!(error.code(), "GRAPH_BRANCH_TIE");
    }

    #[test]
    fn tie_below_winner_does_not_fail() {
        let plan = plan(vec![
            guarded("b-low-a", "t-low-a", 20, amt_ge(40)),
            guarded("b-win", "t-win", 10, amt_ge(40)),
            guarded("b-low-b", "t-low-b", 20, amt_ge(40)),
            fb("b-fb", "t-fb"),
        ]);
        let choice = select(&plan, 42).unwrap();
        assert_eq!(choice.branch(), "b-win");
    }

    #[test]
    fn single_match_in_tied_pair_wins() {
        let plan = plan(vec![
            guarded("b-hit", "t-hit", 10, amt_ge(40)),
            guarded("b-miss", "t-miss", 10, amt_ge(50)),
            fb("b-fb", "t-fb"),
        ]);
        let choice = select(&plan, 42).unwrap();
        assert_eq!(choice.branch(), "b-hit");
        assert!(!choice.is_fallback());
    }

    fn denied_error(branch: &str, field: &str) -> BranchError {
        BranchError::GuardDenied {
            branch: branch.to_string(),
            source: GraphConditionError::FieldDenied(field.to_string()),
        }
    }

    #[test]
    fn denied_guard_fails_closed_despite_match_and_fallback() {
        let denied = cmp(
            "secret",
            ComparisonOperator::Equal,
            ConditionValue::Integer(1),
        );
        let plan = plan(vec![
            guarded("b-denied", "t-denied", 30, denied),
            guarded("b-win", "t-win", 10, amt_ge(40)),
            fb("b-fb", "t-fb"),
        ]);
        let error = select(&plan, 42).unwrap_err();
        assert_eq!(error, denied_error("b-denied", "secret"));
        assert_eq!(error.code(), "GRAPH_BRANCH_GUARD_DENIED");
    }

    #[test]
    fn denied_guard_fails_closed_instead_of_fallback() {
        let denied = cmp(
            "secret",
            ComparisonOperator::Equal,
            ConditionValue::Integer(1),
        );
        let plan = plan(vec![
            guarded("b-denied", "t-denied", 10, denied),
            fb("b-fb", "t-fb"),
        ]);
        assert_eq!(select(&plan, 42), Err(denied_error("b-denied", "secret")));
        assert_eq!(select(&plan, 1), Err(denied_error("b-denied", "secret")));
    }

    #[test]
    fn negated_denied_guard_still_fails_closed() {
        let denied = GraphCondition::Not(Box::new(cmp(
            "secret",
            ComparisonOperator::Equal,
            ConditionValue::Integer(1),
        )));
        let plan = plan(vec![
            guarded("b-denied", "t-denied", 10, denied),
            fb("b-fb", "t-fb"),
        ]);
        assert_eq!(select(&plan, 42), Err(denied_error("b-denied", "secret")));
    }

    #[test]
    fn not_allowed_field_fails_closed() {
        let ghost = cmp(
            "ghost",
            ComparisonOperator::Equal,
            ConditionValue::Integer(1),
        );
        let plan = plan(vec![
            guarded("b-ghost", "t-ghost", 10, ghost),
            fb("b-fb", "t-fb"),
        ]);
        assert_eq!(select(&plan, 42), Err(denied_error("b-ghost", "ghost")));
    }

    #[test]
    fn missing_field_fails_closed() {
        let missing = cmp("note", ComparisonOperator::Equal, ConditionValue::Null);
        let plan = plan(vec![
            guarded("b-missing", "t-missing", 10, missing),
            fb("b-fb", "t-fb"),
        ]);
        assert_eq!(
            select(&plan, 42),
            Err(BranchError::GuardDenied {
                branch: "b-missing".to_string(),
                source: GraphConditionError::FieldMissing("note".to_string()),
            })
        );
    }

    #[test]
    fn type_mismatch_fails_closed() {
        let mismatch = cmp(
            "amt",
            ComparisonOperator::Equal,
            ConditionValue::Text("42".to_string()),
        );
        let plan = plan(vec![
            guarded("b-type", "t-type", 10, mismatch),
            fb("b-fb", "t-fb"),
        ]);
        assert_eq!(
            select(&plan, 42),
            Err(BranchError::GuardDenied {
                branch: "b-type".to_string(),
                source: GraphConditionError::TypeMismatch("amt".to_string()),
            })
        );
    }

    #[test]
    fn branch_constructors_reject_invalid_ids() {
        for id in ["", "has space", "tab\tid"] {
            assert_eq!(
                Branch::guarded(id, "t-1", 10, amt_ge(40)).unwrap_err().code,
                "GRAPH_BRANCH_INVALID",
                "{id:?}"
            );
            assert_eq!(
                Branch::fallback(id, "t-1", 0).unwrap_err().code,
                "GRAPH_BRANCH_INVALID",
                "{id:?}"
            );
            assert_eq!(
                Branch::guarded("b-1", id, 10, amt_ge(40)).unwrap_err().code,
                "GRAPH_BRANCH_INVALID",
                "{id:?}"
            );
        }
        let long = "x".repeat(MAX_ID_CHARS + 1);
        assert_eq!(
            Branch::fallback(&long, "t-1", 0).unwrap_err().code,
            "GRAPH_BRANCH_INVALID"
        );
        let exact = "x".repeat(MAX_ID_CHARS);
        assert!(Branch::fallback(&exact, "t-1", 0).is_ok());
        let branch = raw("b-1", "t-1", -5, Some(amt_ge(1)), false);
        assert_eq!(branch.priority(), -5);
        assert!(!branch.is_fallback());
    }

    #[test]
    fn plan_rejects_missing_or_multiple_fallbacks() {
        let no_fallback = vec![
            guarded("b-1", "t-1", 10, amt_ge(40)),
            guarded("b-2", "t-2", 20, amt_ge(40)),
        ];
        assert_eq!(code(BranchPlan::new(no_fallback)), "GRAPH_BRANCH_INVALID");
        let two_fallbacks = vec![
            guarded("b-1", "t-1", 10, amt_ge(40)),
            fb("b-fb-1", "t-fb-1"),
            fb("b-fb-2", "t-fb-2"),
        ];
        assert_eq!(code(BranchPlan::new(two_fallbacks)), "GRAPH_BRANCH_INVALID");
        assert_eq!(
            code(BranchPlan::new(vec![fb("b-fb", "t-fb")])),
            "GRAPH_BRANCH_INVALID"
        );
        assert_eq!(code(BranchPlan::new(vec![])), "GRAPH_BRANCH_INVALID");
    }

    #[test]
    fn plan_rejects_bad_guard_pairing_and_duplicates() {
        let fallback_with_guard = vec![
            guarded("b-1", "t-1", 10, amt_ge(40)),
            raw("b-fb", "t-fb", 0, Some(amt_ge(1)), true),
        ];
        assert_eq!(
            code(BranchPlan::new(fallback_with_guard)),
            "GRAPH_BRANCH_INVALID"
        );
        let guarded_without_guard = vec![raw("b-1", "t-1", 10, None, false), fb("b-fb", "t-fb")];
        assert_eq!(
            code(BranchPlan::new(guarded_without_guard)),
            "GRAPH_BRANCH_INVALID"
        );
        let duplicate_ids = vec![
            guarded("b-1", "t-1", 10, amt_ge(40)),
            guarded("b-1", "t-2", 20, amt_ge(40)),
            fb("b-fb", "t-fb"),
        ];
        assert_eq!(code(BranchPlan::new(duplicate_ids)), "GRAPH_BRANCH_INVALID");
        let duplicate_targets = vec![
            guarded("b-1", "t-1", 10, amt_ge(40)),
            guarded("b-2", "t-1", 20, amt_ge(40)),
            fb("b-fb", "t-fb"),
        ];
        assert_eq!(
            code(BranchPlan::new(duplicate_targets)),
            "GRAPH_BRANCH_INVALID"
        );
    }

    #[test]
    fn plan_rejects_too_many_branches() {
        let mut branches: Vec<Branch> = (0..MAX_BRANCHES + 1)
            .map(|index| {
                guarded(
                    &format!("b-{index}"),
                    &format!("t-{index}"),
                    i32::try_from(index).unwrap(),
                    amt_ge(40),
                )
            })
            .collect();
        branches.push(fb("b-fb", "t-fb"));
        assert_eq!(code(BranchPlan::new(branches)), "GRAPH_BRANCH_INVALID");
    }

    #[test]
    fn forged_plan_fails_closed() {
        let forged = BranchPlan {
            version: SCHEMA_VERSION,
            branches: vec![
                guarded("b-1", "t-1", 10, amt_ge(40)),
                guarded("b-2", "t-2", 20, amt_ge(40)),
            ],
        };
        assert_eq!(select(&forged, 42), Err(BranchError::Invalid));
        assert_eq!(BranchError::Invalid.code(), "GRAPH_BRANCH_INVALID");
        let mut stale = standard();
        stale.version = SCHEMA_VERSION + 1;
        assert_eq!(
            stale.encode().unwrap_err().code,
            "GRAPH_VERSION_UNSUPPORTED"
        );
        assert_eq!(select(&stale, 42), Err(BranchError::Invalid));
    }

    #[test]
    fn json_round_trip_preserves_selection_across_restart() {
        let plan = standard();
        let encoded = plan.encode().unwrap();
        assert!(encoded.starts_with("{\"version\":1,\"branches\":[{"));
        assert!(encoded.contains("\"fallback\":true"));
        let parsed = BranchPlan::parse(&encoded).unwrap();
        assert_eq!(parsed, plan);
        assert_eq!(parsed.encode().unwrap(), encoded);
        assert_eq!(select(&parsed, 42), select(&plan, 42));
        assert_eq!(select(&parsed, 1), select(&plan, 1));
        assert_eq!(select(&parsed, 42).unwrap().branch(), "b-early");
        assert!(select(&parsed, 1).unwrap().is_fallback());
    }

    #[test]
    fn json_rejects_malformed_unknown_future_and_script_guards() {
        assert_eq!(code(BranchPlan::parse("not json")), "GRAPH_BRANCH_INVALID");
        assert_eq!(code(BranchPlan::parse("{}")), "GRAPH_BRANCH_INVALID");
        assert_eq!(
            code(BranchPlan::parse("{\"version\":1,\"branches\":[]}")),
            "GRAPH_BRANCH_INVALID"
        );
        let encoded = standard().encode().unwrap();
        let future = encoded.replace("\"version\":1", "\"version\":2");
        assert_eq!(
            code(BranchPlan::parse(&future)),
            "GRAPH_VERSION_UNSUPPORTED"
        );
        let extra_branch =
            encoded.replacen("\"branches\":[{", "\"branches\":[{\"surprise\":true,", 1);
        assert_eq!(
            code(BranchPlan::parse(&extra_branch)),
            "GRAPH_BRANCH_INVALID"
        );
        let scripted = encoded.replacen(
            "\"kind\":\"compare\"",
            "\"kind\":\"compare\",\"script\":\"run()\"",
            1,
        );
        assert_eq!(code(BranchPlan::parse(&scripted)), "GRAPH_BRANCH_INVALID");
        let extra_top = encoded.replacen('{', "{\"surprise\":true,", 1);
        assert_eq!(code(BranchPlan::parse(&extra_top)), "GRAPH_BRANCH_INVALID");
    }
}

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_FIELDS: usize = 32;
pub const MAX_FILTERS: usize = 8;
pub const MAX_SORTS: usize = 2;
pub const MAX_IN: usize = 50;
pub const MAX_LIMIT: u32 = 100;
pub const MAX_OFFSET: u32 = 10_000;
pub const MAX_GROUPS: usize = 100;
pub const MIN_CELL: u64 = 5;
pub const MAX_ID_LEN: usize = 200;
pub const MAX_TARGET_LEN: usize = 128;
pub const MAX_FIELD_LEN: usize = 64;
pub const MAX_TEXT_LEN: usize = 500;
pub const MAX_ROLES: usize = 32;
pub const MAX_LABEL_LEN: usize = 120;
pub const MAX_DISCOVERY_FIELDS: usize = 100;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(untagged)]
pub enum ValDto {
    Null,
    Bool(bool),
    Int(i64),
    Text(String),
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum OpDto {
    Eq,
    Gt,
    Ge,
    Lt,
    Le,
    In,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AggKindDto {
    Count,
    Sum,
    Min,
    Max,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct TargetDto {
    pub app: String,
    pub module: String,
    pub record_type: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct FilterDto {
    pub field: String,
    pub op: OpDto,
    pub values: Vec<ValDto>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct SortDto {
    pub field: String,
    pub descending: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct AggDto {
    pub kind: AggKindDto,
    #[serde(default)]
    pub field: Option<String>,
    #[serde(default)]
    pub group_by: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkspaceQueryRequestDto {
    pub target: TargetDto,
    #[serde(default)]
    pub fields: Vec<String>,
    #[serde(default)]
    pub filters: Vec<FilterDto>,
    #[serde(default)]
    pub sorts: Vec<SortDto>,
    #[serde(default = "default_limit")]
    pub limit: u32,
    #[serde(default)]
    pub offset: u32,
    #[serde(default)]
    pub agg: Option<AggDto>,
}

fn default_limit() -> u32 {
    100
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RowDto {
    pub values: BTreeMap<String, ValDto>,
    pub masked: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CellDto {
    pub group: Option<ValDto>,
    pub count: u64,
    pub value: Option<ValDto>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum WorkspaceQueryResponseDto {
    Rows { rows: Vec<RowDto> },
    Cells { cells: Vec<CellDto>, suppressed: bool },
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WorkspaceBindingDiscoveryRequestDto {
    pub target: TargetDto,
    pub workspace_id: String,
    pub menu_id: String,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MenuFieldKindDto {
    Text,
    Number,
    Money,
    Boolean,
    Date,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredFieldDto {
    pub name: String,
    pub label: String,
    pub kind: MenuFieldKindDto,
    pub masked: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceBindingDiscoveryResponseDto {
    pub target: TargetDto,
    pub workspace_id: String,
    pub menu_id: String,
    pub fields: Vec<DiscoveredFieldDto>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_defaults_limit_and_rejects_unknown_fields() {
        let dto: WorkspaceQueryRequestDto = serde_json::from_str(
            r#"{"target":{"app":"a","module":"m","recordType":"r"}}"#,
        )
        .unwrap();
        assert_eq!(dto.limit, 100);
        assert_eq!(dto.offset, 0);
        assert!(dto.fields.is_empty());
        assert!(dto.filters.is_empty());
        assert!(dto.sorts.is_empty());
        assert_eq!(dto.agg, None);
        assert_eq!(dto.target.record_type, "r");
        assert!(serde_json::from_str::<WorkspaceQueryRequestDto>(
            r#"{"target":{"app":"a","module":"m","recordType":"r"},"userId":"u1"}"#
        )
        .is_err());
        assert!(serde_json::from_str::<WorkspaceQueryRequestDto>(
            r#"{"target":{"app":"a","module":"m","recordType":"r","extra":1}}"#
        )
        .is_err());
    }

    #[test]
    fn val_dto_untagged_roundtrip() {
        for (wire, value) in [
            ("null", ValDto::Null),
            ("true", ValDto::Bool(true)),
            ("-3", ValDto::Int(-3)),
            (r#""x""#, ValDto::Text("x".to_owned())),
        ] {
            let parsed: ValDto = serde_json::from_str(wire).unwrap();
            assert_eq!(parsed, value);
            assert_eq!(serde_json::to_string(&parsed).unwrap(), wire);
        }
        assert!(serde_json::from_str::<ValDto>("1.5").is_err());
    }

    #[test]
    fn op_agg_and_kind_wire_names() {
        assert_eq!(serde_json::from_str::<OpDto>(r#""in""#).unwrap(), OpDto::In);
        assert_eq!(serde_json::from_str::<OpDto>(r#""ge""#).unwrap(), OpDto::Ge);
        assert_eq!(
            serde_json::from_str::<AggKindDto>(r#""sum""#).unwrap(),
            AggKindDto::Sum
        );
        assert_eq!(
            serde_json::from_str::<MenuFieldKindDto>(r#""money""#).unwrap(),
            MenuFieldKindDto::Money
        );
        assert_eq!(serde_json::to_string(&OpDto::In).unwrap(), r#""in""#);
        assert_eq!(
            serde_json::to_string(&AggKindDto::Count).unwrap(),
            r#""count""#
        );
    }

    #[test]
    fn response_kind_tag_roundtrip() {
        let rows = WorkspaceQueryResponseDto::Rows {
            rows: vec![RowDto {
                values: BTreeMap::from([("total".to_owned(), ValDto::Int(42))]),
                masked: vec!["secret".to_owned()],
            }],
        };
        let wire = serde_json::to_string(&rows).unwrap();
        assert!(wire.contains(r#""kind":"rows""#));
        assert_eq!(
            serde_json::from_str::<WorkspaceQueryResponseDto>(&wire).unwrap(),
            rows
        );
        let cells = WorkspaceQueryResponseDto::Cells {
            cells: vec![CellDto {
                group: Some(ValDto::Text("open".to_owned())),
                count: 5,
                value: Some(ValDto::Int(3)),
            }],
            suppressed: true,
        };
        let wire = serde_json::to_string(&cells).unwrap();
        assert!(wire.contains(r#""kind":"cells""#));
        assert_eq!(
            serde_json::from_str::<WorkspaceQueryResponseDto>(&wire).unwrap(),
            cells
        );
    }

    #[test]
    fn discovery_request_rejects_unknown_fields() {
        let dto: WorkspaceBindingDiscoveryRequestDto = serde_json::from_str(
            r#"{"target":{"app":"a","module":"m","recordType":"r"},"workspaceId":"w1","menuId":"m1"}"#,
        )
        .unwrap();
        assert_eq!(dto.workspace_id, "w1");
        assert_eq!(dto.menu_id, "m1");
        assert!(serde_json::from_str::<WorkspaceBindingDiscoveryRequestDto>(
            r#"{"target":{"app":"a","module":"m","recordType":"r"},"workspaceId":"w1","menuId":"m1","role":"admin"}"#
        )
        .is_err());
    }
}

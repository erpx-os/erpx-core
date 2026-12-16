//! Field-owned Inbox candidate stream. Visibility is supplied by native Records
//! in the caller's transaction; a cursor is never an authorization snapshot.
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum FieldInboxProjection {
    #[default]
    Inbox,
    StaffList,
    StaffPage,
}
impl FieldInboxProjection {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::StaffList => "staff-list",
            Self::StaffPage => "staff-page",
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FieldInboxCursor {
    pub at: i64,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FieldInboxQuery {
    #[serde(default)]
    pub projection: FieldInboxProjection,
    #[serde(default)]
    pub reverse: bool,
    #[serde(default)]
    pub all: bool,
    pub category: Option<String>,
    #[serde(default)]
    pub search: String,
    pub before: Option<FieldInboxCursor>,
    pub limit: usize,
}
impl FieldInboxQuery {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if (self.reverse && self.projection != FieldInboxProjection::StaffPage)
            || !(1..=101).contains(&self.limit)
            // Retained JS bound: the application trims and slices the search
            // to 100 UTF-16 code units, so astral characters count twice.
            || self.search.encode_utf16().count() > 100
            || self.category.as_deref().is_some_and(|v| {
                !matches!(v, "work" | "calendar" | "mention" | "notice" | "system")
            })
            || self.before.as_ref().is_some_and(|v| {
                v.at.unsigned_abs() > 9_007_199_254_740_991
                    || v.id.is_empty()
                    || v.id.len() > 512
                    || v.key.as_ref().is_some_and(|key| {
                        self.projection != FieldInboxProjection::StaffPage || key.len() > 4096
                    })
            })
        {
            return Err(BusinessError::invalid(
                "INVALID_INBOX_QUERY",
                "Restart the Inbox search.",
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct FieldInboxCandidate {
    pub id: String,
    pub event_id: String,
    pub company_id: String,
    pub user_id: String,
    pub delivered_at: i64,
    pub read_at: Option<i64>,
    pub archived_at: Option<i64>,
    pub source_type: String,
    pub source_id: String,
    pub source_version: i64,
    pub category: String,
    pub preview: String,
}
impl FieldInboxCandidate {
    pub fn cursor(&self) -> FieldInboxCursor {
        FieldInboxCursor {
            at: self.delivered_at,
            id: self.id.clone(),
            key: None,
        }
    }
    pub fn validate(&self) -> Result<(), BusinessError> {
        if self.id.is_empty()
            || self.id.len() > 512
            || self.event_id.len() > 1024
            || self.company_id.len() > 200
            || self.user_id.len() > 200
            || !matches!(
                self.source_type.as_str(),
                "field_service_order"
                    | "operational_exception"
                    | "collaboration_action"
                    | "support_ticket"
                    | "stock_count"
                    | "invoice"
                    | "journal"
            )
            || self.source_id.is_empty()
            || self.source_id.len() > 512
            || !(1..=9_007_199_254_740_991).contains(&self.source_version)
            || self.preview.len() > 65536
            || ![Some(self.delivered_at), self.read_at, self.archived_at]
                .into_iter()
                .flatten()
                .all(|v| (0..=9_007_199_254_740_991).contains(&v))
            || !matches!(
                self.category.as_str(),
                "work" | "calendar" | "mention" | "notice" | "system"
            )
        {
            return Err(BusinessError::invalid(
                "INBOX_SOURCE_INVALID",
                "The Inbox source is unavailable.",
            ));
        }
        Ok(())
    }
}

/// User acknowledgement state only. Delivered event metadata is immutable and
/// the current Records source remains a separate authorization witness.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FieldInboxPatch {
    pub read: Option<bool>,
    pub archived: Option<bool>,
}
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FieldInboxState {
    pub id: String,
    pub read_at: Option<i64>,
    pub archived_at: Option<i64>,
}
impl FieldInboxPatch {
    pub fn plan(
        &self,
        row: &FieldInboxCandidate,
        now: i64,
    ) -> Result<FieldInboxState, BusinessError> {
        if self.read.is_none() && self.archived.is_none() {
            return Err(BusinessError::invalid(
                "INVALID_INBOX_STATE",
                "Choose a read or archive state.",
            ));
        }
        row.validate()?;
        if !(0..=9_007_199_254_740_991).contains(&now) {
            return Err(BusinessError::invalid(
                "INVALID_INBOX_STATE",
                "Use a valid acknowledgement time.",
            ));
        }
        Ok(FieldInboxState {
            id: row.id.clone(),
            read_at: match self.read {
                None => row.read_at,
                Some(true) => Some(row.read_at.unwrap_or(now)),
                Some(false) => None,
            },
            archived_at: match self.archived {
                None => row.archived_at,
                Some(true) => Some(row.archived_at.unwrap_or(now)),
                Some(false) => None,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;

    const MAX_SAFE: i64 = 9_007_199_254_740_991;

    fn query() -> FieldInboxQuery {
        FieldInboxQuery {
            projection: FieldInboxProjection::Inbox,
            reverse: false,
            all: false,
            category: None,
            search: String::new(),
            before: None,
            limit: 100,
        }
    }

    fn candidate() -> FieldInboxCandidate {
        FieldInboxCandidate {
            id: "d-1".into(),
            event_id: "e-1".into(),
            company_id: "co-1".into(),
            user_id: "u-1".into(),
            delivered_at: 1_700_000_000_000,
            read_at: None,
            archived_at: None,
            source_type: "field_service_order".into(),
            source_id: "order-1".into(),
            source_version: 3,
            category: "work".into(),
            preview: "Order updated".into(),
        }
    }

    fn assert_invalid_query(value: &FieldInboxQuery) {
        let error = value.validate().unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "INVALID_INBOX_QUERY");
        assert_eq!(error.message, "Restart the Inbox search.");
    }

    fn assert_invalid_candidate(value: &FieldInboxCandidate) {
        let error = value.validate().unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "INBOX_SOURCE_INVALID");
        assert_eq!(error.message, "The Inbox source is unavailable.");
    }

    #[test]
    fn projection_spellings_and_query_defaults_are_retained() {
        assert_eq!(FieldInboxProjection::Inbox.as_str(), "inbox");
        assert_eq!(FieldInboxProjection::StaffList.as_str(), "staff-list");
        assert_eq!(FieldInboxProjection::StaffPage.as_str(), "staff-page");
        let parsed: FieldInboxQuery =
            serde_json::from_str(r#"{"category":null,"search":"","before":null,"limit":10}"#)
                .unwrap();
        assert_eq!(parsed.projection, FieldInboxProjection::Inbox);
        assert!(!parsed.reverse && !parsed.all);
        assert_eq!(parsed.limit, 10);
        let staff: FieldInboxQuery = serde_json::from_str(
            r#"{"projection":"staff-page","reverse":true,"category":"work","search":"x","before":null,"limit":30}"#,
        )
        .unwrap();
        assert_eq!(staff.projection, FieldInboxProjection::StaffPage);
        assert!(staff.reverse);
    }

    #[test]
    fn query_limit_is_the_native_one_to_101_window() {
        for limit in [1_usize, 100, 101] {
            assert!(FieldInboxQuery { limit, ..query() }.validate().is_ok());
        }
        for limit in [0_usize, 102, usize::MAX] {
            assert_invalid_query(&FieldInboxQuery { limit, ..query() });
        }
    }

    #[test]
    fn query_search_bound_counts_utf16_units_like_the_retained_js_slice() {
        // Retained application: search.trim().slice(0, 100) in UTF-16 units.
        for search in ["a".repeat(100), "é".repeat(100), "😀".repeat(50)] {
            assert!(FieldInboxQuery { search, ..query() }.validate().is_ok());
        }
        // 51 astral characters are 51 scalars but 102 UTF-16 units.
        for search in ["a".repeat(101), "é".repeat(101), "😀".repeat(51)] {
            assert_invalid_query(&FieldInboxQuery { search, ..query() });
        }
        let mixed = format!("{}a", "😀".repeat(50));
        assert_invalid_query(&FieldInboxQuery {
            search: mixed,
            ..query()
        });
    }

    #[test]
    fn query_category_is_the_retained_five() {
        for category in ["work", "calendar", "mention", "notice", "system"] {
            assert!(FieldInboxQuery {
                category: Some(category.into()),
                ..query()
            }
            .validate()
            .is_ok());
        }
        for category in ["", "Work", "bogus"] {
            assert_invalid_query(&FieldInboxQuery {
                category: Some(category.into()),
                ..query()
            });
        }
    }

    #[test]
    fn query_reverse_is_staff_page_only() {
        for projection in [FieldInboxProjection::Inbox, FieldInboxProjection::StaffList] {
            assert_invalid_query(&FieldInboxQuery {
                projection,
                reverse: true,
                ..query()
            });
        }
        assert!(FieldInboxQuery {
            projection: FieldInboxProjection::StaffPage,
            reverse: true,
            ..query()
        }
        .validate()
        .is_ok());
    }

    #[test]
    fn query_cursor_bounds_match_the_native_transport() {
        let with_before = |at: i64, id: String, key: Option<String>| FieldInboxQuery {
            before: Some(FieldInboxCursor { at, id, key }),
            ..query()
        };
        assert!(with_before(MAX_SAFE, "d-1".into(), None).validate().is_ok());
        assert!(with_before(-MAX_SAFE, "d-1".into(), None)
            .validate()
            .is_ok());
        assert!(with_before(MAX_SAFE, "a".repeat(512), None)
            .validate()
            .is_ok());
        // Cursor ids are bounded in UTF-8 bytes, as the retained transport
        // measures them with TextEncoder.
        assert!(with_before(MAX_SAFE, "é".repeat(256), None)
            .validate()
            .is_ok());
        assert_invalid_query(&with_before(MAX_SAFE + 1, "d-1".into(), None));
        assert_invalid_query(&with_before(i64::MIN, "d-1".into(), None));
        assert_invalid_query(&with_before(MAX_SAFE, String::new(), None));
        assert_invalid_query(&with_before(MAX_SAFE, "a".repeat(513), None));
        assert_invalid_query(&with_before(MAX_SAFE, "é".repeat(257), None));
        // The text key exists only on the staff-page projection.
        assert_invalid_query(&with_before(MAX_SAFE, "d-1".into(), Some("k".into())));
        let staff_page = |key: String| FieldInboxQuery {
            projection: FieldInboxProjection::StaffPage,
            before: Some(FieldInboxCursor {
                at: MAX_SAFE,
                id: "d-1".into(),
                key: Some(key),
            }),
            ..query()
        };
        assert!(staff_page("k".into()).validate().is_ok());
        assert!(staff_page("a".repeat(4096)).validate().is_ok());
        assert_invalid_query(&staff_page("a".repeat(4097)));
    }

    #[test]
    fn candidate_validate_accepts_the_retained_partition() {
        assert!(candidate().validate().is_ok());
        for source_type in [
            "field_service_order",
            "operational_exception",
            "collaboration_action",
            "support_ticket",
            "stock_count",
            "invoice",
            "journal",
        ] {
            assert!(FieldInboxCandidate {
                source_type: source_type.into(),
                ..candidate()
            }
            .validate()
            .is_ok());
        }
        for category in ["work", "calendar", "mention", "notice", "system"] {
            assert!(FieldInboxCandidate {
                category: category.into(),
                ..candidate()
            }
            .validate()
            .is_ok());
        }
        assert!(FieldInboxCandidate {
            source_version: MAX_SAFE,
            delivered_at: 0,
            read_at: Some(MAX_SAFE),
            archived_at: Some(0),
            preview: "p".repeat(65_536),
            ..candidate()
        }
        .validate()
        .is_ok());
    }

    #[test]
    fn candidate_validate_rejects_each_broken_field() {
        let broken = [
            FieldInboxCandidate {
                id: String::new(),
                ..candidate()
            },
            FieldInboxCandidate {
                id: "a".repeat(513),
                ..candidate()
            },
            FieldInboxCandidate {
                event_id: "e".repeat(1025),
                ..candidate()
            },
            FieldInboxCandidate {
                company_id: "c".repeat(201),
                ..candidate()
            },
            FieldInboxCandidate {
                user_id: "u".repeat(201),
                ..candidate()
            },
            FieldInboxCandidate {
                source_type: "notice".into(),
                ..candidate()
            },
            FieldInboxCandidate {
                source_id: String::new(),
                ..candidate()
            },
            FieldInboxCandidate {
                source_id: "s".repeat(513),
                ..candidate()
            },
            FieldInboxCandidate {
                source_version: 0,
                ..candidate()
            },
            FieldInboxCandidate {
                source_version: -1,
                ..candidate()
            },
            FieldInboxCandidate {
                source_version: MAX_SAFE + 1,
                ..candidate()
            },
            FieldInboxCandidate {
                preview: "p".repeat(65_537),
                ..candidate()
            },
            FieldInboxCandidate {
                delivered_at: -1,
                ..candidate()
            },
            FieldInboxCandidate {
                delivered_at: MAX_SAFE + 1,
                ..candidate()
            },
            FieldInboxCandidate {
                read_at: Some(-1),
                ..candidate()
            },
            FieldInboxCandidate {
                read_at: Some(MAX_SAFE + 1),
                ..candidate()
            },
            FieldInboxCandidate {
                archived_at: Some(-1),
                ..candidate()
            },
            FieldInboxCandidate {
                archived_at: Some(MAX_SAFE + 1),
                ..candidate()
            },
            FieldInboxCandidate {
                category: "bogus".into(),
                ..candidate()
            },
        ];
        for value in &broken {
            assert_invalid_candidate(value);
        }
    }

    #[test]
    fn candidate_cursor_is_delivered_at_and_id_without_key() {
        let cursor = candidate().cursor();
        assert_eq!(cursor.at, 1_700_000_000_000);
        assert_eq!(cursor.id, "d-1");
        assert_eq!(cursor.key, None);
    }

    #[test]
    fn patch_plan_mirrors_the_retained_timestamp_projection() {
        let stamped = FieldInboxCandidate {
            read_at: Some(5),
            archived_at: Some(9),
            ..candidate()
        };
        // true keeps an existing stamp; an absent field keeps its value.
        assert_eq!(
            FieldInboxPatch {
                read: Some(true),
                archived: None
            }
            .plan(&stamped, 100)
            .unwrap(),
            FieldInboxState {
                id: "d-1".into(),
                read_at: Some(5),
                archived_at: Some(9)
            }
        );
        // true stamps now only when unset; false clears.
        assert_eq!(
            FieldInboxPatch {
                read: Some(true),
                archived: Some(true)
            }
            .plan(&candidate(), 100)
            .unwrap(),
            FieldInboxState {
                id: "d-1".into(),
                read_at: Some(100),
                archived_at: Some(100)
            }
        );
        assert_eq!(
            FieldInboxPatch {
                read: Some(false),
                archived: Some(false)
            }
            .plan(&stamped, 100)
            .unwrap(),
            FieldInboxState {
                id: "d-1".into(),
                read_at: None,
                archived_at: None
            }
        );
        assert_eq!(
            FieldInboxPatch {
                read: None,
                archived: Some(false)
            }
            .plan(&stamped, 100)
            .unwrap(),
            FieldInboxState {
                id: "d-1".into(),
                read_at: Some(5),
                archived_at: None
            }
        );
    }

    #[test]
    fn patch_plan_requires_a_state_and_a_valid_time() {
        let empty = FieldInboxPatch {
            read: None,
            archived: None,
        };
        let error = empty.plan(&candidate(), 100).unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "INVALID_INBOX_STATE");
        assert_eq!(error.message, "Choose a read or archive state.");
        // The empty-state guard fires before the source is validated.
        let invalid_row = FieldInboxCandidate {
            source_version: 0,
            ..candidate()
        };
        assert_eq!(
            empty.plan(&invalid_row, 100).unwrap_err().code,
            "INVALID_INBOX_STATE"
        );
        assert_eq!(
            FieldInboxPatch {
                read: Some(true),
                archived: None
            }
            .plan(&invalid_row, 100)
            .unwrap_err()
            .code,
            "INBOX_SOURCE_INVALID"
        );
        for now in [-1, MAX_SAFE + 1] {
            let error = FieldInboxPatch {
                read: Some(true),
                archived: None,
            }
            .plan(&candidate(), now)
            .unwrap_err();
            assert_eq!(error.kind, FailureKind::InvalidInput);
            assert_eq!(error.code, "INVALID_INBOX_STATE");
            assert_eq!(error.message, "Use a valid acknowledgement time.");
        }
        assert_eq!(
            FieldInboxPatch {
                read: Some(true),
                archived: None
            }
            .plan(&candidate(), 0)
            .unwrap()
            .read_at,
            Some(0)
        );
    }

    #[test]
    fn query_and_patch_reject_unknown_fields() {
        assert!(serde_json::from_str::<FieldInboxQuery>(
            r#"{"category":null,"search":"","before":null,"limit":10,"bogus":1}"#
        )
        .is_err());
        assert!(serde_json::from_str::<FieldInboxPatch>(r#"{"read":true,"bogus":1}"#).is_err());
        let patch: FieldInboxPatch = serde_json::from_str(r#"{"read":true}"#).unwrap();
        assert_eq!(patch.read, Some(true));
        assert_eq!(patch.archived, None);
    }
}

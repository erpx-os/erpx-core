use crate::domain::graph_action::PublishedAction;

pub use crate::domain::flow_command_target::{FlowCommandTarget, flow_command_target};

pub fn rehydrate(
    kind: &str,
    id: &str,
    action: &str,
    schema_version: u32,
    published: &PublishedAction,
) -> Option<FlowCommandTarget> {
    FlowCommandTarget::rehydrate(kind, id, action, schema_version, published)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::routing_attention::FlowKind;

    fn pin(name: &str) -> PublishedAction {
        PublishedAction::new(
            FlowKind::Invoice,
            name,
            2,
            vec![],
            vec![],
            vec!["finance.write".to_owned()],
            true,
        )
        .unwrap()
    }

    #[test]
    fn rehydrate_enforces_exact_pinned_owner_action_and_version() {
        let published = pin("post");
        assert_eq!(
            rehydrate("invoice", "i1", "post", 2, &published),
            Some(FlowCommandTarget {
                kind: "invoice".to_owned(),
                id: "i1".to_owned(),
                action: "post".to_owned(),
            })
        );
        for (kind, id, action, version) in [
            ("journal", "i1", "post", 2),
            ("landed_cost", "i1", "post", 2),
            ("invoice", "", "post", 2),
            ("invoice", "i1", "settle", 2),
            ("invoice", "i1", "post", 0),
            ("invoice", "i1", "post", 1),
            ("invoice", "i1", "post", 3),
        ] {
            assert_eq!(
                rehydrate(kind, id, action, version, &published),
                None,
                "{kind} {action} v{version}"
            );
        }
        let denied = pin("create");
        assert_eq!(rehydrate("invoice", "i1", "create", 2, &denied), None);
    }
}

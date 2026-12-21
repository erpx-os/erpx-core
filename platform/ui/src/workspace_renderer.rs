use dioxus::prelude::*;

use crate::workspace_grid::{Widget as GridWidget, compact_layout};

pub use erpx_contracts::workspace::{
    ProjectedFieldValue as FieldValueView, ProjectedParseError,
    ProjectedWorkspaceDocument as WorkspaceDocumentView,
    ProjectedWorkspaceNode as WorkspaceNodeView, ProjectedWorkspacePage as WorkspacePageView,
    parse_projected_document, safe_href,
};

pub fn status_text(
    value: Option<bool>,
    true_label: Option<&str>,
    false_label: Option<&str>,
) -> String {
    match value {
        Some(true) => true_label.map_or_else(|| "Yes".to_owned(), str::to_owned),
        Some(false) => false_label.map_or_else(|| "No".to_owned(), str::to_owned),
        None => "—".to_owned(),
    }
}

fn limited_values<'a>(
    values: &'a [FieldValueView],
    max_items: Option<i64>,
) -> &'a [FieldValueView] {
    let Some(max_items) = max_items else {
        return values;
    };
    let count = usize::try_from(max_items).unwrap_or(0).min(values.len());
    &values[..count]
}

fn tile_span(node: &WorkspaceNodeView, cols: u32) -> (u32, u32) {
    let cols = cols.max(1);
    match node {
        WorkspaceNodeView::Section { .. } => (cols, 1),
        WorkspaceNodeView::Text { .. } | WorkspaceNodeView::FieldValue { .. } => (2.min(cols), 1),
        WorkspaceNodeView::FieldList { .. } => (2.min(cols), 2),
        WorkspaceNodeView::Link { .. } | WorkspaceNodeView::Status { .. } => (1, 1),
    }
}

pub fn node_widget(node: &WorkspaceNodeView, order: u32, cols: u32) -> GridWidget {
    let (col_span, row_span) = tile_span(node, cols);
    GridWidget::spanned(node.id().to_owned(), col_span, row_span, order)
        .interactive(matches!(node, WorkspaceNodeView::Link { .. }))
}

pub fn page_widgets(page: &WorkspacePageView, cols: u32) -> Vec<GridWidget> {
    page.nodes
        .iter()
        .enumerate()
        .map(|(index, node)| node_widget(node, u32::try_from(index).unwrap_or(u32::MAX), cols))
        .collect()
}

fn find_node<'a>(page: &'a WorkspacePageView, id: &str) -> Option<&'a WorkspaceNodeView> {
    page.nodes.iter().find(|node| node.id() == id)
}

#[component]
pub fn WorkspaceNode(node: WorkspaceNodeView, on_action: Option<EventHandler<String>>) -> Element {
    match node {
        WorkspaceNodeView::Section { label, text, .. } => rsx! {
            div { class: "workspace-node workspace-node-section",
                if let Some(heading) = label.as_deref() {
                    h3 { class: "workspace-node-label", "{heading}" }
                }
                if let Some(body) = text.as_deref() {
                    p { "{body}" }
                }
            }
        },
        WorkspaceNodeView::Text { label, text, .. } => rsx! {
            div { class: "workspace-node workspace-node-text",
                if let Some(heading) = label.as_deref() {
                    h3 { class: "workspace-node-label", "{heading}" }
                }
                p { "{text}" }
            }
        },
        WorkspaceNodeView::FieldValue {
            label,
            value,
            show_empty,
            ..
        } => {
            let body = value.as_ref().map(FieldValueView::display);
            rsx! {
                div { class: "workspace-node workspace-node-field-value",
                    if let Some(heading) = label.as_deref() {
                        h3 { class: "workspace-node-label", "{heading}" }
                    }
                    if let Some(text) = body.as_deref() {
                        p { "{text}" }
                    }
                    if body.is_none() && show_empty {
                        p { class: "fx-muted", "—" }
                    }
                }
            }
        }
        WorkspaceNodeView::FieldList {
            label,
            max_items,
            values,
            ..
        } => {
            let lines: Vec<String> = limited_values(&values, max_items)
                .iter()
                .map(FieldValueView::display)
                .collect();
            rsx! {
                div { class: "workspace-node workspace-node-field-list",
                    if let Some(heading) = label.as_deref() {
                        h3 { class: "workspace-node-label", "{heading}" }
                    }
                    if lines.is_empty() {
                        p { class: "fx-muted", "—" }
                    }
                    if !lines.is_empty() {
                        ul { class: "workspace-node-list",
                            for line in &lines {
                                li { "{line}" }
                            }
                        }
                    }
                }
            }
        }
        WorkspaceNodeView::Link {
            id,
            label,
            url,
            new_tab,
            ..
        } => {
            let scoped = id.clone();
            let action = on_action.clone();
            if safe_href(&url) {
                if new_tab {
                    rsx! {
                        div { class: "workspace-node workspace-node-link",
                            a {
                                class: "fx-btn fx-btn-ghost",
                                href: "{url}",
                                target: "_blank",
                                rel: "noopener noreferrer",
                                onclick: move |_| {
                                    if let Some(handler) = action.as_ref() {
                                        handler.call(scoped.clone());
                                    }
                                },
                                "{label}"
                            }
                        }
                    }
                } else {
                    rsx! {
                        div { class: "workspace-node workspace-node-link",
                            a {
                                class: "fx-btn fx-btn-ghost",
                                href: "{url}",
                                onclick: move |_| {
                                    if let Some(handler) = action.as_ref() {
                                        handler.call(scoped.clone());
                                    }
                                },
                                "{label}"
                            }
                        }
                    }
                }
            } else {
                rsx! {
                    div { class: "workspace-node workspace-node-link",
                        span { class: "fx-muted", "{label}" }
                    }
                }
            }
        }
        WorkspaceNodeView::Status {
            label,
            true_label,
            false_label,
            value,
            ..
        } => {
            let text = status_text(value, true_label.as_deref(), false_label.as_deref());
            rsx! {
                div { class: "workspace-node workspace-node-status",
                    if let Some(heading) = label.as_deref() {
                        h3 { class: "workspace-node-label", "{heading}" }
                    }
                    p {
                        span { class: "workspace-node-status-value", "{text}" }
                    }
                }
            }
        }
    }
}

fn tile(
    node: &WorkspaceNodeView,
    style: &str,
    position: usize,
    total: usize,
    on_move: &Option<EventHandler<String>>,
    on_action: &Option<EventHandler<String>>,
) -> Element {
    let id = node.id().to_owned();
    let earlier_label = format!("Move {id} earlier");
    let later_label = format!("Move {id} later");
    let earlier = on_move.clone();
    let later = on_move.clone();
    let early_id = id.clone();
    let late_id = id.clone();
    rsx! {
        div { key: "{id}", class: "workspace-grid-tile workspace-node-tile", style: "{style}",
            WorkspaceNode { node: node.clone(), on_action: on_action.clone() }
            if on_move.is_some() {
                button {
                    class: "fx-btn fx-btn-ghost",
                    r#type: "button",
                    aria_label: "{earlier_label}",
                    disabled: position == 0,
                    onclick: move |_| {
                        if let Some(handler) = earlier.as_ref() {
                            handler.call(format!("{early_id}:earlier"));
                        }
                    },
                    "Earlier"
                }
                button {
                    class: "fx-btn fx-btn-ghost",
                    r#type: "button",
                    aria_label: "{later_label}",
                    disabled: position + 1 >= total,
                    onclick: move |_| {
                        if let Some(handler) = later.as_ref() {
                            handler.call(format!("{late_id}:later"));
                        }
                    },
                    "Later"
                }
            }
        }
    }
}

fn page_section(
    page: &WorkspacePageView,
    cols: u32,
    max_rows: u32,
    on_move: &Option<EventHandler<String>>,
    on_action: &Option<EventHandler<String>>,
) -> Element {
    match compact_layout(&page_widgets(page, cols), cols, max_rows) {
        Err(error) => rsx! {
            div { class: "fx-empty", role: "alert",
                p { class: "fx-empty-title", "Workspace unavailable" }
                p { class: "fx-error", "{error}" }
            }
        },
        Ok(layout) => {
            let title = page.title.clone();
            let total = page.nodes.len();
            rsx! {
                section { class: "workspace-page", aria_label: "{title}",
                    h2 { class: "workspace-page-title", "{title}" }
                    if page.nodes.is_empty() {
                        p { class: "fx-muted", "Nothing to show" }
                    }
                    if !page.nodes.is_empty() {
                        div {
                            class: "workspace-grid",
                            style: format!(
                                "display:grid;grid-template-columns:repeat({cols},minmax(0,1fr));gap:0.75rem;"
                            ),
                            for placed in &layout.placed {
                                {
                                    let style = format!(
                                        "grid-column:{} / span {};grid-row:{} / span {};",
                                        placed.col.saturating_add(1),
                                        placed.col_span,
                                        placed.row.saturating_add(1),
                                        placed.row_span
                                    );
                                    let position = page
                                        .nodes
                                        .iter()
                                        .position(|node| node.id() == placed.id)
                                        .unwrap_or(0);
                                    match find_node(page, &placed.id) {
                                        Some(node) => {
                                            tile(node, &style, position, total, on_move, on_action)
                                        }
                                        None => rsx! {
                                            div {}
                                        },
                                    }
                                }
                            }
                        }
                    }
                    if !layout.overflow.is_empty() {
                        div { class: "workspace-grid-overflow", role: "region", aria_label: "Additional widgets",
                            p { class: "fx-muted", "Additional widgets" }
                            for wid in &layout.overflow {
                                {
                                    let position = page
                                        .nodes
                                        .iter()
                                        .position(|node| node.id() == wid)
                                        .unwrap_or(0);
                                    match find_node(page, wid) {
                                        Some(node) => {
                                            tile(node, "", position, total, on_move, on_action)
                                        }
                                        None => rsx! {
                                            div {}
                                        },
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn WorkspacePageRenderer(
    page: WorkspacePageView,
    cols: u32,
    max_rows: u32,
    on_move: Option<EventHandler<String>>,
    on_action: Option<EventHandler<String>>,
) -> Element {
    page_section(&page, cols, max_rows, &on_move, &on_action)
}

#[component]
pub fn WorkspaceRenderer(
    document: WorkspaceDocumentView,
    cols: u32,
    max_rows: u32,
    on_move: Option<EventHandler<String>>,
    on_action: Option<EventHandler<String>>,
) -> Element {
    let title = document.title.clone();
    rsx! {
        div { class: "workspace-renderer",
            h1 { class: "workspace-renderer-title", "{title}" }
            if document.pages.is_empty() {
                div { class: "fx-empty",
                    p { class: "fx-empty-title", "Nothing to show" }
                }
            }
            for page in &document.pages {
                WorkspacePageRenderer {
                    page: page.clone(),
                    cols: cols,
                    max_rows: max_rows,
                    on_move: on_move.clone(),
                    on_action: on_action.clone(),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace_grid::{GridError, keyboard_order, validate as grid_validate};

    fn section(id: &str) -> WorkspaceNodeView {
        WorkspaceNodeView::Section {
            id: id.to_owned(),
            label: Some("Details".to_owned()),
            text: None,
        }
    }

    fn text(id: &str) -> WorkspaceNodeView {
        WorkspaceNodeView::Text {
            id: id.to_owned(),
            label: None,
            text: "Shift note".to_owned(),
        }
    }

    fn field_value(id: &str, value: Option<FieldValueView>) -> WorkspaceNodeView {
        WorkspaceNodeView::FieldValue {
            id: id.to_owned(),
            label: Some("Note".to_owned()),
            value,
            show_empty: true,
        }
    }

    fn field_list(id: &str) -> WorkspaceNodeView {
        WorkspaceNodeView::FieldList {
            id: id.to_owned(),
            label: Some("Notes".to_owned()),
            max_items: Some(2),
            values: vec![
                FieldValueView::Text("first".to_owned()),
                FieldValueView::Number(2),
                FieldValueView::Boolean(true),
            ],
        }
    }

    fn link(id: &str) -> WorkspaceNodeView {
        WorkspaceNodeView::Link {
            id: id.to_owned(),
            label: "Open record".to_owned(),
            url: "/menus/shift".to_owned(),
            new_tab: false,
        }
    }

    fn status(id: &str) -> WorkspaceNodeView {
        WorkspaceNodeView::Status {
            id: id.to_owned(),
            label: Some("Reviewed".to_owned()),
            true_label: None,
            false_label: None,
            value: Some(true),
        }
    }

    fn page(nodes: Vec<WorkspaceNodeView>) -> WorkspacePageView {
        WorkspacePageView {
            id: "page-main".to_owned(),
            title: "Main".to_owned(),
            route: "ext/shift-record".to_owned(),
            nodes,
        }
    }

    #[test]
    fn field_display_formats_each_typed_value() {
        assert_eq!(FieldValueView::Text("plain".to_owned()).display(), "plain");
        assert_eq!(FieldValueView::Number(-42).display(), "-42");
        assert_eq!(FieldValueView::Boolean(true).display(), "Yes");
        assert_eq!(FieldValueView::Boolean(false).display(), "No");
    }

    #[test]
    fn status_text_uses_projected_labels_then_defaults() {
        assert_eq!(status_text(Some(true), Some("Done"), Some("Open")), "Done");
        assert_eq!(status_text(Some(false), Some("Done"), Some("Open")), "Open");
        assert_eq!(status_text(Some(true), None, None), "Yes");
        assert_eq!(status_text(Some(false), None, None), "No");
        assert_eq!(status_text(None, Some("Done"), Some("Open")), "—");
    }

    #[test]
    fn limited_values_applies_the_projected_max_items() {
        let values = vec![
            FieldValueView::Text("a".to_owned()),
            FieldValueView::Text("b".to_owned()),
            FieldValueView::Text("c".to_owned()),
        ];
        assert_eq!(limited_values(&values, Some(2)).len(), 2);
        assert_eq!(limited_values(&values, None).len(), 3);
        assert_eq!(limited_values(&values, Some(0)).len(), 0);
        assert_eq!(limited_values(&values, Some(-1)).len(), 0);
        assert_eq!(limited_values(&values, Some(99)).len(), 3);
    }

    #[test]
    fn safe_href_accepts_only_https_and_rooted_paths() {
        for url in [
            "https://example.com/menus/shift?x=1#top",
            "https://sub.example.com:8443/a-b_c.d~e",
            "/menus/shift",
            "/",
        ] {
            assert!(safe_href(url), "{url}");
        }
        for url in [
            "",
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            "data:text/html,<b>x</b>",
            "http://example.com/menus",
            "//evil.example/menus",
            "https://user:pass@example.com/menus",
            "https://",
            "menus/shift",
            "https://exa mple.com/menus",
            "/menus/../secret",
            "/menus\\shift",
        ] {
            assert!(!safe_href(url), "{url}");
        }
    }

    #[test]
    fn tile_spans_and_interactive_follow_the_node_kind() {
        let section_widget = node_widget(&section("s"), 0, 4);
        assert_eq!((section_widget.col_span, section_widget.row_span), (4, 1));
        assert!(!section_widget.interactive);
        assert_eq!(node_widget(&section("s"), 0, 12).col_span, 12);
        let text_widget = node_widget(&text("t"), 1, 4);
        assert_eq!((text_widget.col_span, text_widget.row_span), (2, 1));
        let value_widget = node_widget(&field_value("v", None), 2, 4);
        assert_eq!((value_widget.col_span, value_widget.row_span), (2, 1));
        let list_widget = node_widget(&field_list("l"), 3, 4);
        assert_eq!((list_widget.col_span, list_widget.row_span), (2, 2));
        let link_widget = node_widget(&link("k"), 4, 4);
        assert_eq!((link_widget.col_span, link_widget.row_span), (1, 1));
        assert!(link_widget.interactive);
        let status_widget = node_widget(&status("r"), 5, 4);
        assert_eq!((status_widget.col_span, status_widget.row_span), (1, 1));
        assert!(!status_widget.interactive);
        assert_eq!(node_widget(&text("t"), 0, 1).col_span, 1);
        assert_eq!(node_widget(&section("s"), 0, 0).col_span, 1);
    }

    #[test]
    fn page_widgets_preserve_projection_order() {
        let projected = page(vec![
            status("r"),
            section("s"),
            link("k"),
            field_value("v", Some(FieldValueView::Number(3))),
        ]);
        let widgets = page_widgets(&projected, 4);
        assert_eq!(
            widgets
                .iter()
                .map(|widget| widget.id.as_str())
                .collect::<Vec<_>>(),
            vec!["r", "s", "k", "v"]
        );
        assert_eq!(
            widgets
                .iter()
                .map(|widget| widget.order)
                .collect::<Vec<_>>(),
            vec![0, 1, 2, 3]
        );
        assert_eq!(
            find_node(&projected, "k").map(WorkspaceNodeView::id),
            Some("k")
        );
        assert_eq!(find_node(&projected, "missing"), None);
    }

    #[test]
    fn page_layout_reuses_the_grid_without_overlap_or_loss() {
        let projected = page(vec![
            section("s"),
            field_value("v", Some(FieldValueView::Text("note".to_owned()))),
            field_list("l"),
            link("k"),
            status("r"),
            text("t"),
        ]);
        let layout = compact_layout(&page_widgets(&projected, 4), 4, 0).unwrap();
        assert!(layout.overflow.is_empty());
        assert_eq!(grid_validate(&layout.placed, 4), Ok(()));
        let head = layout
            .placed
            .iter()
            .find(|placed| placed.id == "s")
            .unwrap();
        assert_eq!((head.col, head.row, head.col_span), (0, 0, 4));
        let mut reachable = keyboard_order(&layout);
        reachable.sort();
        assert_eq!(reachable, vec!["k", "l", "r", "s", "t", "v"]);
    }

    #[test]
    fn duplicate_node_ids_surface_as_a_grid_error() {
        let projected = page(vec![text("same"), text("same")]);
        assert_eq!(
            compact_layout(&page_widgets(&projected, 4), 4, 0),
            Err(GridError::Duplicate("same".to_owned()))
        );
    }

    fn wire_json() -> &'static str {
        r#"{
  "id":"workspace-shift",
  "title":"Shift workspace",
  "version":1,
  "pages":[
    {
      "id":"page-main",
      "title":"Main",
      "route":"ext/shift-record",
      "nodes":[
        {"kind":"section","id":"node-details","label":"Public details","text":"Summary"},
        {"kind":"text","id":"node-intro","label":null,"text":"Shift summary"},
        {"kind":"fieldValue","id":"node-hours","label":"Hours worked","value":987,"showEmpty":false},
        {"kind":"fieldList","id":"node-notes","label":"Notes","maxItems":2,"values":["first",2,true]},
        {"kind":"link","id":"node-open","label":"Open record","url":"/menus/shift","newTab":false},
        {"kind":"status","id":"node-reviewed","label":"Reviewed","trueLabel":"Done","falseLabel":"Open","value":true}
      ]
    }
  ]
}"#
    }

    #[test]
    fn contract_wire_parses_to_renderer_document() {
        let document: WorkspaceDocumentView = parse_projected_document(wire_json()).unwrap();
        let expected = WorkspaceDocumentView {
            id: "workspace-shift".to_owned(),
            title: "Shift workspace".to_owned(),
            version: 1,
            pages: vec![WorkspacePageView {
                id: "page-main".to_owned(),
                title: "Main".to_owned(),
                route: "ext/shift-record".to_owned(),
                nodes: vec![
                    WorkspaceNodeView::Section {
                        id: "node-details".to_owned(),
                        label: Some("Public details".to_owned()),
                        text: Some("Summary".to_owned()),
                    },
                    WorkspaceNodeView::Text {
                        id: "node-intro".to_owned(),
                        label: None,
                        text: "Shift summary".to_owned(),
                    },
                    WorkspaceNodeView::FieldValue {
                        id: "node-hours".to_owned(),
                        label: Some("Hours worked".to_owned()),
                        value: Some(FieldValueView::Number(987)),
                        show_empty: false,
                    },
                    WorkspaceNodeView::FieldList {
                        id: "node-notes".to_owned(),
                        label: Some("Notes".to_owned()),
                        max_items: Some(2),
                        values: vec![
                            FieldValueView::Text("first".to_owned()),
                            FieldValueView::Number(2),
                            FieldValueView::Boolean(true),
                        ],
                    },
                    WorkspaceNodeView::Link {
                        id: "node-open".to_owned(),
                        label: "Open record".to_owned(),
                        url: "/menus/shift".to_owned(),
                        new_tab: false,
                    },
                    WorkspaceNodeView::Status {
                        id: "node-reviewed".to_owned(),
                        label: Some("Reviewed".to_owned()),
                        true_label: Some("Done".to_owned()),
                        false_label: Some("Open".to_owned()),
                        value: Some(true),
                    },
                ],
            }],
        };
        assert_eq!(document, expected);
        let projected = &document.pages[0];
        assert_eq!(
            page_widgets(projected, 4)
                .iter()
                .map(|widget| widget.id.as_str())
                .collect::<Vec<_>>(),
            vec![
                "node-details",
                "node-intro",
                "node-hours",
                "node-notes",
                "node-open",
                "node-reviewed"
            ]
        );
        let layout = compact_layout(&page_widgets(projected, 4), 4, 0).unwrap();
        assert!(layout.overflow.is_empty());
        assert_eq!(grid_validate(&layout.placed, 4), Ok(()));
        assert_eq!(
            find_node(projected, "node-hours").map(WorkspaceNodeView::id),
            Some("node-hours")
        );
        if let Some(WorkspaceNodeView::FieldValue { value, .. }) =
            find_node(projected, "node-hours")
        {
            assert_eq!(
                value.as_ref().map(FieldValueView::display).as_deref(),
                Some("987")
            );
        } else {
            panic!("node-hours must parse as a field value");
        }
    }

    #[test]
    fn contract_parser_rejects_unknown_fields_and_unsafe_wire() {
        let valid = wire_json();
        for wire in [
            valid.replace("\"kind\":\"text\"", "\"kind\":\"bogus\""),
            valid.replace("{\"kind\":\"text\"", "{\"kind\":\"text\",\"extra\":\"x\""),
            valid.replace(
                "\"title\":\"Shift workspace\"",
                "\"title\":\"Shift workspace\",\"extra\":{}",
            ),
            valid.replace(
                "\"url\":\"/menus/shift\"",
                "\"url\":\"javascript:alert(1)\"",
            ),
            valid.replace("\"value\":987", "\"value\":1.5"),
        ] {
            assert!(parse_projected_document(&wire).is_err(), "{wire}");
        }
        assert!(parse_projected_document("").is_err());
        assert!(parse_projected_document("[]").is_err());
    }
}

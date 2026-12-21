use dioxus::prelude::*;
use erpx_forms_product_ui::PublicFormRoute;

#[cfg(any(not(target_arch = "wasm32"), test))]
fn arg_value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    let mut index = 0;
    while index < args.len() {
        if args[index] == name {
            return args.get(index + 1).map(String::as_str);
        }
        if let Some(value) = args[index].strip_prefix(&format!("{name}=")) {
            return Some(value);
        }
        index += 1;
    }
    None
}

#[cfg(any(target_arch = "wasm32", test))]
fn entry_from_path(path: &str) -> (String, String) {
    match path.split('/').collect::<Vec<_>>().as_slice() {
        ["", "forms", holding, form] => (holding.to_string(), form.to_string()),
        _ => (String::new(), String::new()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn entry() -> (String, String) {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    (
        arg_value(&args, "--holding").unwrap_or_default().to_owned(),
        arg_value(&args, "--form").unwrap_or_default().to_owned(),
    )
}

#[cfg(target_arch = "wasm32")]
fn entry() -> (String, String) {
    let path = web_sys::window()
        .and_then(|window| window.location().pathname().ok())
        .unwrap_or_default();
    entry_from_path(&path)
}

#[component]
pub fn FormsStandalone() -> Element {
    let stand = crate::select::stand("FORMS");
    let (holding_slug, form_id) = entry();
    rsx! {
        { PublicFormRoute(
            erpx_ui::live_transport(),
            Some("forms".to_owned()),
            stand.base,
            holding_slug,
            form_id,
            None::<String>,
            None::<String>,
            None::<String>,
        ) }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn entry_path_accepts_the_crate_forms_route_only() {
        assert_eq!(
            super::entry_from_path("/forms/acme/form-1"),
            ("acme".to_owned(), "form-1".to_owned())
        );
        for path in [
            "",
            "/forms",
            "/forms/acme",
            "/forms/acme/form-1/extra",
            "/other/acme/form-1",
            "forms/acme/form-1",
        ] {
            assert_eq!(
                super::entry_from_path(path),
                (String::new(), String::new()),
                "{path}"
            );
        }
    }

    #[test]
    fn arg_entry_reads_holding_and_form_values() {
        let args: Vec<String> = ["--holding=acme", "--form", "form-1"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(super::arg_value(&args, "--holding"), Some("acme"));
        assert_eq!(super::arg_value(&args, "--form"), Some("form-1"));
        assert_eq!(super::arg_value(&args, "--missing"), None);
    }

    #[test]
    fn standalone_mount_reads_stand_and_renders_the_public_route_without_a_gate() {
        let source = include_str!("forms.rs");
        let start = source.find("pub fn FormsStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let stand_at = mount.find("stand(\"FORMS\")").expect("stand");
        let entry_at = mount.find("entry()").expect("entry");
        let view = mount.find("PublicFormRoute").expect("view");
        assert!(stand_at < entry_at && entry_at < view);
        assert!(mount.contains("stand.base"));
        assert!(mount.contains("Some(\"forms\".to_owned())"));
        assert!(!mount.contains("HttpInbox"));
        assert!(!mount.contains("with_context_user"));
        assert!(!mount.contains("Sign in required"));
    }
}

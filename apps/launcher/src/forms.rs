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

#[cfg(any(not(target_arch = "wasm32"), test))]
fn origin_from_base(base: &str) -> Option<String> {
    let base = base.trim_end_matches('/');
    let (scheme, rest) = base.split_once("://")?;
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .filter(|authority| !authority.is_empty() && !authority.contains('@'))?;
    Some(format!("{scheme}://{authority}"))
}

#[cfg(any(not(target_arch = "wasm32"), test))]
fn native_origin(args: &[String], base: &str) -> Option<String> {
    arg_value(args, "--origin")
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .or_else(|| origin_from_base(base))
}

#[cfg(not(target_arch = "wasm32"))]
fn entry_origin(base: &str) -> Option<String> {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    native_origin(&args, base)
}

#[cfg(target_arch = "wasm32")]
fn entry_origin(_base: &str) -> Option<String> {
    web_sys::window()
        .and_then(|window| window.location().origin().ok())
        .filter(|origin| !origin.is_empty() && origin != "null")
}

#[component]
pub fn FormsStandalone() -> Element {
    let stand = crate::select::stand("FORMS");
    let (holding_slug, form_id) = entry();
    let origin = entry_origin(&stand.base);
    rsx! {
        { PublicFormRoute(
            erpx_ui::live_transport(),
            Some("forms".to_owned()),
            stand.base,
            holding_slug,
            form_id,
            origin,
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
    fn origin_from_base_extracts_scheme_and_authority_only() {
        assert_eq!(
            super::origin_from_base("https://acme.example.test/forms/acme/form-1"),
            Some("https://acme.example.test".to_owned())
        );
        assert_eq!(
            super::origin_from_base("https://acme.example.test:8443/"),
            Some("https://acme.example.test:8443".to_owned())
        );
        assert_eq!(
            super::origin_from_base("http://127.0.0.1:3100"),
            Some("http://127.0.0.1:3100".to_owned())
        );
        assert_eq!(
            super::origin_from_base("http://[::1]:3197/path?x=1"),
            Some("http://[::1]:3197".to_owned())
        );
        for base in [
            "",
            "/api/public/marketing/acme/form-1",
            "ftp://acme.example.test",
            "https://",
            "https:///path",
            "https://user@acme.example.test",
        ] {
            assert_eq!(super::origin_from_base(base), None, "{base}");
        }
    }

    #[test]
    fn native_origin_prefers_the_origin_arg_then_the_base() {
        let base = "http://127.0.0.1:3100";
        let args: Vec<String> = ["--origin=https://acme.example.test"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(
            super::native_origin(&args, base),
            Some("https://acme.example.test".to_owned())
        );
        let args: Vec<String> = ["--origin", "https://acme.example.test"]
            .iter()
            .map(|arg| arg.to_string())
            .collect();
        assert_eq!(
            super::native_origin(&args, base),
            Some("https://acme.example.test".to_owned())
        );
        let args: Vec<String> = ["--origin="].iter().map(|arg| arg.to_string()).collect();
        assert_eq!(
            super::native_origin(&args, base),
            Some("http://127.0.0.1:3100".to_owned())
        );
        assert_eq!(
            super::native_origin(&[], base),
            Some("http://127.0.0.1:3100".to_owned())
        );
        assert_eq!(super::native_origin(&[], ""), None);
    }

    #[test]
    fn loader_leaves_forms_paths_in_place() {
        let source = include_str!("../index.html");
        let support = source
            .find("path.indexOf(\"/support/\") === 0")
            .expect("support guard");
        let forms = source
            .find("path.indexOf(\"/forms/\") === 0")
            .expect("forms guard");
        let redirect = source.find("go(\"dom\")").expect("dom redirect");
        assert!(support < forms && forms < redirect);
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
        let origin_at = mount.find("entry_origin(&stand.base)").expect("origin");
        assert!(entry_at < origin_at && origin_at < view);
        assert!(mount.contains("stand.base"));
        assert!(mount.contains("Some(\"forms\".to_owned())"));
        assert!(!mount.contains("account_origin"));
        assert!(!mount.contains("HttpInbox"));
        assert!(!mount.contains("with_context_user"));
        assert!(!mount.contains("Sign in required"));
    }
}

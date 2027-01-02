//! AST checks for implemented owner crates. Runs as an explicit catalogue target.
use std::{collections::BTreeSet, fs, path::Path};
use syn::{UseTree, Visibility, parse::Parser, visit::Visit};

/// Only the fully parsed metadata used by owner-generated contracts is
/// admitted; conditional code and arbitrary helper attributes stay closed.
fn examined_contract_attribute(attribute: &syn::Attribute) -> bool {
    let syn::Meta::List(list) = &attribute.meta else {
        return false;
    };
    let parser = syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated;
    let Ok(items) = parser.parse2(list.tokens.clone()) else {
        return false;
    };
    if items.len() != 2 || items.trailing_punct() {
        return false;
    }
    let mut items = items.iter();
    let Some(syn::Meta::NameValue(feature)) = items.next() else {
        return false;
    };
    if !feature.path.is_ident("feature")
        || !matches!(&feature.value, syn::Expr::Lit(value) if matches!(&value.lit, syn::Lit::Str(value) if value.value() == "contracts"))
    {
        return false;
    }
    let Some(syn::Meta::List(payload)) = items.next() else {
        return false;
    };
    if payload.path.is_ident("derive") {
        let parser = syn::punctuated::Punctuated::<syn::Path, syn::Token![,]>::parse_terminated;
        let Ok(paths) = parser.parse2(payload.tokens.clone()) else {
            return false;
        };
        if paths.is_empty() || paths.trailing_punct() {
            return false;
        }
        let mut seen = BTreeSet::new();
        for path in paths {
            if path.leading_colon.is_some()
                || path
                    .segments
                    .iter()
                    .any(|s| !matches!(s.arguments, syn::PathArguments::None))
            {
                return false;
            }
            let parts: Vec<_> = path.segments.iter().map(|s| s.ident.to_string()).collect();
            let name = match parts.as_slice() {
                [a, b] if a == "ts_rs" && b == "TS" => "ts_rs::TS",
                [a, b] if a == "utoipa" && b == "ToSchema" => "utoipa::ToSchema",
                _ => return false,
            };
            if !seen.insert(name) {
                return false;
            }
        }
        return true;
    }
    if payload.path.is_ident("ts") {
        let parse_ts = |input: syn::parse::ParseStream<'_>| -> syn::Result<bool> {
            if input.peek(syn::Token![type]) {
                input.parse::<syn::Token![type]>()?;
                input.parse::<syn::Token![=]>()?;
                let value = input.parse::<syn::LitStr>()?.value();
                // Exact literal types used by the reviewed owner contracts.
                // Arbitrary unions/expressions stay rejected.
                return Ok(matches!(
                    value.as_str(),
                    "number" | "number | null" | "0" | "\"customer\""
                ) && input.is_empty());
            }
            if input.parse::<syn::Ident>()? != "optional" {
                return Ok(false);
            }
            if input.is_empty() {
                return Ok(true);
            }
            input.parse::<syn::Token![,]>()?;
            input.parse::<syn::Token![type]>()?;
            input.parse::<syn::Token![=]>()?;
            Ok(input.parse::<syn::LitStr>()?.value() == "number | null" && input.is_empty())
        };
        return parse_ts.parse2(payload.tokens.clone()).unwrap_or(false);
    }
    if payload.path.is_ident("schema") {
        let parse_schema = |input: syn::parse::ParseStream<'_>| -> syn::Result<bool> {
            let mut keys = BTreeSet::new();
            while !input.is_empty() {
                let key = input.parse::<syn::Ident>()?.to_string();
                if !keys.insert(key.clone()) {
                    return Ok(false);
                }
                input.parse::<syn::Token![=]>()?;
                match key.as_str() {
                    "value_type" => {
                        let ty: syn::Type = input.parse()?;
                        let syn::Type::Path(ty) = ty else {
                            return Ok(false);
                        };
                        if ty.qself.is_some()
                            || ty.path.leading_colon.is_some()
                            || ty.path.segments.len() != 1
                        {
                            return Ok(false);
                        }
                        let segment = &ty.path.segments[0];
                        let valid = if segment.ident == "i64" {
                            matches!(segment.arguments, syn::PathArguments::None)
                        } else if segment.ident == "Option" {
                            match &segment.arguments {
                                syn::PathArguments::AngleBracketed(args)
                                    if args.colon2_token.is_none()
                                        && !args.args.trailing_punct()
                                        && args.args.len() == 1 =>
                                {
                                    matches!(args.args.first(), Some(syn::GenericArgument::Type(syn::Type::Path(inner))) if inner.qself.is_none() && inner.path.is_ident("i64"))
                                }
                                _ => false,
                            }
                        } else {
                            false
                        };
                        if !valid {
                            return Ok(false);
                        }
                    }
                    "minimum" | "maximum" => {
                        // Signed bounds are explicit integer literals; no
                        // expression or call is admitted.
                        let _negative = input.parse::<syn::Token![-]>().is_ok();
                        input.parse::<syn::LitInt>()?;
                    }
                    _ => return Ok(false),
                }
                if !input.is_empty() {
                    input.parse::<syn::Token![,]>()?;
                    if input.is_empty() {
                        return Ok(false);
                    }
                }
            }
            Ok(keys.len() == 3
                && keys.contains("value_type")
                && keys.contains("minimum")
                && keys.contains("maximum"))
        };
        return parse_schema.parse2(payload.tokens.clone()).unwrap_or(false);
    }
    false
}

struct MatchArguments {
    expression: syn::Expr,
    pattern: syn::Pat,
    guard: Option<syn::Expr>,
}

impl syn::parse::Parse for MatchArguments {
    fn parse(input: syn::parse::ParseStream<'_>) -> syn::Result<Self> {
        let expression = input.parse()?;
        input.parse::<syn::Token![,]>()?;
        let pattern = syn::Pat::parse_multi_with_leading_vert(input)?;
        let guard = if input.peek(syn::Token![if]) {
            input.parse::<syn::Token![if]>()?;
            Some(input.parse()?)
        } else {
            None
        };
        if input.peek(syn::Token![,]) {
            input.parse::<syn::Token![,]>()?;
        }
        Ok(Self {
            expression,
            pattern,
            guard,
        })
    }
}

fn paths(tree: &UseTree, prefix: Vec<String>, output: &mut Vec<Vec<String>>) {
    match tree {
        UseTree::Path(path) => {
            let mut prefix = prefix;
            prefix.push(path.ident.to_string());
            paths(&path.tree, prefix, output);
        }
        UseTree::Name(name) => {
            let mut prefix = prefix;
            prefix.push(name.ident.to_string());
            output.push(prefix);
        }
        UseTree::Rename(rename) => {
            let mut prefix = prefix;
            prefix.push(rename.ident.to_string());
            output.push(prefix);
        }
        UseTree::Glob(_) => output.push(prefix),
        UseTree::Group(group) => {
            for item in &group.items {
                paths(item, prefix.clone(), output);
            }
        }
    }
}

/// Items compiled only under the test harness are not part of the portable
/// business core, so their fixtures do not constrain production layering.
fn test_item(attributes: &[syn::Attribute]) -> bool {
    test_only(attributes)
        || attributes.iter().any(|attribute| {
            let path = attribute.path();
            path.is_ident("test")
                || path
                    .segments
                    .last()
                    .is_some_and(|segment| segment.ident == "test")
        })
}

fn test_only(attributes: &[syn::Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        let syn::Meta::List(list) = &attribute.meta else {
            return false;
        };
        attribute.path().is_ident("cfg") && cfg_is_test_only(&list.tokens.to_string())
    })
}

fn split_cfg_args(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    let mut start = 0usize;
    for (index, character) in text.char_indices() {
        if quoted {
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == '"' {
                quoted = false;
            }
            continue;
        }
        match character {
            '"' => quoted = true,
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(text[start..index].to_owned());
                start = index + character.len_utf8();
            }
            _ => {}
        }
    }
    parts.push(text[start..].to_owned());
    parts
}

fn cfg_is_test_only(tokens: &str) -> bool {
    fn test_only(expression: &str) -> bool {
        let compact: String = expression
            .chars()
            .filter(|character| !character.is_whitespace())
            .collect();
        if compact == "test" {
            return true;
        }
        // `all(test, ...)` only exists with the test cfg enabled. `any(test, ...)`
        // and `not(test)` still compile production code, so they stay inspected.
        let Some(inner) = compact
            .strip_prefix("all(")
            .and_then(|value| value.strip_suffix(')'))
        else {
            return false;
        };
        split_cfg_args(inner).iter().any(|part| test_only(part))
    }
    test_only(tokens)
}

fn strip_macro_literals(tokens: &str) -> String {
    let chars: Vec<char> = tokens.chars().collect();
    let mut cleaned = String::with_capacity(tokens.len());
    let mut index = 0usize;
    while index < chars.len() {
        let character = chars[index];
        if character == '"' {
            index += 1;
            let mut escaped = false;
            while index < chars.len() {
                let inner = chars[index];
                index += 1;
                if escaped {
                    escaped = false;
                } else if inner == '\\' {
                    escaped = true;
                } else if inner == '"' {
                    break;
                }
            }
            cleaned.push(' ');
        } else if character == '\'' && chars.get(index + 1) == Some(&'\\') {
            index += 2;
            while index < chars.len() && chars[index] != '\'' {
                index += 1;
            }
            index += 1;
            cleaned.push(' ');
        } else if character == '\'' && chars.get(index + 2) == Some(&'\'') {
            index += 3;
            cleaned.push(' ');
        } else if character == '\'' {
            index += 1;
        } else {
            cleaned.push(character);
            index += 1;
        }
    }
    cleaned
}

fn macro_token_paths(tokens: &str) -> Vec<Vec<String>> {
    let cleaned: String = strip_macro_literals(tokens)
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    let chars: Vec<char> = cleaned.chars().collect();
    let mut output = Vec::new();
    let mut index = 0usize;
    while index < chars.len() {
        if !(chars[index].is_ascii_alphabetic() || chars[index] == '_') {
            index += 1;
            continue;
        }
        let mut segments = Vec::new();
        loop {
            let start = index;
            while index < chars.len()
                && (chars[index].is_ascii_alphanumeric() || chars[index] == '_')
            {
                index += 1;
            }
            segments.push(chars[start..index].iter().collect::<String>());
            if chars.get(index) == Some(&':')
                && chars.get(index + 1) == Some(&':')
                && chars
                    .get(index + 2)
                    .is_some_and(|next| next.is_ascii_alphabetic() || *next == '_')
            {
                index += 2;
                continue;
            }
            break;
        }
        if segments.len() > 1
            || segments[0] == "Transport"
            || segments[0] == "TransportResponse"
            || http_port_name(&segments[0])
        {
            output.push(segments);
        }
    }
    output
}

fn macro_string_literal(chars: &[char], start: usize) -> Option<String> {
    let mut cursor = start;
    let mut hashes = 0usize;
    let raw = if chars.get(cursor) == Some(&'r') {
        let mut probe = cursor + 1;
        while chars.get(probe) == Some(&'#') {
            hashes += 1;
            probe += 1;
        }
        if chars.get(probe) == Some(&'"') {
            cursor = probe;
            true
        } else {
            hashes = 0;
            false
        }
    } else {
        false
    };
    if chars.get(cursor) != Some(&'"') {
        return None;
    }
    cursor += 1;
    let mut value = String::new();
    if raw {
        while cursor < chars.len() {
            if chars[cursor] == '"'
                && (0..hashes).all(|offset| chars.get(cursor + 1 + offset) == Some(&'#'))
            {
                return Some(value);
            }
            value.push(chars[cursor]);
            cursor += 1;
        }
        return None;
    }
    let mut escaped = false;
    while cursor < chars.len() {
        let character = chars[cursor];
        cursor += 1;
        if escaped {
            escaped = false;
            match character {
                'n' => value.push('\n'),
                't' => value.push('\t'),
                'r' => value.push('\r'),
                '0' => value.push('\0'),
                'u' => return None,
                other => value.push(other),
            }
        } else if character == '\\' {
            escaped = true;
        } else if character == '"' {
            return Some(value);
        } else {
            value.push(character);
        }
    }
    None
}

fn macro_token_names(tokens: &str) -> Vec<(String, Option<String>)> {
    let chars: Vec<char> = tokens.chars().collect();
    let mut output = Vec::new();
    let mut index = 0usize;
    while index < chars.len() {
        let character = chars[index];
        if character == '"' {
            index += 1;
            let mut escaped = false;
            while index < chars.len() {
                let inner = chars[index];
                index += 1;
                if escaped {
                    escaped = false;
                } else if inner == '\\' {
                    escaped = true;
                } else if inner == '"' {
                    break;
                }
            }
            continue;
        }
        if character == '\'' && chars.get(index + 1) == Some(&'\\') {
            index += 2;
            while index < chars.len() && chars[index] != '\'' {
                index += 1;
            }
            index += 1;
            continue;
        }
        if character == '\'' && chars.get(index + 2) == Some(&'\'') {
            index += 3;
            continue;
        }
        if !(character.is_ascii_alphabetic() || character == '_') {
            index += 1;
            continue;
        }
        let mut name = String::new();
        loop {
            let start = index;
            while index < chars.len()
                && (chars[index].is_ascii_alphanumeric() || chars[index] == '_')
            {
                index += 1;
            }
            name = chars[start..index].iter().collect();
            let mut lookahead = index;
            while lookahead < chars.len() && chars[lookahead].is_whitespace() {
                lookahead += 1;
            }
            if chars.get(lookahead) == Some(&':') && chars.get(lookahead + 1) == Some(&':') {
                let mut after = lookahead + 2;
                while after < chars.len() && chars[after].is_whitespace() {
                    after += 1;
                }
                if chars
                    .get(after)
                    .is_some_and(|next| next.is_ascii_alphabetic() || *next == '_')
                {
                    index = after;
                    continue;
                }
            }
            index = lookahead;
            break;
        }
        if chars.get(index) == Some(&'!') {
            let mut cursor = index + 1;
            while cursor < chars.len() && chars[cursor].is_whitespace() {
                cursor += 1;
            }
            let mut argument = None;
            if matches!(chars.get(cursor), Some('(') | Some('[') | Some('{')) {
                cursor += 1;
                while cursor < chars.len() && chars[cursor].is_whitespace() {
                    cursor += 1;
                }
                argument = macro_string_literal(&chars, cursor);
            }
            output.push((name, argument));
            index += 1;
        }
    }
    output
}

fn css_asset_path(value: &str) -> bool {
    value.len() > 4
        && value.to_ascii_lowercase().ends_with(".css")
        && !value.contains('/')
        && !value.contains('\\')
}

fn css_include_literal(text: &str) -> bool {
    syn::parse_str::<syn::LitStr>(text).is_ok_and(|literal| css_asset_path(&literal.value()))
}

fn concat_css_assets(text: &str) -> bool {
    let parser = syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated;
    let Ok(arguments) = parser.parse_str(text) else {
        return false;
    };
    let mut has_css_include = false;
    let all_style = arguments.iter().all(|argument| match argument {
        syn::Expr::Lit(literal) => matches!(literal.lit, syn::Lit::Str(_)),
        syn::Expr::Macro(macro_) => {
            let is_css_include = macro_
                .mac
                .path
                .segments
                .last()
                .is_some_and(|segment| segment.ident == "include_str")
                && css_include_literal(&macro_.mac.tokens.to_string());
            has_css_include |= is_css_include;
            is_css_include
        }
        _ => false,
    });
    all_style && has_css_include
}

/// `json!` builds a value from pure data. Its token stream is not a Rust
/// expression, so inspect the tokens for effectful roots instead of dropping
/// the macro unexamined. Quoted JSON strings are data and cannot introduce a
/// path effect.
fn json_argument_effect(tokens: &str) -> Option<String> {
    let mut cleaned = String::with_capacity(tokens.len());
    let mut characters = tokens.chars();
    while let Some(character) = characters.next() {
        if character == '"' {
            cleaned.push('"');
            let mut escaped = false;
            for inner in characters.by_ref() {
                if escaped {
                    escaped = false;
                } else if inner == '\\' {
                    escaped = true;
                } else if inner == '"' {
                    break;
                }
            }
            continue;
        }
        if !character.is_whitespace() {
            cleaned.push(character);
        }
    }
    for root in [
        "std::",
        "sqlx::",
        "postgres::",
        "tokio_postgres::",
        "dioxus::",
        "hyper::",
        "tokio::",
        "axum::",
        "reqwest::",
        "openssl::",
        "lopdf::",
        "tower::",
        "tracing::",
        "rand::",
        "getrandom::",
        "uuid::",
        "time::",
        "chrono::",
    ] {
        if cleaned.contains(root) {
            return Some(root.trim_end_matches("::").to_owned());
        }
    }
    for macro_name in [
        "env!",
        "option_env!",
        "include!",
        "include_str!",
        "include_bytes!",
    ] {
        if cleaned.contains(macro_name) {
            return Some(macro_name.trim_end_matches('!').to_owned());
        }
    }
    if cleaned
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .any(owner_server)
    {
        return Some("erpx_server".to_owned());
    }
    None
}

fn owner_server(name: &str) -> bool {
    name.starts_with("erpx_server_") || (name.starts_with("erpx_") && name.ends_with("_server"))
}

fn pure_platform_json(path: &[String]) -> bool {
    if path.first().map(String::as_str) != Some("erpx_platform_runtime_server")
        || path.get(1).map(String::as_str) != Some("public")
        || path.get(2).map(String::as_str) != Some("http_support")
    {
        return false;
    }
    match (
        path.get(3).map(String::as_str),
        path.get(4).map(String::as_str),
    ) {
        (Some("Value" | "json"), None) => true,
        (
            Some("serde_json"),
            Some(
                "Value" | "Map" | "Number" | "json" | "from_str" | "to_string" | "from_value"
                | "to_value",
            ),
        ) => path.len() == 5,
        _ => false,
    }
}

fn feature(module: &[String]) -> Option<&str> {
    match module.first()?.as_str() {
        "lib" | "main" | "bin" | "domain" | "application" | "adapters" | "public" | "shared"
        | "testing" | "tests" => None,
        name => Some(name),
    }
}

fn adapter(name: &str) -> bool {
    matches!(name, "adapters" | "http" | "postgres" | "jobs")
}

fn module_like(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
}

fn portable_layer(module: &[String]) -> Option<&'static str> {
    match module.first()?.as_str() {
        "domain" => return Some("domain"),
        "application" => return Some("application"),
        "adapters" | "public" | "lib" | "main" | "bin" | "testing" | "tests" => return None,
        _ => {}
    }
    for part in module.iter().skip(1) {
        if matches!(part.as_str(), "domain" | "model" | "rules") {
            return Some("domain");
        }
        if adapter(part) || part == "public" {
            return None;
        }
    }
    Some("application")
}

fn local_target(module: &[String], path: &[String]) -> Option<Vec<String>> {
    let mut local = module.to_vec();
    let mut index = 1;
    match path.first()?.as_str() {
        "crate" => local.clear(),
        "self" => {}
        "super" => {
            index = 0;
            while path.get(index).is_some_and(|part| part == "super") {
                local.pop();
                index += 1;
            }
        }
        _ => return None,
    }
    local.extend_from_slice(&path[index..]);
    Some(local)
}

struct BoundaryVisitor {
    module: Vec<String>,
    layer: Option<&'static str>,
    issues: BTreeSet<String>,
}

impl BoundaryVisitor {
    fn inspect_path(&mut self, path: &[String]) {
        let Some(first) = path.first() else {
            return;
        };
        if path.len() == 1 && first == "self" {
            return;
        }
        if owner_server(first) && path.get(1).map(String::as_str) != Some("public") {
            self.issues
                .insert(format!("owner-private-import:{}", path.join("::")));
        }
        let local = local_target(&self.module, path);
        if let Some(destination) = local.as_deref()
            && let (Some(source), Some(target)) = (feature(&self.module), feature(destination))
            && source != target
            && let Some(item) = destination.get(1)
            && item != "public"
            && (destination.len() > 2
                || (destination.len() == 2 && module_like(item))
                || adapter(item)
                || matches!(
                    item.as_str(),
                    "model" | "rules" | "domain" | "ports" | "commands" | "queries"
                ))
        {
            self.issues
                .insert(format!("feature-private-import:{}", path.join("::")));
        }
        let Some(layer) = self.layer else {
            return;
        };
        if matches!(
            first.as_str(),
            "axum"
                | "dioxus"
                | "http"
                | "hyper"
                | "postgres"
                | "tokio_postgres"
                | "tokio"
                | "sqlx"
                | "reqwest"
                | "openssl"
                | "lopdf"
                | "tower"
                | "tracing"
                | "rand"
                | "getrandom"
                | "uuid"
        ) || (first == "std"
            && path.get(1).is_some_and(|part| {
                matches!(part.as_str(), "env" | "fs" | "net" | "process" | "thread")
            }))
            || path.starts_with(&["std".to_owned(), "time".to_owned(), "SystemTime".to_owned()])
        {
            self.issues
                .insert(format!("portable-core-effect:{}", path.join("::")));
        }
        if matches!(first.as_str(), "time" | "chrono")
            && path
                .last()
                .is_some_and(|part| matches!(part.as_str(), "now" | "now_utc" | "now_local"))
        {
            self.issues
                .insert(format!("portable-core-clock:{}", path.join("::")));
        }
        if path.len() == 2
            && first == "serde_json"
            && path.get(1).is_some_and(|name| {
                matches!(
                    name.as_str(),
                    "from_reader" | "to_writer" | "to_writer_pretty"
                )
            })
        {
            self.issues
                .insert(format!("portable-core-effect:{}", path.join("::")));
        }
        if let Some(target) = local.as_deref() {
            let base = if feature(target).is_some() || target.first().is_some_and(|s| s == "shared")
            {
                1
            } else {
                0
            };
            let role = target.get(base);
            let root_public = base == 0 && role.is_some_and(|name| name == "public");
            let public_contract = !root_public && role.is_some_and(|name| name == "public");
            let adapter_target = target.iter().skip(base).any(|part| adapter(part));
            if root_public {
                self.issues
                    .insert(format!("inward-layer-violation:{}", path.join("::")));
            } else if !public_contract
                && (adapter_target
                    || (layer == "domain"
                        && (role.is_some_and(|name| {
                            matches!(
                                name.as_str(),
                                "application" | "commands" | "queries" | "ports"
                            )
                        }) || (feature(target).is_some()
                            && target.len() >= 2
                            && (target.len() > 2 || role.is_some_and(|name| module_like(name)))
                            && portable_layer(target) == Some("application")))))
            {
                self.issues
                    .insert(format!("inward-layer-violation:{}", path.join("::")));
            }
        }
        if owner_server(first)
            && first != "erpx_platform_shared_server"
            && !pure_platform_json(path)
        {
            self.issues.insert(format!(
                "portable-cross-owner-contract-required:{}",
                path.join("::")
            ));
        }
    }
}

impl<'ast> Visit<'ast> for BoundaryVisitor {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if test_item(&item.attrs) {
            return;
        }
        let previous = self.layer;
        self.module.push(item.ident.to_string());
        self.layer = portable_layer(&self.module);
        syn::visit::visit_item_mod(self, item);
        self.module.pop();
        self.layer = previous;
    }
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if test_item(&item.attrs) {
            return;
        }
        syn::visit::visit_item_fn(self, item);
    }
    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if test_item(&item.attrs) {
            return;
        }
        syn::visit::visit_impl_item_fn(self, item);
    }
    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        if test_item(&item.attrs) {
            return;
        }
        syn::visit::visit_item_impl(self, item);
    }
    fn visit_item_trait(&mut self, item: &'ast syn::ItemTrait) {
        if test_item(&item.attrs) {
            return;
        }
        syn::visit::visit_item_trait(self, item);
    }
    fn visit_item_struct(&mut self, item: &'ast syn::ItemStruct) {
        if test_item(&item.attrs) {
            return;
        }
        syn::visit::visit_item_struct(self, item);
    }
    fn visit_item_enum(&mut self, item: &'ast syn::ItemEnum) {
        if test_item(&item.attrs) {
            return;
        }
        syn::visit::visit_item_enum(self, item);
    }
    fn visit_item_const(&mut self, item: &'ast syn::ItemConst) {
        if test_item(&item.attrs) {
            return;
        }
        syn::visit::visit_item_const(self, item);
    }
    fn visit_item_static(&mut self, item: &'ast syn::ItemStatic) {
        if test_item(&item.attrs) {
            return;
        }
        syn::visit::visit_item_static(self, item);
    }
    fn visit_item_type(&mut self, item: &'ast syn::ItemType) {
        if test_item(&item.attrs) {
            return;
        }
        syn::visit::visit_item_type(self, item);
    }
    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        if test_item(&item.attrs) {
            return;
        }
        let mut imports = Vec::new();
        paths(&item.tree, Vec::new(), &mut imports);
        for path in imports {
            self.inspect_path(&path);
        }
        syn::visit::visit_item_use(self, item);
    }
    fn visit_path(&mut self, path: &'ast syn::Path) {
        self.inspect_path(
            &path
                .segments
                .iter()
                .map(|part| part.ident.to_string())
                .collect::<Vec<_>>(),
        );
        syn::visit::visit_path(self, path);
    }
    fn visit_macro(&mut self, item: &'ast syn::Macro) {
        if self.layer.is_some() {
            let name = item
                .path
                .segments
                .iter()
                .map(|segment| segment.ident.to_string())
                .collect::<Vec<_>>()
                .join("::");
            let tokens = item.tokens.to_string();
            for path in macro_token_paths(&tokens) {
                self.inspect_path(&path);
            }
            for (nested, _) in macro_token_names(&tokens) {
                if matches!(
                    nested.as_str(),
                    "env" | "option_env" | "include" | "include_str" | "include_bytes"
                ) {
                    self.issues.insert(format!(
                        "portable-core-macro-argument-effect:{name}:{nested}"
                    ));
                }
            }
            let pure_format_description = name == "time::macros::format_description"
                && syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated
                    .parse2(item.tokens.clone())
                    .is_ok_and(|arguments| {
                        arguments.len() == 1
                            && matches!(
                                arguments.first(),
                                Some(syn::Expr::Lit(literal)) if matches!(literal.lit, syn::Lit::Str(_))
                            )
                    });
            if !matches!(
                name.as_str(),
                "format"
                    | "write"
                    | "writeln"
                    | "vec"
                    | "matches"
                    | "assert"
                    | "assert_eq"
                    | "assert_ne"
                    | "debug_assert"
                    | "debug_assert_eq"
                    | "debug_assert_ne"
                    | "panic"
                    | "unreachable"
                    | "json"
                    | "serde_json::json"
                    | "format_description"
            ) && !pure_format_description
            {
                self.issues
                    .insert(format!("portable-core-macro-not-approved:{name}"));
            } else if name == "matches" {
                match syn::parse2::<MatchArguments>(item.tokens.clone()) {
                    Ok(arguments) => {
                        self.visit_expr(&arguments.expression);
                        self.visit_pat(&arguments.pattern);
                        if let Some(guard) = arguments.guard {
                            self.visit_expr(&guard);
                        }
                    }
                    Err(_) => {
                        self.issues
                            .insert("portable-core-macro-arguments-unexamined:matches".to_owned());
                    }
                }
            } else if let Ok(arguments) =
                syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated
                    .parse2(item.tokens.clone())
            {
                for argument in arguments {
                    self.visit_expr(&argument);
                }
            } else if matches!(
                name.as_str(),
                "json" | "serde_json::json" | "format_description"
            ) {
                if let Some(effect) = json_argument_effect(&item.tokens.to_string()) {
                    self.issues.insert(format!(
                        "portable-core-macro-argument-effect:{name}:{effect}"
                    ));
                }
            } else if name == "vec" {
                match syn::parse_str::<syn::Expr>(&format!("[{}]", item.tokens)) {
                    Ok(expression) => self.visit_expr(&expression),
                    Err(_) => {
                        self.issues
                            .insert("portable-core-macro-arguments-unexamined:vec".to_owned());
                    }
                }
            } else {
                self.issues
                    .insert(format!("portable-core-macro-arguments-unexamined:{name}"));
            }
        }
        syn::visit::visit_macro(self, item);
    }
    fn visit_attribute(&mut self, attribute: &'ast syn::Attribute) {
        if self.layer.is_some() && attribute.path().is_ident("path") {
            self.issues.insert("portable-core-path-override".to_owned());
        }
        if self.layer.is_some()
            && attribute.path().is_ident("cfg_attr")
            && !examined_contract_attribute(attribute)
        {
            self.issues
                .insert("portable-core-conditional-attribute-unexamined".to_owned());
        }
        syn::visit::visit_attribute(self, attribute);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum UiKind {
    Feature,
    Transitional,
    Adapter,
    Composition,
}

fn http_port_name(name: &str) -> bool {
    name.len() > 8 && name.starts_with("Http") && name.ends_with("Port")
}

fn exact_http_use(item: &syn::ItemUse) -> Option<String> {
    if !matches!(item.vis, Visibility::Public(_)) {
        return None;
    }
    let syn::UseTree::Path(crate_path) = &item.tree else {
        return None;
    };
    if crate_path.ident != "crate" {
        return None;
    }
    let syn::UseTree::Path(port_path) = &*crate_path.tree else {
        return None;
    };
    if port_path.ident != "port" {
        return None;
    }
    let syn::UseTree::Name(name) = &*port_path.tree else {
        return None;
    };
    let name = name.ident.to_string();
    http_port_name(&name).then_some(name)
}

fn exact_http_type(item: &syn::ItemType) -> Option<String> {
    if !matches!(item.vis, Visibility::Public(_))
        || item.generics.where_clause.is_some()
        || item.generics.params.len() != 1
    {
        return None;
    }
    let syn::GenericParam::Type(param) = &item.generics.params[0] else {
        return None;
    };
    if !param.bounds.is_empty() || param.default.is_some() {
        return None;
    }
    let syn::Type::Path(ty) = &*item.ty else {
        return None;
    };
    if ty.qself.is_some()
        || ty.path.leading_colon.is_some()
        || ty.path.segments.len() != 3
        || ty.path.segments[0].ident != "crate"
        || ty.path.segments[1].ident != "port"
        || !http_port_name(&ty.path.segments[2].ident.to_string())
    {
        return None;
    }
    let syn::PathArguments::AngleBracketed(args) = &ty.path.segments[2].arguments else {
        return None;
    };
    if args.colon2_token.is_some() || args.args.len() != 1 {
        return None;
    }
    let syn::GenericArgument::Type(syn::Type::Path(arg)) = &args.args[0] else {
        return None;
    };
    if arg.qself.is_some()
        || arg.path.leading_colon.is_some()
        || arg.path.segments.len() != 1
        || arg.path.segments[0].ident.to_string() != param.ident.to_string()
        || !arg.path.segments[0].arguments.is_empty()
    {
        return None;
    }
    Some(item.ident.to_string())
}

fn collect_http_use(tree: &syn::UseTree, edges: &mut Vec<(String, String)>) {
    match tree {
        syn::UseTree::Path(path) => collect_http_use(&path.tree, edges),
        syn::UseTree::Name(name) => {
            let binding = name.ident.to_string();
            edges.push((binding.clone(), binding));
        }
        syn::UseTree::Rename(rename) => {
            edges.push((rename.rename.to_string(), rename.ident.to_string()));
        }
        syn::UseTree::Glob(_) => {}
        syn::UseTree::Group(group) => {
            for item in &group.items {
                collect_http_use(item, edges);
            }
        }
    }
}

struct HttpAliases {
    names: BTreeSet<String>,
    edges: Vec<(String, String)>,
}

impl HttpAliases {
    fn resolve(&mut self) {
        for _ in 0..=self.edges.len() {
            let mut changed = false;
            for (binding, target) in &self.edges {
                if (http_port_name(target) || self.names.contains(target))
                    && self.names.insert(binding.clone())
                {
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
    }
}

impl<'ast> Visit<'ast> for HttpAliases {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !test_item(&item.attrs) {
            syn::visit::visit_item_mod(self, item);
        }
    }
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !test_item(&item.attrs) {
            syn::visit::visit_item_fn(self, item);
        }
    }
    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if !test_item(&item.attrs) {
            syn::visit::visit_impl_item_fn(self, item);
        }
    }
    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        if !test_item(&item.attrs) {
            collect_http_use(&item.tree, &mut self.edges);
        }
        syn::visit::visit_item_use(self, item);
    }
    fn visit_item_type(&mut self, item: &'ast syn::ItemType) {
        if !test_item(&item.attrs) && let Some(name) = type_last_name(&item.ty) {
            self.edges.push((item.ident.to_string(), name));
        }
        syn::visit::visit_item_type(self, item);
    }
}

fn typed_value(path: &[String]) -> bool {
    path.first().is_some_and(|name| name == "port")
        && path.len() == 3
        && path[1].starts_with(|c: char| c.is_ascii_uppercase())
        && (path[2] == "default" || path[2].starts_with(|c: char| c.is_ascii_uppercase()))
}

fn ui_private_segment(name: &str) -> bool {
    matches!(
        name,
        "model"
            | "rules"
            | "http"
            | "adapters"
            | "adapter"
            | "postgres"
            | "internal"
            | "private"
            | "impls"
            | "jobs"
    )
}

fn ui_crate_product(first: &str) -> Option<String> {
    let rest = first.strip_prefix("erpx_")?;
    if let Some(index) = rest.find("_product_ui") {
        let product = &rest[..index];
        return (!product.is_empty()).then(|| product.to_owned());
    }
    if let Some(product) = rest.strip_suffix("_ui_dioxus") {
        return (!product.is_empty()).then(|| product.to_owned());
    }
    rest.strip_suffix("_ui")
        .filter(|product| !product.is_empty())
        .map(str::to_owned)
}

fn type_last_name(ty: &syn::Type) -> Option<String> {
    let syn::Type::Path(path) = ty else {
        return None;
    };
    path.path
        .segments
        .last()
        .map(|segment| segment.ident.to_string())
}

fn bound_has_transport(generics: &syn::Generics) -> bool {
    let bounded = |bounds: &syn::punctuated::Punctuated<syn::TypeParamBound, syn::Token![+]>| {
        bounds.iter().any(|bound| {
            matches!(bound, syn::TypeParamBound::Trait(trait_bound)
                if trait_bound.path.segments.iter().any(|segment| segment.ident == "Transport"))
        })
    };
    let in_params = generics
        .params
        .iter()
        .any(|param| matches!(param, syn::GenericParam::Type(param) if bounded(&param.bounds)));
    let in_where = generics.where_clause.as_ref().is_some_and(|clause| {
        clause
            .predicates
            .iter()
            .any(|pred| matches!(pred, syn::WherePredicate::Type(pred) if bounded(&pred.bounds)))
    });
    in_params || in_where
}

struct UiSurface {
    found: bool,
}

impl<'ast> Visit<'ast> for UiSurface {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if !test_item(&item.attrs) {
            syn::visit::visit_item_mod(self, item);
        }
    }
    fn visit_item_struct(&mut self, item: &'ast syn::ItemStruct) {
        if !test_item(&item.attrs) && http_port_name(&item.ident.to_string()) {
            self.found = true;
        }
        syn::visit::visit_item_struct(self, item);
    }
    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        if !test_item(&item.attrs)
            && type_last_name(&item.self_ty).is_some_and(|name| http_port_name(&name))
        {
            self.found = true;
        }
        syn::visit::visit_item_impl(self, item);
    }
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if !test_item(&item.attrs) && bound_has_transport(&item.sig.generics) {
            self.found = true;
        }
        syn::visit::visit_item_fn(self, item);
    }
    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if !test_item(&item.attrs) && bound_has_transport(&item.sig.generics) {
            self.found = true;
        }
        syn::visit::visit_impl_item_fn(self, item);
    }
}

struct UiVisitor {
    module: Vec<String>,
    kind: UiKind,
    product: Option<String>,
    own: Option<String>,
    surface: bool,
    aliases: BTreeSet<String>,
    adapter_depth: usize,
    issues: BTreeSet<String>,
}

impl UiVisitor {
    fn inspect_path(&mut self, path: &[String]) {
        let Some(first) = path.first() else {
            return;
        };
        let joined = path.join("::");
        if owner_server(first) && path.get(1).map(String::as_str) != Some("public") {
            self.issues
                .insert(format!("ui-cross-product-private:{joined}"));
        }
        if let Some(product) = ui_crate_product(first)
            && self.product.as_deref() != Some(product.as_str())
            && path.get(1).map(String::as_str) != Some("public")
        {
            self.issues
                .insert(format!("ui-cross-product-private:{joined}"));
        }
        if matches!(self.kind, UiKind::Adapter | UiKind::Composition) {
            return;
        }
        let direct_effect = matches!(
            first.as_str(),
            "reqwest"
                | "hyper"
                | "tokio"
                | "axum"
                | "sqlx"
                | "gloo"
                | "gloo_net"
                | "gloo_timers"
                | "postgres"
                | "tokio_postgres"
        ) || (first == "std"
            && path
                .get(1)
                .is_some_and(|part| matches!(part.as_str(), "net" | "fs" | "env" | "process")));
        if direct_effect {
            self.issues.insert(format!("ui-direct-effect:{joined}"));
            return;
        }
        if let Some(local) = local_target(&self.module, path) {
            if local.first().is_some_and(|part| part == "port")
                && local.len() > 2
                && !typed_value(&local)
            {
                self.issues
                    .insert(format!("ui-adapter-private-import:{joined}"));
            } else if self.kind == UiKind::Feature
                && local
                    .iter()
                    .any(|part| matches!(part.as_str(), "screens" | "routes" | "pages"))
            {
                self.issues.insert(format!("ui-upward-coupling:{joined}"));
            } else if self.kind == UiKind::Feature
                && let (Some(own), Some(target)) = (self.own.as_deref(), local.first())
                && !matches!(target.as_str(), "port" | "public" | "shared")
                && target.as_str() != own
                && local.get(1).is_some_and(|item| item.as_str() != "public")
                && (local.len() > 2 || local.get(1).is_some_and(|item| ui_private_segment(item)))
            {
                self.issues
                    .insert(format!("ui-cross-feature-private:{joined}"));
            }
        }
        if self.kind == UiKind::Feature && self.adapter_depth == 0 && !self.surface {
            if (first == "erpx_client" || path.len() == 1)
                && path
                    .iter()
                    .any(|part| matches!(part.as_str(), "Transport" | "TransportResponse"))
            {
                self.issues.insert(format!("ui-direct-transport:{joined}"));
            }
            if path
                .iter()
                .any(|part| http_port_name(part) || self.aliases.contains(part))
            {
                self.issues.insert(format!("ui-direct-http-port:{joined}"));
            }
        }
    }
}

impl<'ast> Visit<'ast> for UiVisitor {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if test_item(&item.attrs) {
            return;
        }
        let name = item.ident.to_string();
        let adapter_mod = matches!(name.as_str(), "adapters" | "adapter" | "http" | "port")
            || name.ends_with("_port");
        if adapter_mod {
            self.adapter_depth += 1;
        }
        self.module.push(name);
        syn::visit::visit_item_mod(self, item);
        self.module.pop();
        if adapter_mod {
            self.adapter_depth -= 1;
        }
    }
    fn visit_item_struct(&mut self, item: &'ast syn::ItemStruct) {
        if test_item(&item.attrs) {
            return;
        }
        let adapter = http_port_name(&item.ident.to_string());
        if adapter {
            self.adapter_depth += 1;
        }
        syn::visit::visit_item_struct(self, item);
        if adapter {
            self.adapter_depth -= 1;
        }
    }
    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        if test_item(&item.attrs) {
            return;
        }
        let adapter = type_last_name(&item.self_ty).is_some_and(|name| http_port_name(&name));
        if adapter {
            self.adapter_depth += 1;
        }
        syn::visit::visit_item_impl(self, item);
        if adapter {
            self.adapter_depth -= 1;
        }
    }
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if test_item(&item.attrs) {
            return;
        }
        let adapter = bound_has_transport(&item.sig.generics);
        if adapter {
            self.adapter_depth += 1;
        }
        syn::visit::visit_item_fn(self, item);
        if adapter {
            self.adapter_depth -= 1;
        }
    }
    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if test_item(&item.attrs) {
            return;
        }
        let adapter = bound_has_transport(&item.sig.generics);
        if adapter {
            self.adapter_depth += 1;
        }
        syn::visit::visit_impl_item_fn(self, item);
        if adapter {
            self.adapter_depth -= 1;
        }
    }
    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        if test_item(&item.attrs) {
            return;
        }
        if exact_http_use(item).is_some() {
            return;
        }
        let mut imports = Vec::new();
        paths(&item.tree, Vec::new(), &mut imports);
        for path in imports {
            self.inspect_path(&path);
        }
        syn::visit::visit_item_use(self, item);
    }
    fn visit_item_type(&mut self, item: &'ast syn::ItemType) {
        if test_item(&item.attrs) {
            return;
        }
        if exact_http_type(item).is_some() {
            return;
        }
        syn::visit::visit_item_type(self, item);
    }
    fn visit_path(&mut self, path: &'ast syn::Path) {
        self.inspect_path(
            &path
                .segments
                .iter()
                .map(|part| part.ident.to_string())
                .collect::<Vec<_>>(),
        );
        syn::visit::visit_path(self, path);
    }
    fn visit_macro(&mut self, item: &'ast syn::Macro) {
        if matches!(self.kind, UiKind::Feature | UiKind::Transitional) {
            let name = item
                .path
                .segments
                .last()
                .map(|segment| segment.ident.to_string())
                .unwrap_or_default();
            let tokens = item.tokens.to_string();
            match name.as_str() {
                "matches" => match syn::parse2::<MatchArguments>(item.tokens.clone()) {
                    Ok(arguments) => {
                        self.visit_expr(&arguments.expression);
                        self.visit_pat(&arguments.pattern);
                        if let Some(guard) = arguments.guard {
                            self.visit_expr(&guard);
                        }
                    }
                    Err(_) => {
                        self.issues.insert("ui-direct-effect:matches".to_owned());
                    }
                },
                "concat" => {
                    if !concat_css_assets(&tokens) {
                        self.issues.insert("ui-direct-effect:concat".to_owned());
                        if let Ok(arguments) = syn::punctuated::Punctuated::<
                            syn::Expr,
                            syn::Token![,],
                        >::parse_terminated
                            .parse2(item.tokens.clone())
                        {
                            for argument in arguments {
                                self.visit_expr(&argument);
                            }
                        }
                    }
                }
                "include_str" => {
                    if !css_include_literal(&tokens) {
                        self.issues
                            .insert("ui-direct-effect:include_str".to_owned());
                    }
                }
                "env" | "option_env" | "include" | "include_bytes" => {
                    self.issues.insert(format!("ui-direct-effect:{name}"));
                }
                _ => {
                    if let Ok(arguments) =
                        syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated
                            .parse2(item.tokens.clone())
                    {
                        for argument in arguments {
                            self.visit_expr(&argument);
                        }
                    }
                }
            }
            for path in macro_token_paths(&tokens) {
                self.inspect_path(&path);
            }
            for (nested, argument) in macro_token_names(&tokens) {
                let style_asset =
                    nested == "include_str" && argument.as_deref().is_some_and(css_asset_path);
                if !style_asset
                    && matches!(
                        nested.as_str(),
                        "env" | "option_env" | "include" | "include_str" | "include_bytes"
                    )
                {
                    self.issues.insert(format!("ui-direct-effect:{nested}"));
                }
            }
        }
        syn::visit::visit_macro(self, item);
    }
}

fn ui_layout(relative: &str) -> (UiKind, Vec<String>, Option<String>) {
    let segments: Vec<String> = relative.split('/').map(str::to_owned).collect();
    let src = segments.iter().rposition(|part| part == "src");
    let (product, after) = match src {
        Some(index) if index >= 2 && matches!(segments[index - 1].as_str(), "ui" | "ui-dioxus") => {
            (
                Some(segments[index - 2].clone()),
                segments[index + 1..].to_vec(),
            )
        }
        Some(index) => (None, segments[index + 1..].to_vec()),
        None => (None, segments.clone()),
    };
    let stem = after
        .last()
        .map(|part| part.trim_end_matches(".rs").to_owned())
        .unwrap_or_default();
    let dirs: Vec<String> = after[..after.len().saturating_sub(1)].to_vec();
    let kind = if stem == "lib" || stem == "main" || stem == "compose" {
        UiKind::Composition
    } else if stem == "port" || stem.ends_with("_port") || dirs.iter().any(|part| part == "port") {
        UiKind::Adapter
    } else if stem == "screens"
        || stem == "routes"
        || dirs
            .iter()
            .any(|part| matches!(part.as_str(), "pages" | "screens"))
    {
        UiKind::Transitional
    } else {
        UiKind::Feature
    };
    let mut module: Vec<String> = after
        .iter()
        .enumerate()
        .map(|(index, part)| {
            if index + 1 == after.len() {
                part.trim_end_matches(".rs").to_owned()
            } else {
                part.clone()
            }
        })
        .collect();
    if module.last().is_some_and(|part| part == "mod") {
        module.pop();
    }
    if stem == "lib" && module.len() <= 1 {
        module.clear();
    }
    (kind, module, product)
}

pub fn inspect_ui_source(source: &str, relative: &str) -> Result<Vec<String>, String> {
    let tree = syn::parse_file(source)
        .map_err(|error| format!("RUST_ARCHITECTURE_PARSE:{relative}:{error}"))?;
    let (kind, module, product) = ui_layout(relative);
    let mut surface = UiSurface { found: false };
    surface.visit_file(&tree);
    let mut aliases = HttpAliases {
        names: BTreeSet::new(),
        edges: Vec::new(),
    };
    aliases.visit_file(&tree);
    aliases.resolve();
    let own = module.first().cloned();
    let mut visitor = UiVisitor {
        module,
        kind,
        product,
        own,
        surface: surface.found,
        aliases: aliases.names,
        adapter_depth: 0,
        issues: BTreeSet::new(),
    };
    visitor.visit_file(&tree);
    Ok(visitor.issues.into_iter().collect())
}

fn join_rel(base: &Path, relative: &str) -> std::path::PathBuf {
    let mut joined = base.to_path_buf();
    for part in relative.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                joined.pop();
            }
            part => joined.push(part),
        }
    }
    joined
}

fn mod_path_attr(attributes: &[syn::Attribute]) -> Option<String> {
    attributes.iter().find_map(|attribute| {
        if !attribute.path().is_ident("path") {
            return None;
        }
        let syn::Meta::NameValue(value) = &attribute.meta else {
            return None;
        };
        let syn::Expr::Lit(literal) = &value.value else {
            return None;
        };
        let syn::Lit::Str(literal) = &literal.lit else {
            return None;
        };
        Some(literal.value())
    })
}

fn cfg_attr_paths(attributes: &[syn::Attribute]) -> Vec<(String, String)> {
    let mut output = Vec::new();
    for attribute in attributes {
        if !attribute.path().is_ident("cfg_attr") {
            continue;
        }
        let syn::Meta::List(list) = &attribute.meta else {
            continue;
        };
        let parts = split_cfg_args(&list.tokens.to_string());
        if parts.len() < 2 {
            continue;
        }
        let cfg: String = parts[0]
            .chars()
            .filter(|character| !character.is_whitespace())
            .collect();
        for part in &parts[1..] {
            let compact: String = part
                .chars()
                .filter(|character| !character.is_whitespace())
                .collect();
            if let Some(value) = compact.strip_prefix("path=")
                && let Ok(literal) = syn::parse_str::<syn::LitStr>(value)
            {
                output.push((cfg.clone(), literal.value()));
            }
        }
    }
    output
}

fn manifest_root_files(
    root: &Path,
    known: &BTreeSet<std::path::PathBuf>,
) -> Vec<std::path::PathBuf> {
    let crate_dir = root.parent().unwrap_or(root);
    let Ok(text) = fs::read_to_string(crate_dir.join("Cargo.toml")) else {
        return Vec::new();
    };
    let mut output = Vec::new();
    let mut target = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            target = line == "[lib]" || line == "[[bin]]";
            continue;
        }
        if !target {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() != "path" {
            continue;
        }
        let Some(start) = value.find('"') else {
            continue;
        };
        let Some(end) = value[start + 1..].find('"') else {
            continue;
        };
        let candidate = join_rel(crate_dir, &value[start + 1..start + 1 + end]);
        if known.contains(&candidate) {
            output.push(candidate);
        }
    }
    output
}

fn collect_mod_edges(
    items: &[syn::Item],
    file: &Path,
    inline: &[String],
    inherited_test: bool,
    known: &BTreeSet<std::path::PathBuf>,
    edges: &mut Vec<(std::path::PathBuf, std::path::PathBuf, bool)>,
) {
    let parent = file.parent().unwrap_or(Path::new(""));
    let stem = file
        .file_stem()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut decl_dir = if stem == "lib" || stem == "main" || stem == "mod" {
        parent.to_path_buf()
    } else {
        parent.join(&stem)
    };
    for part in inline {
        decl_dir.push(part);
    }
    for item in items {
        let syn::Item::Mod(module) = item else {
            continue;
        };
        let test = inherited_test || test_only(&module.attrs);
        let name = module.ident.to_string();
        if let Some((_, nested)) = &module.content {
            let mut inner = inline.to_vec();
            inner.push(name);
            collect_mod_edges(nested, file, &inner, test, known, edges);
            continue;
        }
        let plain_path = mod_path_attr(&module.attrs);
        let conditional_paths = cfg_attr_paths(&module.attrs);
        if plain_path.is_none() && conditional_paths.is_empty() {
            let mut candidates = Vec::new();
            candidates.push(decl_dir.join(format!("{name}.rs")));
            candidates.push(decl_dir.join(&name).join("mod.rs"));
            if let Some(target) = candidates
                .into_iter()
                .find(|candidate| known.contains(candidate))
            {
                edges.push((file.to_path_buf(), target, test));
            }
            continue;
        }
        let mut path_base = parent.to_path_buf();
        for part in inline {
            path_base.push(part);
        }
        if let Some(path) = plain_path {
            let target = join_rel(&path_base, &path);
            if known.contains(&target) {
                edges.push((file.to_path_buf(), target, test));
            }
        } else {
            let mut candidates = Vec::new();
            candidates.push(decl_dir.join(format!("{name}.rs")));
            candidates.push(decl_dir.join(&name).join("mod.rs"));
            if let Some(target) = candidates
                .into_iter()
                .find(|candidate| known.contains(candidate))
            {
                edges.push((file.to_path_buf(), target, test));
            }
        }
        for (cfg, path) in conditional_paths {
            let target = join_rel(&path_base, &path);
            if known.contains(&target) {
                let conditional_test = cfg_is_test_only(&cfg);
                edges.push((file.to_path_buf(), target, test || conditional_test));
            }
        }
    }
}

fn test_only_ui_files(root: &Path, files: &[std::path::PathBuf]) -> BTreeSet<std::path::PathBuf> {
    let known: BTreeSet<std::path::PathBuf> = files.iter().cloned().collect();
    let mut edges = Vec::new();
    for file in files {
        let Ok(source) = fs::read_to_string(file) else {
            continue;
        };
        let Ok(tree) = syn::parse_file(&source) else {
            continue;
        };
        collect_mod_edges(&tree.items, file, &[], false, &known, &mut edges);
    }
    let bin = root.join("bin");
    let roots: Vec<std::path::PathBuf> = files
        .iter()
        .filter(|file| {
            let parent = file.parent();
            let name = file
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            (parent == Some(root) && matches!(name.as_str(), "lib.rs" | "main.rs"))
                || (parent == Some(bin.as_path())
                    && file.extension().is_some_and(|extension| extension == "rs"))
                || (parent.is_some_and(|parent| parent.parent() == Some(bin.as_path()))
                    && name == "main.rs")
        })
        .cloned()
        .collect();
    let mut roots = roots;
    for candidate in manifest_root_files(root, &known) {
        if !roots.contains(&candidate) {
            roots.push(candidate);
        }
    }
    if roots.is_empty() {
        return BTreeSet::new();
    }
    let reachable = |include_test: bool| {
        let mut seen: BTreeSet<std::path::PathBuf> = roots.iter().cloned().collect();
        let mut pending: Vec<std::path::PathBuf> = roots.clone();
        while let Some(from) = pending.pop() {
            for (source, target, test) in &edges {
                if source == &from && (include_test || !test) && seen.insert(target.clone()) {
                    pending.push(target.clone());
                }
            }
        }
        seen
    };
    reachable(true)
        .difference(&reachable(false))
        .cloned()
        .collect()
}

pub fn inspect_ui_crate(directory: &Path) -> Result<Vec<String>, String> {
    let root = directory.join("src");
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let layout = directory
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let product = directory
        .parent()
        .and_then(|parent| parent.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut files = Vec::new();
    let mut pending_dirs = vec![root.clone()];
    while let Some(directory) = pending_dirs.pop() {
        for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
            let path = entry.map_err(|error| error.to_string())?.path();
            if path.is_dir() {
                pending_dirs.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path);
            }
        }
    }
    let test_only_files = test_only_ui_files(&root, &files);
    let mut issues = Vec::new();
    for path in &files {
        if test_only_files.contains(path) {
            continue;
        }
        let relative = path
            .strip_prefix(&root)
            .map_err(|error| error.to_string())?
            .to_string_lossy();
        let spanned = if product.is_empty() || layout.is_empty() {
            format!("src/{relative}")
        } else {
            format!("{product}/{layout}/src/{relative}")
        };
        let source = fs::read_to_string(path).map_err(|error| error.to_string())?;
        issues.extend(
            inspect_ui_source(&source, &spanned)?
                .into_iter()
                .map(|issue| format!("{}:{issue}", path.display())),
        );
    }
    Ok(issues)
}

pub fn inspect_source(source: &str, relative: &str) -> Result<Vec<String>, String> {
    let tree = syn::parse_file(source)
        .map_err(|error| format!("RUST_ARCHITECTURE_PARSE:{relative}:{error}"))?;
    let module = relative
        .trim_end_matches(".rs")
        .trim_end_matches("/mod")
        .split('/')
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let module = if relative == "lib.rs" {
        Vec::new()
    } else {
        module
    };
    let layer = portable_layer(&module);
    let mut visitor = BoundaryVisitor {
        module,
        layer,
        issues: BTreeSet::new(),
    };
    visitor.visit_file(&tree);
    if relative == "lib.rs" {
        for item in &tree.items {
            match item {
                syn::Item::Mod(module)
                    if matches!(module.vis, Visibility::Public(_)) && module.ident != "public" =>
                {
                    visitor
                        .issues
                        .insert(format!("owner-root-export:{}", module.ident));
                }
                syn::Item::Use(item) if matches!(item.vis, Visibility::Public(_)) => {
                    visitor.issues.insert("owner-root-reexport".to_owned());
                }
                syn::Item::Fn(item) if matches!(item.vis, Visibility::Public(_)) => {
                    visitor
                        .issues
                        .insert("owner-root-function-export".to_owned());
                }
                syn::Item::Struct(item) if matches!(item.vis, Visibility::Public(_)) => {
                    visitor.issues.insert("owner-root-type-export".to_owned());
                }
                syn::Item::Enum(item) if matches!(item.vis, Visibility::Public(_)) => {
                    visitor.issues.insert("owner-root-type-export".to_owned());
                }
                syn::Item::Trait(item) if matches!(item.vis, Visibility::Public(_)) => {
                    visitor.issues.insert("owner-root-type-export".to_owned());
                }
                syn::Item::Type(item) if matches!(item.vis, Visibility::Public(_)) => {
                    visitor.issues.insert("owner-root-type-export".to_owned());
                }
                syn::Item::Const(item) if matches!(item.vis, Visibility::Public(_)) => {
                    visitor.issues.insert("owner-root-value-export".to_owned());
                }
                syn::Item::Static(item) if matches!(item.vis, Visibility::Public(_)) => {
                    visitor.issues.insert("owner-root-value-export".to_owned());
                }
                _ => {}
            }
        }
        if !tree.items.iter().any(|item| matches!(item, syn::Item::Mod(module) if module.ident == "public" && matches!(module.vis, Visibility::Public(_)))) { visitor.issues.insert("owner-public-facade-required".to_owned()); }
    }
    Ok(visitor.issues.into_iter().collect())
}

pub fn inspect_crate(directory: &Path) -> Result<Vec<String>, String> {
    let root = directory.join("src");
    let mut pending = vec![root.clone()];
    let mut issues = Vec::new();
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory).map_err(|error| error.to_string())? {
            let path = entry.map_err(|error| error.to_string())?.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                let relative = path
                    .strip_prefix(&root)
                    .map_err(|error| error.to_string())?
                    .to_string_lossy();
                let source = fs::read_to_string(&path).map_err(|error| error.to_string())?;
                issues.extend(
                    inspect_source(&source, &relative)?
                        .into_iter()
                        .map(|issue| format!("{}:{issue}", path.display())),
                );
            }
        }
    }
    Ok(issues)
}

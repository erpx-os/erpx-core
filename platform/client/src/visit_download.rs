use sha2::{Digest, Sha256};

fn id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 256
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub fn destination(origin: &str, slug: &str, id: &str, href: &str) -> Option<String> {
    if !crate::http::field_service_upload_origin_ok(slug, origin) || slug == "local" || !id_ok(id)
    {
        return None;
    }
    let path = format!(
        "/api/v1/holdings/{slug}/field-service/attachment-links/{id}/content?variant=original"
    );
    let url = format!("{origin}{path}");
    (href == path || href == url).then_some(url)
}

pub fn suffix(media: &str) -> Option<&'static str> {
    match media {
        "application/pdf" => Some("pdf"),
        "image/jpeg" => Some("jpg"),
        "image/png" => Some("png"),
        "image/webp" => Some("webp"),
        "image/heic" => Some("heic"),
        "image/heif" => Some("heif"),
        _ => None,
    }
}

pub fn verified(bytes: &[u8], length: usize, digest: &str) -> bool {
    bytes.len() == length && length > 0 && hex::encode(Sha256::digest(bytes)) == digest
}

pub fn file_name(id: &str, media: &str) -> Option<String> {
    if !id_ok(id) {
        return None;
    }
    Some(format!("visit-{id}.{}", suffix(media)?))
}

pub fn headers_ok(
    headers: &[(String, String)],
    media: &str,
    length: usize,
) -> Option<String> {
    fn one<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        let mut found = headers
            .iter()
            .filter(|(key, _)| key.eq_ignore_ascii_case(name));
        match (found.next(), found.next()) {
            (Some((_, value)), None) => Some(value.as_str()),
            _ => None,
        }
    }
    if headers
        .iter()
        .any(|(key, _)| key.eq_ignore_ascii_case("content-encoding"))
    {
        return None;
    }
    if one(headers, "content-type")? != media
        || one(headers, "content-length")?.parse::<usize>().ok()? != length
        || !matches!(
            one(headers, "cache-control")?,
            "no-store" | "private, no-store"
        )
        || one(headers, "x-content-type-options")? != "nosniff"
        || !one(headers, "content-disposition")?
            .starts_with("attachment; filename*=UTF-8''")
    {
        return None;
    }
    let digest = one(headers, "x-erpx-checksum-sha256")?;
    (digest.len() == 64
        && digest
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
    .then(|| digest.to_owned())
}

#[cfg(all(not(target_arch = "wasm32"), target_os = "macos"))]
fn dir_from(explicit: Option<&str>, home: Option<&str>) -> Option<std::path::PathBuf> {
    let candidate = match explicit.filter(|value| !value.is_empty()) {
        Some(value) => std::path::PathBuf::from(value),
        None => {
            let mut dir = std::path::PathBuf::from(home.filter(|value| !value.is_empty())?);
            dir.push("Downloads");
            dir
        }
    };
    if !candidate.is_absolute() {
        return None;
    }
    let dir = std::fs::canonicalize(&candidate).ok()?;
    dir.is_dir().then_some(dir)
}

#[cfg(all(not(target_arch = "wasm32"), target_os = "macos"))]
fn name_ok(name: &str) -> bool {
    use std::path::Component;
    !name.is_empty()
        && name.len() <= 255
        && name != "."
        && name != ".."
        && !name
            .chars()
            .any(|ch| ch == '/' || ch == '\\' || ch.is_control())
        && matches!(
            std::path::Path::new(name).components().next(),
            Some(Component::Normal(part)) if part == name
        )
        && std::path::Path::new(name).components().count() == 1
}

#[cfg(all(not(target_arch = "wasm32"), target_os = "macos"))]
fn write_new(dir: &std::path::Path, name: &str, bytes: &[u8]) -> bool {
    use std::io::Write;
    if !name_ok(name) || bytes.is_empty() || bytes.len() > 10 * 1024 * 1024 {
        return false;
    }
    let path = dir.join(name);
    if std::fs::symlink_metadata(&path).is_ok() {
        return false;
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = match options.open(&path) {
        Ok(file) => file,
        Err(_) => return false,
    };
    if file.write_all(bytes).is_err() || file.sync_all().is_err() {
        drop(file);
        let _ = std::fs::remove_file(&path);
        return false;
    }
    true
}

#[cfg(all(not(target_arch = "wasm32"), target_os = "macos"))]
pub fn save_bytes(name: &str, bytes: &[u8]) -> Option<String> {
    let explicit = std::env::var("ERPX_DOWNLOAD_DIR")
        .ok()
        .filter(|value| !value.is_empty());
    let home = std::env::var("HOME").ok().filter(|value| !value.is_empty());
    let overridden = explicit.is_some();
    let dir = dir_from(explicit.as_deref(), home.as_deref())?;
    write_new(&dir, name, bytes).then(|| {
        if overridden {
            dir.to_string_lossy().into_owned()
        } else {
            "Downloads".to_owned()
        }
    })
}

#[cfg(target_arch = "wasm32")]
pub async fn save_original(
    slug: &str,
    context: &crate::Context,
    actor: &str,
    id: &str,
    href: &str,
    media: &str,
    length: usize,
) -> Option<()> {
    use web_sys::wasm_bindgen::{JsCast, closure::Closure};
    let window = web_sys::window()?;
    let origin = window.origin();
    let url = destination(&origin, slug, id, href)?;
    let extension = suffix(media)?;
    if !(1..=10 * 1024 * 1024).contains(&length) || !crate::http::visit_actor_ok(actor) {
        return None;
    }
    let mut raw = context.headers();
    raw.push(("x-erpx-context-user".to_owned(), actor.to_owned()));
    let fields = crate::http::visit_scoped_headers(&raw)?;
    let headers = web_sys::Headers::new().ok()?;
    for (key, value) in fields {
        headers.set(&key, &value).ok()?;
    }
    let options = crate::http::visit_init();
    options.set_method("GET");
    options.set_headers_headers(&headers);
    let response = window
        .fetch_with_str_and_init(&url, &options)
        .await
        .ok()?
        .dyn_into::<web_sys::Response>()
        .ok()?;
    if response.status() != 200 || response.redirected() || response.url() != url {
        return None;
    }
    let fields = response.headers();
    let field = |key: &str| fields.get(key).ok().flatten();
    if field("content-type")? != media
        || field("content-length")?.parse::<usize>().ok()? != length
        || field("content-encoding").is_some()
        || !matches!(field("cache-control")?.as_str(), "no-store" | "private, no-store")
        || field("x-content-type-options")? != "nosniff"
        || !field("content-disposition")?.starts_with("attachment; filename*=UTF-8''")
    {
        return None;
    }
    let digest = field("x-erpx-checksum-sha256")?;
    let blob = response
        .blob()
        .ok()?
        .await
        .ok()?
        .dyn_into::<web_sys::Blob>()
        .ok()?;
    if blob.size() != length as f64 || blob.type_() != media {
        return None;
    }
    let data = web_sys::js_sys::Uint8Array::new(&blob.array_buffer().await.ok()?).to_vec();
    if !verified(&data, length, &digest) || window.origin() != origin {
        return None;
    }
    let anchor = window
        .document()?
        .create_element("a")
        .ok()?
        .dyn_into::<web_sys::HtmlAnchorElement>()
        .ok()?;
    anchor.set_download(&format!("visit-{id}.{extension}"));
    let handle = web_sys::Url::create_object_url_with_blob(&blob).ok()?;
    anchor.set_href(&handle);
    let release = handle.clone();
    let revoke = Closure::once_into_js(move || {
        let _ = web_sys::Url::revoke_object_url(&release);
    });
    if window
        .set_timeout_with_callback_and_timeout_and_arguments_0(revoke.unchecked_ref(), 1000)
        .is_err()
    {
        let _ = web_sys::Url::revoke_object_url(&handle);
        return None;
    }
    anchor.click();
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visit_content_destination_is_exact_and_holding_bound() {
        let origin = "https://acme.jesadakorn.com";
        let path =
            "/api/v1/holdings/acme/field-service/attachment-links/link-1/content?variant=original";
        let url = format!("{origin}{path}");
        assert_eq!(
            destination(origin, "acme", "link-1", path),
            Some(url.clone())
        );
        assert_eq!(destination(origin, "acme", "link-1", &url), Some(url));
        assert!(destination("https://northstar.jesadakorn.com", "acme", "link-1", path).is_none());
        assert!(destination(origin, "acme", "link-1", &format!("{path}&next=x")).is_none());
        assert!(
            destination(
                origin,
                "acme",
                "link-1",
                &format!("https://other.invalid{path}")
            )
            .is_none()
        );
        for id in ["..", "%2f", "link/1", "link-1?x", "link-1#"] {
            assert!(destination(origin, "acme", id, &path.replace("link-1", id)).is_none());
        }
        assert!(destination("https://acme.jesadakorn.com:443", "acme", "link-1", path).is_none());
        assert!(destination("http://acme.jesadakorn.com", "acme", "link-1", path).is_none());
    }

    #[test]
    fn visit_content_refuses_unverified_or_active_content() {
        let digest = hex::encode(Sha256::digest(b"pdf"));
        assert!(verified(b"pdf", 3, &digest));
        assert!(!verified(b"pdf", 2, &digest));
        assert!(!verified(b"bad", 3, &digest));
        assert_eq!(suffix("application/pdf"), Some("pdf"));
        assert_eq!(suffix("image/svg+xml"), None);
        assert_eq!(suffix("text/html"), None);
    }

    #[test]
    fn visit_content_file_name_is_derived_and_bounded() {
        assert_eq!(
            file_name("link-1", "image/jpeg").as_deref(),
            Some("visit-link-1.jpg")
        );
        assert_eq!(
            file_name("link-1", "application/pdf").as_deref(),
            Some("visit-link-1.pdf")
        );
        assert_eq!(file_name("link/1", "image/jpeg"), None);
        assert_eq!(file_name("../x", "image/jpeg"), None);
        assert_eq!(file_name("link-1", "image/svg+xml"), None);
        assert_eq!(file_name("link-1", "text/html"), None);
        assert_eq!(file_name("", "image/jpeg"), None);
    }

    #[test]
    fn visit_content_headers_require_exact_verified_fields() {
        let digest = hex::encode(Sha256::digest(b"pdf"));
        let good = vec![
            ("content-type".to_owned(), "application/pdf".to_owned()),
            ("content-length".to_owned(), "3".to_owned()),
            ("cache-control".to_owned(), "private, no-store".to_owned()),
            ("x-content-type-options".to_owned(), "nosniff".to_owned()),
            (
                "content-disposition".to_owned(),
                "attachment; filename*=UTF-8''site.pdf".to_owned(),
            ),
            ("x-erpx-checksum-sha256".to_owned(), digest.clone()),
        ];
        assert_eq!(
            headers_ok(&good, "application/pdf", 3),
            Some(digest.clone())
        );
        let plain = vec![
            ("Content-Type".to_owned(), "application/pdf".to_owned()),
            ("Content-Length".to_owned(), "3".to_owned()),
            ("Cache-Control".to_owned(), "no-store".to_owned()),
            ("X-Content-Type-Options".to_owned(), "nosniff".to_owned()),
            (
                "Content-Disposition".to_owned(),
                "attachment; filename*=UTF-8''site.pdf".to_owned(),
            ),
            ("X-Erpx-Checksum-Sha256".to_owned(), digest.clone()),
        ];
        assert_eq!(
            headers_ok(&plain, "application/pdf", 3),
            Some(digest.clone())
        );
        let mut bad = good.clone();
        bad[1].1 = "4".to_owned();
        assert_eq!(headers_ok(&bad, "application/pdf", 3), None);
        let mut bad = good.clone();
        bad[0].1 = "text/html".to_owned();
        assert_eq!(headers_ok(&bad, "application/pdf", 3), None);
        let mut bad = good.clone();
        bad[2].1 = "public".to_owned();
        assert_eq!(headers_ok(&bad, "application/pdf", 3), None);
        let mut bad = good.clone();
        bad.push(("content-encoding".to_owned(), "gzip".to_owned()));
        assert_eq!(headers_ok(&bad, "application/pdf", 3), None);
        let mut bad = good.clone();
        bad.push(("content-type".to_owned(), "application/pdf".to_owned()));
        assert_eq!(headers_ok(&bad, "application/pdf", 3), None);
        let mut bad = good.clone();
        bad[5].1 = digest.to_ascii_uppercase();
        assert_eq!(headers_ok(&bad, "application/pdf", 3), None);
        let mut bad = good.clone();
        bad.retain(|(key, _)| !key.eq_ignore_ascii_case("x-content-type-options"));
        assert_eq!(headers_ok(&bad, "application/pdf", 3), None);
        let mut bad = good.clone();
        bad[4].1 = "inline; filename*=UTF-8''site.pdf".to_owned();
        assert_eq!(headers_ok(&bad, "application/pdf", 3), None);
    }

    #[cfg(all(not(target_arch = "wasm32"), target_os = "macos"))]
    #[test]
    fn native_dir_requires_absolute_existing_directory() {
        let base = std::env::temp_dir().join(format!("erpx-save2316-{}-dir", std::process::id()));
        let home = base.join("home");
        let downloads = home.join("Downloads");
        let explicit = base.join("explicit");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&downloads).unwrap();
        std::fs::create_dir_all(&explicit).unwrap();
        let canonical = |path: &std::path::Path| std::fs::canonicalize(path).unwrap();
        assert_eq!(
            dir_from(explicit.to_str(), None),
            Some(canonical(&explicit))
        );
        assert_eq!(dir_from(None, home.to_str()), Some(canonical(&downloads)));
        assert_eq!(dir_from(Some("relative/path"), home.to_str()), None);
        assert_eq!(
            dir_from(Some(base.join("missing").to_str().unwrap()), home.to_str()),
            None
        );
        assert_eq!(dir_from(None, None), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(all(not(target_arch = "wasm32"), target_os = "macos"))]
    #[test]
    fn native_save_refuses_traversal_links_and_overwrites() {
        use std::os::unix::fs::PermissionsExt;
        let base = std::env::temp_dir().join(format!("erpx-save2316-{}-write", std::process::id()));
        let dir = base.join("downloads");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["", ".", "..", "../x.html", "a/b.html", "a\\b.html"] {
            assert!(!name_ok(name));
            assert!(!write_new(&dir, name, b"<html>"));
        }
        assert!(write_new(&dir, "kept.html", b"<html>kept</html>"));
        let kept = dir.join("kept.html");
        assert_eq!(std::fs::read(&kept).unwrap(), b"<html>kept</html>");
        assert_eq!(
            std::fs::metadata(&kept).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(!write_new(&dir, "kept.html", b"changed"));
        assert_eq!(std::fs::read(&kept).unwrap(), b"<html>kept</html>");
        let victim = base.join("victim.txt");
        std::fs::write(&victim, b"victim").unwrap();
        let link = dir.join("link.html");
        std::os::unix::fs::symlink(&victim, &link).unwrap();
        assert!(!write_new(&dir, "link.html", b"changed"));
        assert_eq!(std::fs::read(&victim).unwrap(), b"victim");
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(!write_new(&dir, "empty.html", b""));
        assert!(!dir.join("empty.html").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}

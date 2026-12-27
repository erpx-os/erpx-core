#[cfg(any(target_arch = "wasm32", test))]
use sha2::{Digest, Sha256};

#[cfg(any(target_arch = "wasm32", test))]
fn destination(origin: &str, slug: &str, id: &str, href: &str) -> Option<String> {
    if !crate::http::field_service_upload_origin_ok(slug, origin)
        || slug == "local"
        || id.is_empty()
        || id.len() > 256
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return None;
    }
    let path = format!(
        "/api/v1/holdings/{slug}/field-service/attachment-links/{id}/content?variant=original"
    );
    let url = format!("{origin}{path}");
    (href == path || href == url).then_some(url)
}

#[cfg(any(target_arch = "wasm32", test))]
fn suffix(media: &str) -> Option<&'static str> {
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

#[cfg(any(target_arch = "wasm32", test))]
fn verified(bytes: &[u8], length: usize, digest: &str) -> bool {
    bytes.len() == length && length > 0 && hex::encode(Sha256::digest(bytes)) == digest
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
        || field("cache-control")? != "no-store"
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
}

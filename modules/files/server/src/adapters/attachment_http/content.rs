use super::{AttachmentContentHttpReply, CONTENT_BODY_LIMIT, content_unavailable};
use erpx_platform_runtime_server::public::http_support::{
    HeaderName, HeaderValue, Response, header,
};
use erpx_platform_shared_server::public::BusinessError;
use sha2::{Digest, Sha256};

/// Map the owner use case's verified read onto the wire reply. The router still
/// rechecks checksum, media type and size before it writes any response header.
pub fn content_http_reply(
    read: crate::adapters::attachment_content_use_cases::AttachmentContentRead,
) -> AttachmentContentHttpReply {
    AttachmentContentHttpReply {
        media_type: read.media_type,
        filename: read.filename,
        inline: read.inline,
        body: read.body,
        checksum_sha256: read.checksum_sha256,
    }
}

fn encode_filename(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

pub(super) fn content_response(
    reply: AttachmentContentHttpReply,
    variant: &str,
) -> Result<Response, BusinessError> {
    const PREVIEW_TYPES: &[&str] = &["image/jpeg", "image/webp"];
    const ORIGINAL_TYPES: &[&str] = &[
        "image/jpeg",
        "image/png",
        "image/webp",
        "image/heic",
        "image/heif",
        "application/pdf",
    ];
    let allowed = if variant == "preview" {
        PREVIEW_TYPES
    } else {
        ORIGINAL_TYPES
    };
    if !allowed.contains(&reply.media_type.as_str()) {
        return Err(content_unavailable());
    }
    verified_content_response(reply)
}

fn verified_content_response(reply: AttachmentContentHttpReply) -> Result<Response, BusinessError> {
    if reply.body.is_empty()
        || reply.body.len() > CONTENT_BODY_LIMIT
        || reply.checksum_sha256.len() != 64
        || !reply
            .checksum_sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        || hex::encode(Sha256::digest(&reply.body)) != reply.checksum_sha256
        || reply.media_type.is_empty()
        || reply.filename.is_empty()
    {
        return Err(content_unavailable());
    }
    let Ok(media) = HeaderValue::from_str(&reply.media_type) else {
        return Err(content_unavailable());
    };
    let disposition = format!(
        "{}; filename*=UTF-8''{}",
        if reply.inline { "inline" } else { "attachment" },
        encode_filename(&reply.filename)
    );
    let Ok(disposition) = HeaderValue::from_str(&disposition) else {
        return Err(content_unavailable());
    };
    let Ok(checksum) = HeaderValue::from_str(&reply.checksum_sha256) else {
        return Err(content_unavailable());
    };
    let mut response = Response::new(
        erpx_platform_runtime_server::public::http_support::body::Body::from(reply.body),
    );
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, media);
    headers.insert(header::CONTENT_DISPOSITION, disposition);
    headers.insert(HeaderName::from_static("x-erpx-checksum-sha256"), checksum);
    // Byte ranges are deliberately closed on both the retained Next route and
    // the native Field/Project content routes. One bounded 200 body is served.
    headers.insert(
        HeaderName::from_static("accept-ranges"),
        HeaderValue::from_static("none"),
    );
    if reply.inline {
        headers.insert(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("sandbox; default-src 'none'"),
        );
    }
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    Ok(response)
}

/// Customer ticket-portal preview wire: the sanitized-preview bytes with the
/// exact retired Next route headers (bare `inline` disposition, no filename,
/// no checksum/referrer proof headers). Byte/checksum verification is the
/// shared `verified_content_response` core; only frame headers differ.
pub(crate) fn customer_preview_response(
    reply: AttachmentContentHttpReply,
) -> Result<Response, BusinessError> {
    if !reply.inline {
        return Err(content_unavailable());
    }
    let mut response = verified_content_response(reply)?;
    let headers = response.headers_mut();
    headers.remove("x-erpx-checksum-sha256");
    headers.remove(header::REFERRER_POLICY);
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("inline"),
    );
    Ok(response)
}

pub(crate) fn verified_link_content_response(
    mut reply: AttachmentContentHttpReply,
    variant: &str,
) -> Result<Response, BusinessError> {
    if reply.inline != (variant == "preview") || reply.filename.is_empty() {
        return Err(content_unavailable());
    }
    if reply.inline {
        reply.filename.insert_str(0, "preview-");
    }
    let mut response = verified_content_response(reply)?;
    // Preserve the browser link response while keeping the integrity proof private.
    let headers = response.headers_mut();
    headers.remove("x-erpx-checksum-sha256");
    headers.remove(header::REFERRER_POLICY);
    Ok(response)
}

/// Generic shared-link wire shaping. Mirrors the retained generic route
/// headers exactly (`Content-Type`, disposition, `private, no-store`,
/// `nosniff`, `Accept-Ranges: none`, inline-only CSP) with no media
/// allowlist and no extra prefix: the generic use case already names the
/// preview wire filename.
pub(super) fn verified_generic_content_response(
    reply: AttachmentContentHttpReply,
    variant: &str,
) -> Result<Response, BusinessError> {
    if reply.inline != (variant == "preview") || reply.filename.is_empty() {
        return Err(content_unavailable());
    }
    let mut response = verified_content_response(reply)?;
    let headers = response.headers_mut();
    headers.remove("x-erpx-checksum-sha256");
    headers.remove(header::REFERRER_POLICY);
    Ok(response)
}

pub(super) fn ordinary_content_response(
    mut reply: AttachmentContentHttpReply,
    variant: &str,
) -> Result<Response, BusinessError> {
    reply.inline = variant == "preview";
    // The canonical content use case uses a preview- prefix on the private
    // link wire. The legacy ordinary ID wire keeps the original filename.
    if reply.inline
        && let Some(original) = reply.filename.strip_prefix("preview-")
    {
        reply.filename = original.to_owned();
    }
    // Retained generic route parity: the ordinary (public) wire serves any
    // non-empty stored media type that passed the content selection gates
    // (csv/xlsx/docx originals included). The private strict path keeps the
    // `content_response` allowlist. Byte/checksum verification still applies.
    let mut response = verified_content_response(reply)?;
    let headers = response.headers_mut();
    headers.remove(HeaderName::from_static("x-erpx-checksum-sha256"));
    headers.remove(header::REFERRER_POLICY);
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    Ok(response)
}

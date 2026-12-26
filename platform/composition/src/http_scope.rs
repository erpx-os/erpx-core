use axum::http::HeaderMap;
use erpx_platform_shared_server::public::BusinessError;
/// Scope selectors only, never principal/authority facts. The root gateway
/// adapter must supply actual branch/department requested path selectors.
pub trait BusinessScopeSlugs: Send + Sync + 'static {
    fn slugs(&self, headers: &HeaderMap)
    -> Result<(Option<String>, Option<String>), BusinessError>;
}

/// A declared Company target hint is never an authorization grant. The chosen
/// owner still resolves the original selected session/CAS and current Company
/// in its native unit. Preserve unambiguous single-target legacy reads only.
#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
pub(crate) fn selected_company_target<'a, T>(
    targets: &'a std::collections::BTreeMap<(String, String, String), T>,
    host: &str,
    holding: &str,
    headers: &HeaderMap,
) -> Result<&'a T, BusinessError> {
    use erpx_identity_access_server::public::account_inbound_http::unique_request_header;
    use erpx_platform_shared_server::public::FailureKind;
    let missing = || BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.");
    let requested = unique_request_header(headers, "x-erpx-context-company")?;
    if let Some(target) =
        requested.and_then(|company| targets.get(&(host.into(), holding.into(), company.into())))
    {
        return Ok(target);
    }
    let mut candidates = targets
        .iter()
        .filter(|((h, s, _), _)| h == host && s == holding);
    let (_, target) = candidates.next().ok_or_else(missing)?;
    if candidates.next().is_some() {
        return Err(if requested.is_some() {
            BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your work role changed. Reload and review before submitting.",
            )
        } else {
            BusinessError::new(
                FailureKind::Conflict,
                "WORK_COMPANY_REQUIRED",
                "Select the Company before reading this Holding workspace.",
            )
        });
    }
    // Preserve the existing single-target authorization/CAS error precedence:
    // the owner rejects a mismatched Company before parsing business input.
    Ok(target)
}

/// Select a configured target for dispatch while deferring any Company hint
/// error until the target authorizer has authenticated the Account session.
/// The fallback only enters the authorizer; the deferred error prevents it
/// from granting access or reaching an owner action.
#[cfg(any(feature = "existing-business", feature = "finance-field-read"))]
pub(crate) fn deferred_company_target<'a, T>(
    targets: &'a std::collections::BTreeMap<(String, String, String), T>,
    host: &str,
    holding: &str,
    headers: &HeaderMap,
) -> Result<(&'a T, Result<(), BusinessError>), BusinessError> {
    match selected_company_target(targets, host, holding, headers) {
        Ok(target) => Ok((target, Ok(()))),
        Err(error) => {
            let target = targets
                .iter()
                .find(|((h, s, _), _)| h == host && s == holding)
                .map(|(_, target)| target)
                .ok_or_else(|| {
                    BusinessError::new(
                        erpx_platform_shared_server::public::FailureKind::NotFound,
                        "NOT_FOUND",
                        "Not found.",
                    )
                })?;
            Ok((target, Err(error)))
        }
    }
}

#[cfg(all(test, any(feature = "existing-business", feature = "finance-field-read")))]
mod tests {
    use super::deferred_company_target;
    use axum::http::{HeaderMap, HeaderValue};
    use erpx_platform_shared_server::public::FailureKind;
    use std::collections::BTreeMap;

    fn targets() -> BTreeMap<(String, String, String), &'static str> {
        BTreeMap::from([
            (
                ("acme.example.test".into(), "acme".into(), "co-1".into()),
                "co-1-target",
            ),
            (
                ("acme.example.test".into(), "acme".into(), "co-2".into()),
                "co-2-target",
            ),
        ])
    }

    fn headers(company: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(company) = company {
            headers.insert(
                "x-erpx-context-company",
                HeaderValue::from_str(company).unwrap(),
            );
        }
        headers
    }

    #[test]
    fn deferred_selection_picks_exact_company_target() {
        let targets = targets();
        let (target, selection) =
            deferred_company_target(&targets, "acme.example.test", "acme", &headers(Some("co-2")))
                .unwrap();
        assert_eq!(*target, "co-2-target");
        assert!(selection.is_ok());
    }

    #[test]
    fn deferred_selection_defers_missing_company_hint() {
        let targets = targets();
        let (target, selection) =
            deferred_company_target(&targets, "acme.example.test", "acme", &headers(None))
                .unwrap();
        assert_eq!(*target, "co-1-target");
        let error = selection.unwrap_err();
        assert_eq!(error.code, "WORK_COMPANY_REQUIRED");
        assert_eq!(error.kind, FailureKind::Conflict);
    }

    #[test]
    fn deferred_selection_defers_unknown_company_hint() {
        let targets = targets();
        let headers = headers(Some("co-unknown"));
        let (_, selection) =
            deferred_company_target(&targets, "acme.example.test", "acme", &headers).unwrap();
        let error = selection.unwrap_err();
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
    }

    #[test]
    fn deferred_selection_still_404s_unknown_host_or_slug() {
        let targets = targets();
        let missing_host =
            deferred_company_target(&targets, "northstar.example.test", "acme", &headers(None))
                .unwrap_err();
        assert_eq!(missing_host.code, "NOT_FOUND");
        assert_eq!(missing_host.kind, FailureKind::NotFound);
        let missing_slug =
            deferred_company_target(&targets, "acme.example.test", "northstar", &headers(None))
                .unwrap_err();
        assert_eq!(missing_slug.code, "NOT_FOUND");
        assert_eq!(missing_slug.kind, FailureKind::NotFound);
    }
}

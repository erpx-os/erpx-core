//! Application use case for the native anonymous public-form presentation.
//!
//! Pure orchestration over a caller-owned unit, mirroring the retired
//! TypeScript `loadPublicMarketingForm` inside `withPublicMarketingFormRead`:
//! active consented form, exact content/creative readiness, then a second
//! identical read whose drift fails closed as `FORM_READ_CHANGED`. The
//! composition owns the transaction and any purchase/module witness.
use super::domain::{ContentRow, MediaRow};
use crate::public_forms::adapters::native_public_form::domain::{valid_row, FormRow};
use crate::public_forms::adapters::native_public_submission::domain::refs;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::{future::Future, pin::Pin};

pub type UnitFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Eq, PartialEq)]
struct Loaded {
    form: FormRow,
    content: Option<ContentRow>,
    media: Option<MediaRow>,
}

/// One anonymous presentation unit of work on the caller's connection.
pub trait Unit: Send {
    fn form<'a>(&'a mut self, form_id: &'a str) -> UnitFuture<'a, Option<FormRow>>;
    fn content<'a>(
        &'a mut self,
        company_id: &'a str,
        asset_id: &'a str,
        version: i64,
    ) -> UnitFuture<'a, Option<ContentRow>>;
    fn media<'a>(
        &'a mut self,
        company_id: &'a str,
        publication_id: &'a str,
        asset_id: &'a str,
    ) -> UnitFuture<'a, Option<MediaRow>>;
}

async fn once<U: Unit + ?Sized>(unit: &mut U, form_id: &str) -> Result<Loaded, BusinessError> {
    use super::domain;
    let form = unit.form(form_id).await?.ok_or_else(domain::missing)?;
    if !valid_row(&form) {
        return Err(domain::unavailable());
    }
    let parsed = refs(&form.configuration_json)?;
    if !parsed.consent_required {
        return Err(domain::missing());
    }
    let content = match &parsed.content {
        Some((asset_id, version)) => unit.content(&form.company_id, asset_id, *version).await?,
        None => None,
    };
    let media = match &parsed.media {
        Some(publication_id) => {
            let (asset_id, _) = parsed.content.as_ref().ok_or_else(domain::not_ready)?;
            unit.media(&form.company_id, publication_id, asset_id)
                .await?
        }
        None => None,
    };
    let presentation = domain::presentation_value(&parsed, content.as_ref(), media.as_ref())?;
    if presentation["ready"] != true {
        return Err(domain::not_ready());
    }
    Ok(Loaded {
        form,
        content,
        media,
    })
}

/// Load one ready public presentation, re-reading inside the same unit so a
/// concurrent change between the two reads answers `FORM_READ_CHANGED`.
pub async fn load<U: Unit + ?Sized>(unit: &mut U, form_id: &str) -> Result<Value, BusinessError> {
    use super::domain;
    if !crate::public_forms::adapters::native_public_form::domain::valid_id(form_id) {
        return Err(domain::invalid());
    }
    let first = once(unit, form_id).await?;
    let second = once(unit, form_id).await?;
    if first != second {
        return Err(domain::changed());
    }
    let parsed = refs(&first.form.configuration_json)?;
    let presentation =
        domain::presentation_value(&parsed, first.content.as_ref(), first.media.as_ref())?;
    domain::form_value(&first.form, presentation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public_forms::adapters::native_public_form::domain::FormRow;
    use crate::public_forms::adapters::native_public_submission::domain::refs as parse_refs;
    use std::collections::VecDeque;

    struct Fake {
        forms: VecDeque<Option<FormRow>>,
        content: Option<ContentRow>,
        media: Option<MediaRow>,
    }

    impl Fake {
        fn form() -> FormRow {
            FormRow {
                id: "form-1".into(),
                company_id: "co-1".into(),
                name: "Contact".into(),
                version: 2,
                preview_json: "{\"headline\":\"Hi\"}".into(),
                configuration_json: "{\"consentRequired\":true,\"contentAssetId\":\"content-1\",\"contentVersion\":2,\"mediaPublicationId\":\"publication-1\"}".into(),
            }
        }
        fn ready() -> Self {
            Self {
                forms: VecDeque::from([Some(Self::form()), Some(Self::form())]),
                content: Some(ContentRow {
                    id: "content-1".into(),
                    version: 2,
                    preview_json: "{\"headline\":\"Hi\",\"summary\":\"Hello\"}".into(),
                }),
                media: Some(MediaRow {
                    id: "publication-1".into(),
                    alt_text: "Acme mark".into(),
                    revision: 1,
                    derivative_media_type: "image/webp".into(),
                }),
            }
        }
    }

    impl Unit for Fake {
        fn form<'a>(&'a mut self, _: &'a str) -> UnitFuture<'a, Option<FormRow>> {
            let row = self.forms.pop_front().unwrap_or(None);
            Box::pin(async move { Ok(row) })
        }
        fn content<'a>(
            &'a mut self,
            _: &'a str,
            _: &'a str,
            _: i64,
        ) -> UnitFuture<'a, Option<ContentRow>> {
            let row = self.content.clone();
            Box::pin(async move { Ok(row) })
        }
        fn media<'a>(
            &'a mut self,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> UnitFuture<'a, Option<MediaRow>> {
            let row = self.media.clone();
            Box::pin(async move { Ok(row) })
        }
    }

    fn block_on<F: Future>(future: F) -> F::Output {
        use std::task::{Context, Poll, Waker};
        let mut future = Box::pin(future);
        let mut cx = Context::from_waker(Waker::noop());
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[test]
    fn ready_load_returns_route_data_shape() {
        let value = block_on(load(&mut Fake::ready(), "form-1")).unwrap();
        assert_eq!(value["id"], "form-1");
        assert_eq!(value["name"], "Contact");
        assert_eq!(value["preview"]["headline"], "Hi");
        assert_eq!(value["presentation"]["ready"], true);
        assert_eq!(value["presentation"]["content"]["summary"], "Hello");
        assert_eq!(value["presentation"]["media"]["mediaType"], "image/webp");
        assert_eq!(value["consentRequired"], true);
        assert!(parse_refs(&Fake::form().configuration_json).is_ok());
    }

    #[test]
    fn missing_unconsented_not_ready_and_changed_fail_closed() {
        assert_eq!(
            block_on(load(
                &mut Fake {
                    forms: VecDeque::from([None]),
                    content: None,
                    media: None
                },
                "form-1"
            ))
            .unwrap_err()
            .code,
            "FORM_NOT_FOUND"
        );
        let mut unconsented = Fake::ready();
        let mut row = Fake::form();
        row.configuration_json = "{\"consentRequired\":false}".into();
        unconsented.forms = VecDeque::from([Some(row)]);
        assert_eq!(
            block_on(load(&mut unconsented, "form-1")).unwrap_err().code,
            "FORM_NOT_FOUND"
        );
        let mut not_ready = Fake::ready();
        not_ready.content = None;
        assert_eq!(
            block_on(load(&mut not_ready, "form-1")).unwrap_err().code,
            "FORM_NOT_READY"
        );
        assert_eq!(
            block_on(load(&mut Fake::ready(), "bad id"))
                .unwrap_err()
                .code,
            "MARKETING_PUBLIC_FORM_INVALID"
        );
        let mut drifted = Fake::ready();
        let mut changed_row = Fake::form();
        changed_row.version = 3;
        drifted.forms = VecDeque::from([Some(Fake::form()), Some(changed_row)]);
        assert_eq!(
            block_on(load(&mut drifted, "form-1")).unwrap_err().code,
            "FORM_READ_CHANGED"
        );
    }
}

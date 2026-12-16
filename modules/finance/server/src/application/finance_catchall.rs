//! Dispatch and precedence gates for the consolidated finance
//! catch-all. Pure transport facts over
//! [`crate::domain::finance_catchall`]: composition resolves the
//! session/WorkContext and `finance.read` permission, parses the JSON
//! body where the retained handler does, and binds each served action
//! to its owner implementation. Nothing here mints authority or runs
//! SQL.
//!
//! Retained precedence encoded here (handler `route.ts`):
//! - POST: `Origin` mismatch is 403 before every branch (line 257),
//!   and before actor resolution.
//! - GET: the four journal-workspace arms run before actor resolution
//!   (lines 129-150); every other arm requires the actor, `bank`
//!   included (line 151 precedes line 152).
//! - POST: invoice/due-draft/period-close/revenue/opening-balance
//!   transport arms run before actor resolution (lines 261-303);
//!   bank/payment native arms run after it (lines 307-314).
//! - POST: the retained `needCommand` key gate runs inside each
//!   TS-executed branch (and at the head of the `ai` block, line 388,
//!   before its sub-action dispatch). Transport arms carry the raw
//!   request and own their key handling downstream, so no route-level
//!   key gate applies to them; `expenses` answers 410 unconditionally
//!   and `payments/export` answers its retained 503 after schema
//!   validation, neither requiring a key at route level.
use crate::domain::finance_catchall::{
    Action, CatchAllError, Classification, Disposition, GetQuery, classify_get, classify_post,
    idempotency_key_required, not_found, origin_forbidden,
};

/// A classified branch plus whether composition must resolve the
/// WorkContext (and the `finance.read` permission) before serving it.
#[derive(Clone, Debug)]
pub struct Resolved {
    pub classification: Classification,
    pub requires_actor: bool,
}

fn expenses_moved() -> CatchAllError {
    CatchAllError {
        status: 410,
        code: "EXPENSE_API_MOVED",
        message: "Use the /expenses workflow for employee obligations.".to_owned(),
    }
}

fn payment_export_unavailable() -> CatchAllError {
    CatchAllError {
        status: 503,
        code: "NATIVE_SERVICE_PAYMENT_ACTION_UNAVAILABLE",
        message: "This payment action is currently unavailable. Your draft is retained.".to_owned(),
    }
}

/// Whether the retained handler resolves the WorkContext before this
/// GET arm. False only for the four journal-workspace readbacks.
pub fn requires_actor_get(action: &Action) -> bool {
    !matches!(
        action,
        Action::JournalEditWorkspace { .. }
            | Action::JournalCreateWorkspace { .. }
            | Action::JournalReverseWorkspace { .. }
            | Action::JournalWorkspace { .. }
    )
}

/// Whether the retained handler resolves the WorkContext before this
/// POST arm. False for the transport-first arms (handler lines
/// 261-303); true for bank/payment native arms and all TS arms.
pub fn requires_actor_post(action: &Action) -> bool {
    !matches!(
        action,
        Action::InvoicePost { .. }
            | Action::InvoiceConfirmNoCharge { .. }
            | Action::InvoiceEdit { .. }
            | Action::InvoiceVoid { .. }
            | Action::PeriodCloseAction { .. }
            | Action::RevenueRecognize { .. }
            | Action::DueDraftCreate
            | Action::DueDraftDecide { .. }
            | Action::OpeningBalance { .. }
    )
}

/// Whether the retained handler applies its route-level
/// `Idempotency-Key` gate to this POST arm (see module doc).
pub fn route_requires_key(action: &Action) -> bool {
    match action {
        Action::ExpensesMoved | Action::PaymentExportReleased => false,
        Action::InvoicePost { .. }
        | Action::InvoiceConfirmNoCharge { .. }
        | Action::InvoiceEdit { .. }
        | Action::InvoiceVoid { .. }
        | Action::PeriodCloseAction { .. }
        | Action::RevenueRecognize { .. }
        | Action::DueDraftCreate
        | Action::DueDraftDecide { .. }
        | Action::OpeningBalance { .. }
        | Action::BankStatementsImport
        | Action::BankGenericImport
        | Action::BankTransactionReconcile { .. }
        | Action::BankOther
        | Action::ServicePaymentAction { .. }
        | Action::PeriodCreate
        | Action::SupplierBatchCreate
        | Action::SupplierBatchDecide { .. }
        | Action::SupplierBatchExport { .. }
        | Action::SupplierInstructionResult { .. }
        | Action::SupplierInstructionConfirm { .. } => false,
        _ => true,
    }
}

/// Resolve one GET request. Query facts are the decoded `has_any`,
/// `projectId` and `kind` selectors only.
pub fn resolve_get(segments: &[&str], query: GetQuery) -> Result<Resolved, CatchAllError> {
    let classification = classify_get(segments, query)?;
    Ok(Resolved {
        requires_actor: requires_actor_get(&classification.action),
        classification,
    })
}

/// Resolve one POST request. `origin_mismatch` is the retained
/// line-257 fact (Origin present and not the public origin);
/// `has_key` is the presence of a non-empty `Idempotency-Key` header.
pub fn resolve_post(
    segments: &[&str],
    origin_mismatch: bool,
    has_key: bool,
) -> Result<Resolved, CatchAllError> {
    if origin_mismatch {
        return Err(origin_forbidden());
    }
    // The `ai` block applies its key gate before sub-action dispatch.
    if segments.first() == Some(&"ai") && !has_key {
        return Err(idempotency_key_required());
    }
    let classification = classify_post(segments)?;
    if route_requires_key(&classification.action) && !has_key {
        return Err(idempotency_key_required());
    }
    Ok(Resolved {
        requires_actor: requires_actor_post(&classification.action),
        classification,
    })
}

/// Error for a branch the consolidated router must not serve:
/// pinned paths fail closed with the retained 404 (the gateway owns
/// the path), `expenses` keeps its 410, the retained payment-export
/// arm keeps its 503, and every not-yet-ported TS/cross-owner/provider
/// branch fails closed 503 until its owner implementation is bound.
/// `None` means serve through the bound Rust workspace or transport.
pub fn unserved_error(classification: &Classification) -> Option<CatchAllError> {
    match classification.action {
        Action::ExpensesMoved => return Some(expenses_moved()),
        Action::PaymentExportReleased => return Some(payment_export_unavailable()),
        _ => {}
    }
    match classification.disposition {
        Disposition::NativePinned => Some(not_found()),
        Disposition::RustWorkspace | Disposition::NativeTransport => None,
        Disposition::TsOnly | Disposition::CrossOwner | Disposition::Provider => {
            Some(CatchAllError {
                status: 503,
                code: "NATIVE_FINANCE_UNAVAILABLE",
                message: "The native Finance service is unavailable.".to_owned(),
            })
        }
    }
}

/// Error when a bound native transport returns no response: the
/// retained per-arm miss error where one exists, else the handler
/// fallthrough 404 (bank-other, service-payment actions).
pub fn transport_miss_error(classification: &Classification) -> CatchAllError {
    classification
        .action
        .transport_unavailable()
        .unwrap_or_else(not_found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::finance_catchall::{classify_get, classify_post};

    #[test]
    fn origin_gate_precedes_every_post_branch() {
        let e = resolve_post(&["instruments"], true, true).unwrap_err();
        assert_eq!((e.status, e.code), (403, "ORIGIN_FORBIDDEN"));
        // Even an unknown path is 403 first (handler line 257).
        assert_eq!(
            resolve_post(&["nope"], true, false).unwrap_err().status,
            403
        );
    }

    #[test]
    fn ai_key_gate_precedes_action_dispatch() {
        let e = resolve_post(&["ai", "bogus"], false, false).unwrap_err();
        assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
        let e = resolve_post(&["ai", "bogus"], false, true).unwrap_err();
        assert_eq!(e.message, "Finance AI action not found.");
    }

    #[test]
    fn ts_branches_require_key_transports_do_not() {
        let e = resolve_post(&["instruments"], false, false).unwrap_err();
        assert_eq!((e.status, e.code), (422, "IDEMPOTENCY_KEY_REQUIRED"));
        let r = resolve_post(&["instruments"], false, true).expect("keyed");
        assert!(r.requires_actor);
        // Transport-first: no route-level key, no pre-dispatch actor.
        let r = resolve_post(&["invoices", "i1", "post"], false, false).expect("transport-first");
        assert!(!r.requires_actor);
        // Bank native arm: after actor, key owned downstream.
        let r = resolve_post(&["bank", "statements", "import"], false, false).expect("bank native");
        assert!(r.requires_actor);
        // Terminal arms need no key.
        assert!(resolve_post(&["expenses"], false, false).is_ok());
        assert!(resolve_post(&["payments", "export"], false, false).is_ok());
    }

    #[test]
    fn get_actor_precedence() {
        let r =
            resolve_get(&["journals", "j1", "workspace"], GetQuery::default()).expect("journal ws");
        assert!(!r.requires_actor);
        let r = resolve_get(&["bank"], GetQuery::default()).expect("bank");
        assert!(r.requires_actor);
    }

    #[test]
    fn unserved_matrix() {
        let pinned = classify_get(&["invoices"], GetQuery::default()).unwrap();
        assert_eq!(unserved_error(&pinned), Some(not_found()));
        // U30 batch A: the five workspace GETs flipped RUST -> PINNED
        // (gateway-pinned, served by their PDA-mounted routers, so the
        // TS catch-all reports them unserved like any other pin).
        for segments in [
            &["due-drafts"][..],
            &["instruments"][..],
            &["asset-policies"][..],
            &["book-adjustments"][..],
            &["business-contracts"][..],
        ] {
            let pinned_a = classify_get(segments, GetQuery::default()).unwrap();
            assert_eq!(
                unserved_error(&pinned_a),
                Some(not_found()),
                "{segments:?}"
            );
        }
        for segments in [
            &["company-tools"][..],
            &["book-mappings"][..],
            &["accounting-profiles"][..],
            &["financial-events"][..],
            &["engines"][..],
        ] {
            let pinned_b = classify_get(segments, GetQuery::default()).unwrap();
            assert_eq!(
                unserved_error(&pinned_b),
                Some(not_found()),
                "{segments:?}"
            );
        }
        // Conditional (any-length) arms stay RUST-served beyond the pin.
        for segments in [
            &["accounting-profiles", "x"][..],
            &["financial-events", "x"][..],
            &["engines", "x"][..],
        ] {
            let rust_b = classify_get(segments, GetQuery::default()).unwrap();
            assert_eq!(unserved_error(&rust_b), None, "{segments:?}");
        }
        let rust = classify_get(&["planning"], GetQuery::default()).unwrap();
        assert_eq!(unserved_error(&rust), None);
        // C5c: the billing-correction and bill-revision POSTs
        // flipped TsOnly -> PINNED (gateway-pinned, served by
        // their PDA-mounted router, so the TS catch-all reports
        // them unserved like any other pin). The route-level key
        // gate and actor requirement are unchanged. Recognition
        // POSTs stay TsOnly here (standalone E1); the TsOnly
        // example below moved corrections -> recognition-plans.
        for segments in [
            &["business-bills", "bill-1", "corrections"][..],
            &["billing-corrections", "correction-1", "post"][..],
            &["billing-corrections", "correction-1", "reject"][..],
            &["business-bills", "bill-1", "revisions"][..],
        ] {
            let pinned_c5c = classify_post(segments).unwrap();
            assert_eq!(unserved_error(&pinned_c5c), Some(not_found()), "{segments:?}");
            let keyed = resolve_post(segments, false, true).expect("keyed C5c post");
            assert!(keyed.requires_actor);
            assert!(route_requires_key(&keyed.classification.action));
            let e = resolve_post(segments, false, false).unwrap_err();
            assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
        }
        // TsOnly example move (r81m sequential ruling): the C5c train
        // moved this example to  (E1 arm). E1 flips
        // it, so the example hops once to , DUE through
        // the acquisition train; later EDIT3s drop (R2/drop).
        let ts = classify_post(&["tax-identities"]).unwrap();
        let e = unserved_error(&ts).expect("ts-only unserved");
        assert_eq!((e.status, e.code), (503, "NATIVE_FINANCE_UNAVAILABLE"));
        // C5b: the business-contract POSTs flipped TsOnly ->
        // PINNED (gateway-pinned, served by their PDA-mounted
        // router, so the TS catch-all reports them unserved like
        // any other pin). The route-level key gate and actor
        // requirement are unchanged.
        for segments in [
            &["business-contracts"][..],
            &["business-contracts", "contract-1", "approve"][..],
            &["business-contracts", "contract-1", "reject"][..],
            &["business-contracts", "contract-1", "cancel"][..],
            &["business-contracts", "contract-1", "bill"][..],
        ] {
            let pinned_c5b = classify_post(segments).unwrap();
            assert_eq!(unserved_error(&pinned_c5b), Some(not_found()), "{segments:?}");
            let keyed = resolve_post(segments, false, true).expect("keyed C5b post");
            assert!(keyed.requires_actor);
            assert!(route_requires_key(&keyed.classification.action));
            let e = resolve_post(segments, false, false).unwrap_err();
            assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
        }
        // E1: the recognition POSTs flipped TsOnly -> PINNED
        // (gateway-pinned, served by their PDA-mounted router,
        // so the TS catch-all reports them unserved like any
        // other pin). The route-level key gate and actor
        // requirement are unchanged.
        for segments in [
            &["recognition-plans"][..],
            &["recognition-plans", "recognition-1", "post"][..],
            &["recognition-plans", "recognition-1", "reject"][..],
            &["recognition-plans", "recognition-1", "reverse"][..],
        ] {
            let pinned_e1 = classify_post(segments).unwrap();
            assert_eq!(unserved_error(&pinned_e1), Some(not_found()), "{segments:?}");
            let keyed = resolve_post(segments, false, true).expect("keyed E1 post");
            assert!(keyed.requires_actor);
            assert!(route_requires_key(&keyed.classification.action));
            let e = resolve_post(segments, false, false).unwrap_err();
            assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
        }

        // C3: the instrument POSTs flipped TsOnly -> PINNED
        // (gateway-pinned, served by their PDA-mounted router, so
        // the TS catch-all reports them unserved like any other
        // pin). The route-level key gate and actor requirement
        // are unchanged.
        for segments in [
            &["instruments"][..],
            &["instruments", "instrument-1", "approve"][..],
            &["instruments", "instrument-1", "reject"][..],
            &["instruments", "instrument-1", "runs"][..],
            &["instrument-runs", "run-1", "post"][..],
            &["instrument-runs", "run-1", "reject"][..],
            &["instrument-runs", "run-1", "reverse"][..],
        ] {
            let pinned_c3 = classify_post(segments).unwrap();
            assert_eq!(unserved_error(&pinned_c3), Some(not_found()), "{segments:?}");
            let keyed = resolve_post(segments, false, true).expect("keyed C3 post");
            assert!(keyed.requires_actor);
            assert!(route_requires_key(&keyed.classification.action));
            let e = resolve_post(segments, false, false).unwrap_err();
            assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
        }
        // C2: the book-mappings POSTs and the dimension create
        // flipped TsOnly -> PINNED (gateway-pinned, served by
        // their PDA-mounted routers, so the TS catch-all reports
        // them unserved like any other pin). The route-level key
        // gate and actor requirement are unchanged.
        for segments in [
            &["dimensions"][..],
            &["book-mappings"][..],
            &["book-mappings", "rule-1", "approve"][..],
            &["book-mappings", "rule-1", "reject"][..],
        ] {
            let pinned_c2 = classify_post(segments).unwrap();
            assert_eq!(unserved_error(&pinned_c2), Some(not_found()), "{segments:?}");
            let keyed = resolve_post(segments, false, true).expect("keyed C2 post");
            assert!(keyed.requires_actor);
            assert!(route_requires_key(&keyed.classification.action));
            let e = resolve_post(segments, false, false).unwrap_err();
            assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
        }
        // C4: the asset-policy POSTs flipped TsOnly -> PINNED
        // (gateway-pinned, served by their PDA-mounted router, so
        // the TS catch-all reports them unserved like any other
        // pin). The route-level key gate and actor requirement
        // are unchanged.
        for segments in [
            &["asset-policies"][..],
            &["asset-policies", "policy-1", "approve"][..],
            &["asset-policies", "policy-1", "reject"][..],
            &["asset-policies", "policy-1", "runs"][..],
            &["asset-policy-runs", "run-1", "post"][..],
            &["asset-policy-runs", "run-1", "reject"][..],
            &["asset-policy-runs", "run-1", "reverse"][..],
        ] {
            let pinned_c4 = classify_post(segments).unwrap();
            assert_eq!(unserved_error(&pinned_c4), Some(not_found()), "{segments:?}");
            let keyed = resolve_post(segments, false, true).expect("keyed C4 post");
            assert!(keyed.requires_actor);
            assert!(route_requires_key(&keyed.classification.action));
            let e = resolve_post(segments, false, false).unwrap_err();
            assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
        }
        // C1: the company-tools POST flipped TsOnly -> PINNED
        // (gateway-pinned, served by its PDA-mounted router, so the
        // TS catch-all reports it unserved like any other pin). The
        // route-level key gate and actor requirement are unchanged.
        let pinned_c1 = classify_post(&["company-tools"]).unwrap();
        assert_eq!(unserved_error(&pinned_c1), Some(not_found()));
        let keyed = resolve_post(&["company-tools"], false, true)
            .expect("keyed company tool set");
        assert!(keyed.requires_actor);
        assert!(route_requires_key(&keyed.classification.action));
        let e = resolve_post(&["company-tools"], false, false).unwrap_err();
        assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
        // C5a: the book-adjustments POSTs flipped TsOnly -> PINNED
        // (gateway-pinned, served by their PDA-mounted router, so
        // the TS catch-all reports them unserved like any other
        // pin). The route-level key gate and actor requirement
        // are unchanged. The TsOnly example above moved to the
        // next DUE arm (business-bills corrections, C5c).
        for segments in [
            &["book-adjustments"][..],
            &["book-adjustments", "adjustment-1", "post"][..],
            &["book-adjustments", "adjustment-1", "reject"][..],
            &["book-adjustments", "adjustment-1", "reverse"][..],
        ] {
            let pinned_c5a = classify_post(segments).unwrap();
            assert_eq!(unserved_error(&pinned_c5a), Some(not_found()), "{segments:?}");
            let keyed = resolve_post(segments, false, true).expect("keyed C5a post");
            assert!(keyed.requires_actor);
            assert!(route_requires_key(&keyed.classification.action));
            let e = resolve_post(segments, false, false).unwrap_err();
            assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
        }
        // D3 (Batch D third family): the acquisition-edition
        // POSTs flipped TsOnly -> PINNED (gateway-pinned, served
        // by their PDA-mounted router, so the TS catch-all
        // reports them unserved like any other pin). The
        // route-level key gate and actor requirement are
        // unchanged.
        for segments in [
            &["acquisition-editions"][..],
            &["acquisition-editions", "acquisition-1", "approve"][..],
            &["acquisition-editions", "acquisition-1", "reject"][..],
        ] {
            let pinned_d3 = classify_post(segments).unwrap();
            assert_eq!(unserved_error(&pinned_d3), Some(not_found()), "{segments:?}");
            let keyed = resolve_post(segments, false, true).expect("keyed D3 post");
            assert!(keyed.requires_actor);
            assert!(route_requires_key(&keyed.classification.action));
            let e = resolve_post(segments, false, false).unwrap_err();
            assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
        }
        // D1 (Batch D group-editions): the group-edition POSTs flipped TsOnly -> PINNED (gateway-pinned,
        // served by their PDA-mounted router, so the TS
        // catch-all reports them unserved like any other pin).
        // The route-level key gate and actor requirement are
        // unchanged.
        for segments in [
            &["group-editions"][..],
            &["group-editions", "group-edition-1", "approve"][..],
            &["group-editions", "group-edition-1", "reject"][..],
        ] {
            let pinned_d1 = classify_post(segments).unwrap();
            assert_eq!(unserved_error(&pinned_d1), Some(not_found()), "{segments:?}");
            let keyed = resolve_post(segments, false, true).expect("keyed D1 post");
            assert!(keyed.requires_actor);
            assert!(route_requires_key(&keyed.classification.action));
            let e = resolve_post(segments, false, false).unwrap_err();
            assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
        }
        // D2 (Batch D ownership-editions): the ownership-edition POSTs flipped TsOnly -> PINNED (gateway-pinned,
        // served by their PDA-mounted router, so the TS
        // catch-all reports them unserved like any other pin).
        // The route-level key gate and actor requirement are
        // unchanged.
        for segments in [
            &["ownership-editions"][..],
            &["ownership-editions", "ownership-1", "approve"][..],
            &["ownership-editions", "ownership-1", "reject"][..],
        ] {
            let pinned_d2 = classify_post(segments).unwrap();
            assert_eq!(unserved_error(&pinned_d2), Some(not_found()), "{segments:?}");
            let keyed = resolve_post(segments, false, true).expect("keyed D2 post");
            assert!(keyed.requires_actor);
            assert!(route_requires_key(&keyed.classification.action));
            let e = resolve_post(segments, false, false).unwrap_err();
            assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
        }
        // E2: the finance-plan POSTs flipped TsOnly -> PINNED (gateway-pinned,
        // served by their PDA-mounted router, so the TS
        // catch-all reports them unserved like any other pin).
        // The route-level key gate and actor requirement are
        // unchanged.
        for segments in [
            &["budget-revisions"][..],
            &["budget-revisions", "import"][..],
            &["budget-revisions", "plan-1", "approve"][..],
            &["budget-revisions", "plan-1", "reject"][..],
            &["forecasts"][..],
            &["forecasts", "plan-1", "approve"][..],
            &["forecasts", "plan-1", "reject"][..],
            &["report-definitions"][..],
            &["report-definitions", "plan-1", "approve"][..],
            &["report-definitions", "plan-1", "reject"][..],
            &["report-definitions", "plan-1", "snapshot"][..],
        ] {
            let pinned_e2 = classify_post(segments).unwrap();
            assert_eq!(unserved_error(&pinned_e2), Some(not_found()), "{segments:?}");
            let keyed = resolve_post(segments, false, true).expect("keyed E2 post");
            assert!(keyed.requires_actor);
            assert!(route_requires_key(&keyed.classification.action));
            let e = resolve_post(segments, false, false).unwrap_err();
            assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
        }
        // E3: the zero-usage-bill decide POSTs flipped TsOnly ->
        // PINNED (gateway-pinned, served by their PDA-mounted
        // router, so the TS catch-all reports them unserved like
        // any other pin). The route-level key gate and actor
        // requirement are unchanged.
        for segments in [
            &["zero-usage-bills", "bill-1", "approve"][..],
            &["zero-usage-bills", "bill-1", "reject"][..],
        ] {
            let pinned_e3 = classify_post(segments).unwrap();
            assert_eq!(unserved_error(&pinned_e3), Some(not_found()), "{segments:?}");
            let keyed = resolve_post(segments, false, true).expect("keyed E3 post");
            assert!(keyed.requires_actor);
            assert!(route_requires_key(&keyed.classification.action));
            let e = resolve_post(segments, false, false).unwrap_err();
            assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
        }
        // T2 fx: the fx-revaluation POSTs flipped TsOnly -> PINNED
        // (gateway-pinned, served by their PDA-mounted router, so
        // the TS catch-all reports them unserved like any other
        // pin). The route-level key gate and actor requirement
        // are unchanged.
        for segments in [
            &["fx-revaluations"][..],
            &["fx-revaluations", "run-1", "approve"][..],
            &["fx-revaluations", "run-1", "reject"][..],
        ] {
            let pinned_fx = classify_post(segments).unwrap();
            assert_eq!(unserved_error(&pinned_fx), Some(not_found()), "{segments:?}");
            let keyed = resolve_post(segments, false, true).expect("keyed fx post");
            assert!(keyed.requires_actor);
            assert!(route_requires_key(&keyed.classification.action));
            let e = resolve_post(segments, false, false).unwrap_err();
            assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
        }
        // T3: the year-closing POSTs flipped TsOnly -> PINNED
        // (gateway-pinned, served by their PDA-mounted router,
        // so the TS catch-all reports them unserved like any
        // other pin). The route-level key gate and actor
        // requirement are unchanged.
        for segments in [
            &["year-closings"][..],
            &["year-closings", "closing-1", "post"][..],
            &["year-closings", "closing-1", "reject"][..],
            &["year-closings", "closing-1", "cancel"][..],
        ] {
            let pinned_yc = classify_post(segments).unwrap();
            assert_eq!(unserved_error(&pinned_yc), Some(not_found()), "{segments:?}");
            let keyed = resolve_post(segments, false, true).expect("keyed T3 post");
            assert!(keyed.requires_actor);
            assert!(route_requires_key(&keyed.classification.action));
            let e = resolve_post(segments, false, false).unwrap_err();
            assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
        }
        // Calculation-runs: the calculation POSTs flipped
        // TsOnly -> PINNED (gateway-pinned, served by their
        // PDA-mounted router, so the TS catch-all reports
        // them unserved like any other pin). The route-level
        // key gate and actor requirement are unchanged. The
        // GET detail stays RustWorkspace (landed read).
        for segments in [
            &["calculation-runs"][..],
            &["calculation-runs", "run-1", "review"][..],
            &["calculation-runs", "run-1", "approve"][..],
            &["calculation-runs", "run-1", "reject"][..],
        ] {
            let pinned_calc = classify_post(segments).unwrap();
            assert_eq!(unserved_error(&pinned_calc), Some(not_found()), "{segments:?}");
            let keyed = resolve_post(segments, false, true).expect("keyed calculation post");
            assert!(keyed.requires_actor);
            assert!(route_requires_key(&keyed.classification.action));
            let e = resolve_post(segments, false, false).unwrap_err();
            assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
        }
        // E4: the period close-checks POST flipped TsOnly -> PINNED
        // (gateway-pinned, served by its PDA-mounted router, so the
        // TS catch-all reports it unserved like any other pin). The
        // route-level key gate and actor requirement are unchanged.
        let pinned_e4 = classify_post(&["periods", "period-1", "close-checks"]).unwrap();
        assert_eq!(unserved_error(&pinned_e4), Some(not_found()));
        let keyed = resolve_post(&["periods", "period-1", "close-checks"], false, true)
            .expect("keyed period close checks");
        assert!(keyed.requires_actor);
        assert!(route_requires_key(&keyed.classification.action));
        let e = resolve_post(&["periods", "period-1", "close-checks"], false, false).unwrap_err();
        assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
        let moved = classify_post(&["expenses"]).unwrap();
        let e = unserved_error(&moved).expect("410");
        assert_eq!((e.status, e.code), (410, "EXPENSE_API_MOVED"));
        let export = classify_post(&["payments", "export"]).unwrap();
        let e = unserved_error(&export).expect("payment export 503");
        assert_eq!(e.code, "NATIVE_SERVICE_PAYMENT_ACTION_UNAVAILABLE");
    }

    #[test]
    fn tax_get_workspaces_are_served() {
        for segments in [
            &["tax-identities"][..],
            &["withholding"][..],
            &["thai-documents", "d1"][..],
            &["tax-register"][..],
            &["tax-entries", "e1"][..],
            &["vat-corrections", "c1"][..],
            &["vat-packages", "p1"][..],
        ] {
            let resolved = resolve_get(segments, GetQuery::default()).expect("tax GET workspace");
            assert!(resolved.requires_actor);
            assert_eq!(
                unserved_error(&resolved.classification),
                None,
                "{segments:?}"
            );
        }
    }

    #[test]
    fn company_get_workspaces_are_served() {
        for segments in [
            &["planning"][..],
            &["budget-revisions", "b1", "actuals"][..],
            &["statement-packages"][..],
            &["year-closings"][..],
            &["statement-packages", "s1"][..],
            &["assets"][..],
            &["assets", "a1"][..],
        ] {
            let resolved =
                resolve_get(segments, GetQuery::default()).expect("company GET workspace");
            assert!(resolved.requires_actor);
            assert_eq!(
                unserved_error(&resolved.classification),
                None,
                "{segments:?}"
            );
        }
    }

    #[test]
    fn ops_get_workspaces_are_served() {
        for segments in [
            &["bank-match-groups"][..],
            &["collection-cases"][..],
            &["cash-forecast"][..],
            &["consolidation-runs"][..],
        ] {
            let resolved = resolve_get(segments, GetQuery::default()).expect("ops GET workspace");
            assert!(resolved.requires_actor);
            assert_eq!(
                unserved_error(&resolved.classification),
                None,
                "{segments:?}"
            );
        }
    }

    #[test]
    fn refund_get_workspaces_are_served() {
        for segments in [
            &["refunds"][..],
            &["refunds", "r1"][..],
            &["refund-instructions", "i1", "export"][..],
        ] {
            let resolved =
                resolve_get(segments, GetQuery::default()).expect("refund GET workspace");
            assert!(resolved.requires_actor);
            assert_eq!(
                unserved_error(&resolved.classification),
                None,
                "{segments:?}"
            );
        }
    }

    #[test]
    fn group_edition_workspace_is_served() {
        let resolved = resolve_get(&["group-editions"], GetQuery::default())
            .expect("group-edition GET workspace");
        assert!(resolved.requires_actor);
        assert_eq!(unserved_error(&resolved.classification), None);
    }

    #[test]
    fn accounting_profile_commands_are_servable() {
        for segments in [
            vec!["accounting-profiles"],
            vec!["accounting-profiles", "profile-1", "approve"],
            vec!["accounting-profiles", "profile-1", "reject"],
        ] {
            let r = resolve_post(&segments, false, true).expect("keyed profile command");
            assert!(r.requires_actor);
            assert!(route_requires_key(&r.classification.action));
            assert_eq!(unserved_error(&r.classification), None);
        }
        let e = resolve_post(&["accounting-profiles"], false, false).unwrap_err();
        assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
    }

    #[test]
    fn intercompany_commands_are_servable() {
        for segments in [
            vec!["group-entities"],
            vec!["intercompany"],
            vec!["intercompany", "tx-1", "match"],
            vec!["intercompany", "tx-1", "settle"],
            vec!["intercompany", "tx-1", "eliminate"],
            vec!["intercompany-pairs"],
            vec!["intercompany-pairs", "pair-1", "confirm"],
            vec!["intercompany-pairs", "pair-1", "reverse"],
            vec!["intercompany-pairs", "pair-1", "reject"],
        ] {
            let r = resolve_post(&segments, false, true).expect("keyed intercompany command");
            assert!(r.requires_actor);
            assert!(route_requires_key(&r.classification.action));
            assert_eq!(unserved_error(&r.classification), None);
        }
        let e = resolve_post(&["intercompany"], false, false).unwrap_err();
        assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
    }

    #[test]
    fn collection_commands_are_servable() {
        for segments in [
            vec!["collection-cases"],
            vec!["collection-cases", "case-1", "revise"],
            vec!["collection-cases", "case-1", "approve"],
            vec!["collection-cases", "case-1", "cancel"],
            vec!["collection-cases", "case-1", "test-deliver"],
        ] {
            let r = resolve_post(&segments, false, true).expect("keyed collection command");
            assert!(r.requires_actor);
            assert!(route_requires_key(&r.classification.action));
            assert_eq!(unserved_error(&r.classification), None);
        }
        let e = resolve_post(&["collection-cases"], false, false).unwrap_err();
        assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
    }

    #[test]
    fn bank_match_commands_are_servable() {
        for segments in [
            vec!["bank-csv-mappings"],
            vec!["bank-csv-imports"],
            vec!["bank-match-groups"],
            vec!["bank-match-groups", "group-1", "confirm"],
            vec!["bank-match-groups", "group-1", "reverse"],
            vec!["bank-match-groups", "group-1", "reject"],
        ] {
            let r = resolve_post(&segments, false, true).expect("keyed bank-match command");
            assert!(r.requires_actor);
            assert!(route_requires_key(&r.classification.action));
            assert_eq!(unserved_error(&r.classification), None);
        }
        let e = resolve_post(&["bank-match-groups"], false, false).unwrap_err();
        assert_eq!(e.code, "IDEMPOTENCY_KEY_REQUIRED");
    }

    #[test]
    fn transport_miss_falls_back_to_handler_404() {
        let other = classify_post(&["bank", "accounts"]).unwrap();
        assert_eq!(transport_miss_error(&other), not_found());
        let bank = classify_get(&["bank"], GetQuery::default()).unwrap();
        assert_eq!(transport_miss_error(&bank).status, 503);
    }
}

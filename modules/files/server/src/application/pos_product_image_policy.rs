//! Composition port for POS product-image attachment authorization.
//!
//! Rust port of the TypeScript POS fallback seam in
//! `application/attachments/policy.ts` (`authorizePosProductImageTarget`
//! plus its dispatcher condition). Files owns the
//! permission-negative branch condition and the scope decision in
//! `crate::domain::pos_product_image_policy`; the POS owner owns the
//! fact read. The port is called on the caller's already-open
//! connection inside its transaction — it opens no pool, commits
//! nothing, and returns no SQL. Composition (platform/composition)
//! supplies the implementation, executing the registered POS plan
//! (`ATTACHMENT_POLICY_PRODUCT`, statement via `pos` `sql(kind)`) in
//! the retired bind order, so no POS statement is duplicated here;
//! this module never depends on composition types.
use crate::domain::pos_product_image_policy::{
    Operation, PosProductImageActor, PosProductImageFacts, PosProductImageScope,
    pos_product_image_applies, pos_product_image_required_permission, pos_product_image_scope,
    target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Owner query for the POS product read, mirroring the TypeScript
/// `readPosProduct({ ... })` facts assembly: the permission travels
/// as a bound value, `now` binds twice (assignment/principal
/// activity), and `branch_id` binds three times (assignment scope
/// and the register-catalog probe) in the retired statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PosProductImageQuery {
    pub target_id: String,
    pub company_id: String,
    pub department_id: Option<String>,
    pub assignment_id: String,
    pub user_id: String,
    pub role: String,
    pub now: i64,
    pub permission: &'static str,
    pub branch_id: Option<String>,
}

/// Build the product query for one call. Pure: the permission is the
/// operation's POS permission, exactly as in TypeScript.
pub fn pos_product_image_query(
    actor: &PosProductImageActor,
    target_id: &str,
    operation: Operation,
    now: i64,
) -> PosProductImageQuery {
    PosProductImageQuery {
        target_id: target_id.to_owned(),
        company_id: actor.company_id.clone(),
        department_id: actor.department_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        user_id: actor.user_id.clone(),
        role: actor.role.clone(),
        now,
        permission: pos_product_image_required_permission(operation.is_read()),
        branch_id: actor.branch_id.clone(),
    }
}

/// POS product fact read (TypeScript `readPosProduct`). The
/// implementation executes the registered
/// `ATTACHMENT_POLICY_PRODUCT` statement on the caller's connection
/// with binds `(target_id, company_id, department_id, assignment_id,
/// user_id, role, now, now, permission, branch_id, branch_id,
/// branch_id)` and returns `None` when the
/// product/catalog/assignment/register witness does not hold; a
/// returned row is data, not a grant.
pub type PosProductImageFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait PosProductImageFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_pos_product<'a>(
        &'a mut self,
        query: &'a PosProductImageQuery,
    ) -> PosProductImageFactsReadFuture<'a, Option<PosProductImageFacts>, E>;
}

/// Authorize one POS product-image attachment target, mirroring the
/// TypeScript dispatcher branch and `authorizePosProductImageTarget`.
/// Returns `Ok(None)` — fall through, never deny — for any
/// `(target_type, purpose_key)` outside `product` / `product_image`
/// and whenever the permission-negative condition does not hold
/// (commerce holder, or no POS permission for this operation). Only
/// when the branch applies is the owner read performed, and its
/// missing row is the branch's only denial; owner read errors
/// propagate unchanged.
#[allow(clippy::too_many_arguments)]
pub async fn authorize_pos_product_image_attachment_target<E, F>(
    facts: &mut F,
    actor: &PosProductImageActor,
    target_type: &str,
    purpose_key: &str,
    target_id: &str,
    operation: Operation,
    now: i64,
) -> Result<Option<PosProductImageScope>, E>
where
    E: From<BusinessError>,
    F: PosProductImageFactsReadPort<E>,

{
    if target_kind(target_type, purpose_key).is_none()
        || !pos_product_image_applies(actor, operation)
    {
        return Ok(None);
    }
    let query = pos_product_image_query(actor, target_id, operation, now);
    let row = facts.read_pos_product(&query).await?;
    Ok(Some(pos_product_image_scope(operation, row.as_ref())?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> PosProductImageActor {
        PosProductImageActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("department".into()),
            assignment_id: "assignment-1".into(),
            role: "cashier".into(),
            permissions: vec!["pos.read".into()],
        }
    }

    #[test]
    fn query_carries_actor_identity_and_read_permission() {
        let query = pos_product_image_query(&actor(), "product-1", Operation::Read, 42);
        assert_eq!(query.target_id, "product-1");
        assert_eq!(query.company_id, "company");
        assert_eq!(query.department_id, Some("department".into()));
        assert_eq!(query.assignment_id, "assignment-1");
        assert_eq!(query.user_id, "user-1");
        assert_eq!(query.role, "cashier");
        assert_eq!(query.now, 42);
        assert_eq!(query.permission, "pos.read");
        assert_eq!(query.branch_id, Some("branch".into()));
    }

    #[test]
    fn query_selects_write_permission_for_non_read_operations() {
        let query = pos_product_image_query(&actor(), "product-1", Operation::Bind, 7);
        assert_eq!(query.permission, "pos.configure");
        assert_eq!(query.now, 7);
    }
}

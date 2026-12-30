//! Production `FrontCataloguePorts` supply over the owner Pg readers:
//! organization workspace choices / active companies / company brand /
//! published role permissions, the identity-access verified session,
//! and the identity-access holding access read for the per-location
//! Front role filter. Composition constructs this struct from its
//! registered pools and policy; it owns no SQL of its own.
use crate::application::front_quick_access::{
    front_company_locations, project_front_workspace, FrontActiveCompany, FrontCataloguePorts,
    FrontCompanyAppFact, FrontWorkspaceChoice,
};
use crate::domain::front_app::{
    front_location_scope, front_read_permission, FrontAppKind, FrontWorkspaceScope,
};
use erpx_identity_access_server::public::native_r3_account_quick_access::{
    PgQuickAccessAccess, PgQuickAccessSession,
};
use erpx_identity_access_server::public::native_r3_quick_access_ports::WorkspaceScope;
use erpx_organization_server::public::workspace_choices::{HoldingIdentity, PgWorkspaceChoices};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::sync::Arc;

/// Owner Pg supply for the Front company catalogue.
pub struct PgFrontCataloguePorts {
    choices: PgWorkspaceChoices,
    holdings: Vec<HoldingIdentity>,
    session: Arc<PgQuickAccessSession>,
    access: Arc<PgQuickAccessAccess>,
}

impl PgFrontCataloguePorts {
    pub fn new(
        choices: PgWorkspaceChoices,
        holdings: Vec<HoldingIdentity>,
        session: Arc<PgQuickAccessSession>,
        access: Arc<PgQuickAccessAccess>,
    ) -> Self {
        Self {
            choices,
            holdings,
            session,
            access,
        }
    }

    /// Raw user-scoped workspace-choice values for the verified
    /// session (TS `workspaceChoices()`).
    async fn raw_workspaces(&self, headers: &HeaderMap) -> Result<Vec<Value>, BusinessError> {
        let verified = self.session.session(headers).await?;
        self.choices
            .all(&self.holdings, &verified.user_id, self.session.now())
            .await
    }

    /// One location's Front role leg (`frontRoleState` options subset):
    /// department scopes never offer Front options, any access or
    /// permission failure drops the location, and a visible location
    /// needs an applicable option whose published role carries the
    /// `{app}.read` permission for this company.
    async fn location_visible(
        &self,
        holding: &str,
        company_id: &str,
        app: FrontAppKind,
        path: &str,
        headers: &HeaderMap,
    ) -> bool {
        let scope = match front_location_scope(holding, path) {
            Some(FrontWorkspaceScope::Holding { holding_slug }) => {
                WorkspaceScope::Holding { holding_slug }
            }
            Some(FrontWorkspaceScope::Branch {
                holding_slug,
                branch_slug,
            }) => WorkspaceScope::Branch {
                holding_slug,
                branch_slug,
            },
            Some(FrontWorkspaceScope::Department { .. }) | None => return false,
        };
        let Ok(facts) = self.access.access(headers, &scope).await else {
            return false;
        };
        if facts.company_id != company_id {
            return false;
        }
        let roles: Vec<String> = facts
            .options
            .iter()
            .filter(|option| option.applies)
            .map(|option| option.role.clone())
            .collect();
        if roles.is_empty() {
            return false;
        }
        let Ok(permissions) = self
            .choices
            .front_role_permissions(holding, company_id, &roles)
            .await
        else {
            return false;
        };
        let permission = front_read_permission(app);
        facts.options.iter().any(|option| {
            option.applies
                && permissions
                    .get(&option.role)
                    .is_some_and(|held| held.iter().any(|held| held == permission))
        })
    }
}

impl FrontCataloguePorts for PgFrontCataloguePorts {
    type Session = HeaderMap;

    async fn workspaces(
        &self,
        headers: &Self::Session,
    ) -> Result<Vec<FrontWorkspaceChoice>, BusinessError> {
        let mut out = Vec::new();
        for choice in self.raw_workspaces(headers).await? {
            out.push(project_front_workspace(&choice)?);
        }
        Ok(out)
    }

    async fn active_companies(
        &self,
        holding: &str,
        ids: &[String],
    ) -> Result<Vec<FrontActiveCompany>, BusinessError> {
        let rows = self.choices.front_active_companies(holding, ids).await?;
        Ok(rows
            .into_iter()
            .map(|row| FrontActiveCompany {
                id: row.id,
                slug: row.slug,
            })
            .collect())
    }

    async fn front_company_app(
        &self,
        holding: &str,
        slug: &str,
        app: FrontAppKind,
        headers: &Self::Session,
    ) -> Result<Option<FrontCompanyAppFact>, BusinessError> {
        let Some(brand) = self.choices.front_company_brand(holding, slug).await? else {
            return Ok(None);
        };
        let choices = self.raw_workspaces(headers).await?;
        let Some(choice) = choices
            .iter()
            .find(|choice| choice.get("holdingSlug").and_then(Value::as_str) == Some(holding))
        else {
            return Ok(None);
        };
        let Some(company) =
            choice
                .get("companies")
                .and_then(Value::as_array)
                .and_then(|companies| {
                    companies.iter().find(|company| {
                        company.get("id").and_then(Value::as_str) == Some(brand.id.as_str())
                    })
                })
        else {
            return Ok(None);
        };
        let mut locations = front_company_locations(company, holding);
        // Mirror TS: walk backwards so removals keep the surviving order.
        for index in (0..locations.len()).rev() {
            if !self
                .location_visible(holding, &brand.id, app, &locations[index].path, headers)
                .await
            {
                locations.remove(index);
            }
        }
        Ok(Some(FrontCompanyAppFact { locations }))
    }
}

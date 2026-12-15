//! Public owner port for the Front company catalogue
//! (`frontCompanyChoices` + `frontCompanyItems`). Composition supplies the
//! workspace/active-company/application ports and passes the resulting pin
//! ids as `available_ids` to the quick-access save command.

pub use crate::application::front_quick_access::{
    FrontActiveCompany, FrontCataloguePorts, FrontCompanyAppFact, FrontLocationFact,
    FrontWorkspaceChoice, FrontWorkspaceCompany, front_company_choices,
};
pub use crate::domain::front_quick_access::{
    FrontCompanyChoice, FrontCompanyItem, front_company_choice_ids, front_company_items,
};

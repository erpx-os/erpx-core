//! Public owner port for the Front company catalogue
//! (`frontCompanyChoices` + `frontCompanyItems`). Composition supplies the
//! workspace/active-company/application ports and passes the resulting pin
//! ids as `available_ids` to the quick-access save command.

pub use crate::application::front_quick_access::{
    front_company_choices, front_company_locations, project_front_workspace, FrontActiveCompany,
    FrontCataloguePorts, FrontCompanyAppFact, FrontLocationFact, FrontWorkspaceChoice,
    FrontWorkspaceCompany,
};
pub use crate::domain::front_quick_access::{
    front_action_ids, front_action_item_ids, front_company_choice_ids, front_company_items,
    FrontCompanyChoice, FrontCompanyItem,
};

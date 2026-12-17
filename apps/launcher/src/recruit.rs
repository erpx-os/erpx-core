use std::sync::Arc;

use dioxus::prelude::*;
use erpx_recruit_product_ui::{
    CandidatePipeline, HttpRecruitPort, RecruitHome, RecruitPort, RequisitionList,
};

#[component]
pub fn RecruitStandalone() -> Element {
    let stand = crate::select::stand("RECRUIT");
    let mut http = HttpRecruitPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("RECRUIT") {
        http = http.with_context(context);
    }
    let port: Arc<dyn RecruitPort> = Arc::new(http);
    rsx! {
        { RecruitHome(port.clone(), stand.slug.clone()) }
        { RequisitionList(port.clone(), stand.slug.clone()) }
        { CandidatePipeline(port, stand.slug) }
    }
}

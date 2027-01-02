pub mod port;
pub mod screens;
pub mod applications;
pub mod candidates;
pub mod documents;
pub mod hire;
pub mod home;
pub mod offers;
pub mod pipeline;
pub mod privacy;
pub mod proposals;
mod proposals_port;
pub mod requisitions;
pub mod shared;

use dioxus::prelude::*;

pub use port::{
    Application, ApplicationAction, ApplicationDetail, ApplicationDocumentContext,
    ApplicationEvent, ApplicationPage, ApplicationReceipt, BytesTransport, Candidate,
    CandidatePrivacy, CandidateReceipt, DocumentLink, DocumentPage, DocumentReservation,
    DocumentSet, DocumentUpload, HireConsume, HireConsumed, HireHandoff, HireHandoffDetail,
    HireHandoffQueueRow, HirePayGroupCreate, HirePayGroupCreated, HirePayGroupOption,
    HirePersonMatch, HirePurchase, HireReceipt, HireWorkspace, HireWorkspaceHandoff,
    HttpRecruitPort, Offer, OfferAction, OfferReceipt, Owner, PrivacyAction, PrivacyEvent,
    PrivacyPurchase, PrivacyReceipt, Proposal, ProposalAction, ProposalReceipt, Recommendation,
    RecruitError, RecruitPort, Requisition, RequisitionAction, RequisitionDetail,
    RequisitionEvent, RequisitionPage, RequisitionReceipt, UploadFile, Workspace,
    CANDIDATE_DOCUMENT_PURPOSES, OFFER_DOCUMENT_PURPOSE, UPLOAD_MAX_BYTES, document_key,
    upload_file_ok, upload_media_type, HIRE_PAY_GROUP_FREQUENCIES, HIRE_PRORATION_METHODS,
};
pub use screens::{
    ApplicationList, ApplicationRecord, ApplicationRecordPane, ApplicationRecordPaneSection,
    ApplicationRecordSection, CANDIDATE_DOCUMENT_DESCRIPTIONS, CANDIDATE_DOCUMENT_LABELS,
    CandidatePipeline,
    CandidatePrivacyRecord, CandidatePrivacyRecordPane, CandidatePrivacyRecordPaneSection,
    CandidatePrivacyRecordSection,
    CandidateRecord, CandidateRecordPane, CandidateRecordPaneSection, CandidateRecordSection,
    DocumentAddDraft, DocumentBindDraft, DocumentKind, DocumentSection, HireConsumeDraft,
    HireConsumeForm, HireHandoffQueue, HireHandoffRecord, HireHandoffRecordPane,
    HireHandoffRecordPaneSection, HireHandoffRecordSection, HirePayGroupDraft,
    HirePayGroupForm, HireWorkspaceActions, RecruitHome, RequisitionList, RequisitionRecord,
    RequisitionRecordPane, RequisitionRecordPaneSection, RequisitionRecordSection,
    application_view, can_bind_document_set, can_consume_hire_handoff,
    can_create_hire_pay_group,
    can_manage_candidate_documents, can_manage_offer_documents, can_read_candidate_documents,
    can_read_offer_documents, candidate_document_description, candidate_document_label,
    candidate_document_visibility, candidate_row, candidate_rows, candidate_view, document_active,
    document_add_key, document_bind_key, document_download_ok, document_lines,
    document_preview_ok, hire_consume_key, hire_delivery_notice, hire_handoff_view,
    hire_pay_group_key, hire_pay_group_row, hire_person_row, plan_document_add,
    plan_document_bind, plan_hire_consume, plan_hire_pay_group_create, purchase_ok,
    review_purchase_ok, size_text,
    HIRE_DELIVERY_NOTICE, OFFER_DOCUMENT_DESCRIPTION,
};

#[component]
pub fn RecruitRoot(children: Element) -> Element {
    rsx! {
        a { href: "#workspace-content", "Skip to main content" }
        main { id: "workspace-content", tabindex: "-1",
            {children}
        }
    }
}

#[cfg(test)]
mod tests {
    const SOURCE: &str = include_str!("lib.rs");

    #[test]
    fn root_skip_link_targets_main_landmark() {
        assert!(SOURCE.contains("href: \"#workspace-content\""));
        assert!(SOURCE.contains("main { id: \"workspace-content\", tabindex: \"-1\""));
        assert!(SOURCE.contains("\"Skip to main content\""));
    }
}

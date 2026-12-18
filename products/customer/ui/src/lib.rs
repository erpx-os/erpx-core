pub mod attachments;
pub mod booking;
pub mod duplicates;
pub mod forms;
pub mod legal_portal;
pub mod notes;
pub mod port;
pub mod portal_enroll;
pub mod public_route;
pub mod quick_access;
pub mod screens;
pub mod tickets;

pub use attachments::{
    AttachmentPort, BytesTransport, EvidenceReservation, EvidenceUpload, EvidenceUploadForm,
    HttpAttachmentPort, LinkStatus, UPLOAD_MAX_BYTES, UploadFile, UploadIntent, UploadView,
    evidence_create_key, evidence_reserve_key, evidence_set_for_upload, evidence_withdraw_key,
    upload_file_ok, upload_media_type, upload_view_for,
};
pub use booking::{
    BookingPanel, BookingPort, GuestInput, Hotel, HttpBookingPort, ManagedBooking, OfferGroup,
    Quote, Quoted, Receipt, RoomSelection, SearchInput,
};
pub use duplicates::{
    CustomerDuplicates, DupChangeInput, DupChangeIntent, DupChangeView, DupCustomer, DupDetail,
    DupEvent, DupReceipt, DupRequestInput, DupRequestIntent, DupRequestView, DupReview, DupRow,
    DupWorkspace, dup_action_label, dup_action_status, dup_allowed_actions, dup_change_body,
    dup_change_input_for, dup_change_key, dup_change_view_for, dup_evidence_error, dup_pair_error,
    dup_reason_error, dup_request_body, dup_request_key, dup_request_view_for,
};
pub use forms::{
    HttpPublicFormPort, PublicCustomerForm, PublicFormConfig, PublicFormError, PublicFormPort,
    PublicPresentation, PublicReceipt,
};
pub use legal_portal::{
    EnrollIntent, EnrollOutcome, EnrollView, HttpLegalPortalPort, LegalDetail, LegalEnrollForm,
    LegalPortalHome, LegalPortalPort, LegalPreference, LegalPurchase, LegalShare, LegalSnapshot,
    enroll_name_error, enroll_password_error, enroll_view_for, is_pinned, pinned_share_ids,
    valid_enroll_inputs, valid_share_id,
};
pub use notes::{
    CustomerNotes, NoteChangeInput, NoteCreateInput, NoteHistory, NoteOrder, NoteResult, NoteRow,
    NoteSource, NotesView, occurred_ms,
};
pub use port::{
    AckOutcome, Customer, CustomerError, CustomerPage, CustomerPort, Doc, DocPage, Fut,
    HttpCustomerPort, OrgChoice, OrgList, OrgSwitch, PortalOutcome, Shared, SupportEvidenceLink,
    SupportEvidenceSet, TimelineDetail, TimelineItem, TimelinePage,
};
pub use portal_enroll::{
    AcceptIntent, AcceptView, HttpPortalEnrollPort, PortalAccept, PortalEnrollForm, PortalEnrollPort,
    PortalSignup, SignupIntent, SignupView, accept_view_for, signup_name_error, signup_password_error,
    signup_view_for, token_ok, valid_accept_inputs, valid_signup_inputs,
};
pub use public_route::{AttemptToken, EnrollToken, PublicRoute, PublicRouteError};
pub use quick_access::{
    QuickAccess, QuickIntent, QuickView, pin_id_of, pins_dirty, quick_key, quick_view_for,
    toggle_pin,
};
pub use screens::{
    CustomerHome, CustomerHomeWithPorts, CustomerList, CustomerPublicRoute, CustomerRecord,
    CustomerRouteUnavailable, DocList, DocRecord, HomePorts,
};
pub use tickets::{HttpTicketPort, TicketList, TicketPort, TicketRecord};

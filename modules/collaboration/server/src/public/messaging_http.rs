//! Messaging owner HTTP ingress including teams, channels and the Files port.
pub const CONTRACT_VERSION: &str = "collaboration.messaging.http.v1";

pub use crate::adapters::messaging_http::{
    FileQuery, HistoryQuery, MessagingAttachmentKind, MessagingAttachmentReply,
    MessagingChannelsData, MessagingFileBinding, MessagingFileContent, MessagingFileDiscardReceipt,
    MessagingFileDiscardRequest, MessagingFileUploadReceipt, MessagingFileUploadRequest,
    MessagingFilesBindRequest, MessagingFilesContentRequest, MessagingFilesPort,
    MessagingFilesUploadRequest, MessagingHistoryData, MessagingHttpAttachmentRequest,
    MessagingHttpBackend, MessagingHttpCommand, MessagingHttpCommandRequest, MessagingHttpFuture,
    MessagingHttpReadReply, MessagingHttpReadRequest, MessagingHttpReceipt, MessagingHttpState,
    MessagingHttpTarget, MessagingMembersData, MessagingOverviewData, MessagingPeopleRequest,
    MessagingReadKind, PeopleQueryParams, bind_attachment, create_channel, create_room, create_team,
    discard_file, manage_room, manage_team, mark_read, messaging_router, read_channels, read_file,
    read_history, read_overview, read_people, read_room_members, read_team_members, send_message,
    upload_file,
};
pub use crate::adapters::messaging_http_wire::{
    DecodedMessagingCommand, decode_room_command, decode_team_command,
};
pub use crate::adapters::messaging_teams::{ChannelView, CurrentTeamEffects};

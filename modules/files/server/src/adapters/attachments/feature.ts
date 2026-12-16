import "server-only";
import {ApiError} from "@erpx/platform-runtime-server/public/http";
import {createAttachmentFeatures,type AttachmentEnvironment} from "@erpx/files-server/domain/attachments/feature";
export {ATTACHMENT_RESERVATION_MS} from "@erpx/files-server/domain/attachments/feature";
const features=createAttachmentFeatures((status,code,message)=>new ApiError(status,code,message));
export function attachmentsV2Enabled(environment:AttachmentEnvironment=process.env){return features.attachmentsV2Enabled(environment);}
export function attachmentsV2ReadOnly(environment:AttachmentEnvironment=process.env){return features.attachmentsV2ReadOnly(environment);}
export function attachmentsV2Readable(environment:AttachmentEnvironment=process.env){return features.attachmentsV2Readable(environment);}
export function attachmentUploadsFrozen(environment:AttachmentEnvironment=process.env){return features.attachmentUploadsFrozen(environment);}
export function requireAttachmentsV2(environment:AttachmentEnvironment=process.env){return features.requireAttachmentsV2(environment);}
export function requireAttachmentsV2Read(environment:AttachmentEnvironment=process.env){return features.requireAttachmentsV2Read(environment);}

import type {SqlDatabase} from '@erpx/platform-runtime-server/public/runtime/types';import {readNativeQualityScope} from './native-quality-scope';
export function legacyAttachmentScopequality(db:SqlDatabase,kind:string,id:string){if(kind!=="quality_hold")return Promise.resolve(null);return readNativeQualityScope("quality_rd_legacy_attachment_scope",[id],db);}

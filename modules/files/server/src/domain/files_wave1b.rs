//! Native-owned Files wave-1b write kinds and exact owner SQL.
//! One allow-listed kind maps to one authoritative SQL statement executed in Rust.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub const SR_001: &str = "SR_001";
const SQL_SR_001: &str = "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at)           SELECT $1,company_id,id,$2,'set.reused',jsonb_build_object('requestedSetId',$3::text)::text,$4 FROM attachment_sets WHERE id=$5 AND company_id=$6 AND created_by=$7 AND state='draft'"; // binds=7
pub const SR_002: &str = "SR_002";
const SQL_SR_002: &str = "INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,target_id,component_kind,component_ref,purpose_key,         expected_target_version,policy_version,classification,audience_json,retention_policy_key,retention_policy_version,retain_until,destruction_mode,         required_count,max_files,state,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,'draft',$20,$21,$22)"; // binds=22
pub const SR_003: &str = "SR_003";
const SQL_SR_003: &str = "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7)"; // binds=7
pub const SR_004: &str = "SR_004";
const SQL_SR_004: &str = "INSERT INTO attachment_links(id,set_id,caption,state,supersedes_link_id,created_by,created_at,expires_at) VALUES($1,$2,$3,'draft',$4,$5,$6,$7)"; // binds=7
pub const SR_005: &str = "SR_005";
const SQL_SR_005: &str = "INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at,         owner_version,attachment_set_id,attachment_link_id,company_id,quarantine_key) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)"; // binds=18
pub const SR_006: &str = "SR_006";
const SQL_SR_006: &str = "UPDATE attachment_links SET upload_intent_id=$1 WHERE id=$2"; // binds=2
pub const SR_007: &str = "SR_007";
const SQL_SR_007: &str = "INSERT INTO attachment_events(id,company_id,link_id,set_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)"; // binds=8
pub const SR_008: &str = "SR_008";
const SQL_SR_008: &str = "INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,           company_id,detected_media_type,source_state) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,'quarantined')"; // binds=15
pub const SR_009: &str = "SR_009";
const SQL_SR_009: &str = "UPDATE upload_intents SET status='uploaded',actual_bytes=$1,checksum_sha256=$2,detected_media_type=$3,final_key=$4,updated_at=$5 WHERE id=$6 AND company_id=$7 AND status='pending'"; // binds=7
pub const SR_010: &str = "SR_010";
const SQL_SR_010: &str = "INSERT INTO attachment_scan_attempts(id,attachment_id,attempt,state,created_at) VALUES($1,$2,1,'pending',$3)"; // binds=3
pub const SR_011: &str = "SR_011";
const SQL_SR_011: &str = "INSERT INTO attachment_storage_ledger(id,company_id,attachment_id,variant,object_key,bytes,state,created_at) VALUES($1,$2,$3,'original',$4,$5,'stored',$6)"; // binds=6
pub const SR_012: &str = "SR_012";
const SQL_SR_012: &str = "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)"; // binds=9
pub const SR_013: &str = "SR_013";
const SQL_SR_013: &str = "INSERT INTO attachment_access_events(id,company_id,attachment_id,link_id,actor_id,variant,outcome,created_at) SELECT $1,$2,$3,$4,$5, 'status','allowed',$6 WHERE $7::text IS NOT NULL"; // binds=7
pub const SR_014: &str = "SR_014";
const SQL_SR_014: &str = "INSERT INTO attachment_access_events(id,company_id,attachment_id,link_id,actor_id,variant,outcome,created_at) VALUES($1,$2,$3,$4,$5,$6, 'allowed',$7)"; // binds=7
pub const SR_015: &str = "SR_015";
const SQL_SR_015: &str = "INSERT INTO attachment_access_events(id,company_id,attachment_id,link_id,actor_id,variant,outcome,reason,created_at) VALUES($1,$2,$3,$4,$5,$6,'denied',$7,$8)"; // binds=8
pub const SR_016: &str = "SR_016";
const SQL_SR_016: &str = "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7)"; // binds=7
pub const SR_017: &str = "SR_017";
const SQL_SR_017: &str =
    "UPDATE attachment_sets SET updated_at=$1 WHERE id=$2 AND company_id=$3 AND state='draft'"; // binds=3
pub const SR_018: &str = "SR_018";
const SQL_SR_018: &str = "INSERT INTO attachment_links(id,set_id,attachment_id,caption,state,created_by,created_at,expires_at) VALUES($1,$2,$3,$4,'draft',$5,$6,$7)"; // binds=7
pub const SR_019: &str = "SR_019";
const SQL_SR_019: &str = "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)"; // binds=9
pub const SR_020: &str = "SR_020";
const SQL_SR_020: &str = "UPDATE attachment_sets SET state='bound',bound_at=$1,bound_command_id=$2,updated_at=$3 WHERE id=$4 AND company_id=$5 AND state='draft'"; // binds=5
pub const SR_021: &str = "SR_021";
const SQL_SR_021: &str = "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7)"; // binds=7
pub const SR_022: &str = "SR_022";
const SQL_SR_022: &str = "INSERT INTO attachment_publications(id,company_id,source_link_id,target_type,target_id,derivative_object_key,derivative_media_type,derivative_checksum_sha256,         derivative_bytes,alt_text,ordinal,revision,state,created_by,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12, 'draft',$13,$14)"; // binds=14
pub const SR_023: &str = "SR_023";
const SQL_SR_023: &str = "INSERT INTO attachment_publication_orders(company_id,target_type,target_id,version,updated_by,updated_at) VALUES($1,$2,$3,1,$4,$5) ON CONFLICT(company_id,target_type,target_id) DO NOTHING"; // binds=5
pub const SR_024: &str = "SR_024";
const SQL_SR_024: &str = "INSERT INTO attachment_storage_ledger(id,company_id,attachment_id,variant,object_key,bytes,state,created_at) VALUES($1,$2,$3,'publication',$4,$5,'stored',$6)"; // binds=6
pub const SR_025: &str = "SR_025";
const SQL_SR_025: &str = "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)"; // binds=8
pub const SR_026: &str = "SR_026";
const SQL_SR_026: &str = "UPDATE attachment_publications SET state='revoked',revoked_by=$1,revoked_at=$2,revocation_reason=$3 WHERE id=$4 AND company_id=$5 AND state='approved'"; // binds=5
pub const SR_027: &str = "SR_027";
const SQL_SR_027: &str = "INSERT INTO attachment_events(id,company_id,link_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(id) DO NOTHING"; // binds=7
pub const SR_028: &str = "SR_028";
const SQL_SR_028: &str =
    "UPDATE attachment_publications SET ordinal=$1 WHERE id=$2 AND company_id=$3"; // binds=3
pub const SR_029: &str = "SR_029";
const SQL_SR_029: &str = "INSERT INTO attachment_publication_orders(company_id,target_type,target_id,version,updated_by,updated_at) VALUES($1,$2,$3,2,$4,$5) ON CONFLICT(company_id,target_type,target_id) DO UPDATE SET version=attachment_publication_orders.version+1,updated_by=excluded.updated_by,updated_at=excluded.updated_at WHERE attachment_publication_orders.version=$6"; // binds=6
pub const SR_030: &str = "SR_030";
const SQL_SR_030: &str = "INSERT INTO attachment_events(id,company_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6)"; // binds=6
pub const SR_031: &str = "SR_031";
const SQL_SR_031: &str = "UPDATE attachment_publications SET state='approved',approved_by=$1,approved_at=$2 WHERE id=$3 AND company_id=$4 AND state='draft'"; // binds=4
pub const SR_032: &str = "SR_032";
const SQL_SR_032: &str = "INSERT INTO attachment_events(id,company_id,link_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(id) DO NOTHING"; // binds=7
pub const SR_033: &str = "SR_033";
const SQL_SR_033: &str = "UPDATE attachments SET source_state='scanning' WHERE id=$1 AND source_state IN ('quarantined','scan_error')"; // binds=1
pub const SR_034: &str = "SR_034";
const SQL_SR_034: &str = "UPDATE attachment_scan_attempts SET state='infected',scanner_engine=$1,scanner_signature=$2,scanner_definition_at=$3,result_code='FOUND',completed_at=$4,claim_until=NULL WHERE id=$5 AND lease_token=$6"; // binds=6
pub const SR_035: &str = "SR_035";
const SQL_SR_035: &str = "UPDATE attachments SET source_state='malware_rejected',detected_media_type=COALESCE(detected_media_type,$1),scanned_at=$2,scanner_definition_at=$3 WHERE id=$4"; // binds=4
pub const SR_036: &str = "SR_036";
const SQL_SR_036: &str = "INSERT INTO attachment_events(id,company_id,attachment_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7)"; // binds=7
pub const SR_037: &str = "SR_037";
const SQL_SR_037: &str = "UPDATE attachment_scan_attempts SET state='clean',scanner_engine=$1,scanner_signature=NULL,scanner_definition_at=$2,result_code='OK',completed_at=$3,claim_until=NULL WHERE id=$4 AND lease_token=$5"; // binds=5
pub const SR_038: &str = "SR_038";
const SQL_SR_038: &str = "UPDATE attachments SET source_state='available',detected_media_type=COALESCE(detected_media_type,$1),scanned_at=$2,scanner_definition_at=$3,preview_object_key=$4,preview_media_type=$5,preview_checksum_sha256=$6,preview_bytes=$7 WHERE id=$8"; // binds=8
pub const SR_039: &str = "SR_039";
const SQL_SR_039: &str = "UPDATE upload_intents SET status='ready',updated_at=$1 WHERE id=$2"; // binds=2
pub const SR_040: &str = "SR_040";
const SQL_SR_040: &str =
    "UPDATE attachment_links SET expires_at=$1 WHERE upload_intent_id=$2 AND state='draft'"; // binds=2
pub const SR_041: &str = "SR_041";
const SQL_SR_041: &str = "INSERT INTO attachment_events(id,company_id,attachment_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7)"; // binds=7
pub const SR_042: &str = "SR_042";
const SQL_SR_042: &str = "INSERT INTO attachment_storage_ledger(id,company_id,attachment_id,variant,object_key,bytes,state,created_at) VALUES($1,$2,$3,'preview',$4,$5,'stored',$6)"; // binds=6
pub const SR_043: &str = "SR_043";
const SQL_SR_043: &str = "UPDATE attachment_scan_attempts SET state='error',error_code=$1,completed_at=$2,claim_until=NULL WHERE id=$3 AND lease_token=$4"; // binds=4
pub const SR_044: &str = "SR_044";
const SQL_SR_044: &str = "UPDATE attachments SET source_state='scan_error' WHERE id=$1"; // binds=1
pub const SR_045: &str = "SR_045";
const SQL_SR_045: &str = "INSERT INTO attachment_events(id,company_id,attachment_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7)"; // binds=7
pub const SR_046: &str = "SR_046";
const SQL_SR_046: &str = "INSERT INTO attachment_scan_attempts(id,attachment_id,attempt,state,created_at) VALUES($1,$2,$3,'pending',$4)"; // binds=4
pub const SR_047: &str = "SR_047";
const SQL_SR_047: &str = "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,action,details_json,created_at) SELECT $1,company_id,$2,$3,$4,$5,$6,$7,$8 FROM attachment_sets WHERE id=$9"; // binds=9
pub const SR_048: &str = "SR_048";
const SQL_SR_048: &str = "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,'system:jobs','set.expired','{}',$4)"; // binds=4
pub const SR_049: &str = "SR_049";
const SQL_SR_049: &str = "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,'system:jobs','link.expired','{}',$6)"; // binds=6
pub const SR_050: &str = "SR_050";
const SQL_SR_050: &str = "INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,'system:jobs','set.expired','{}',$4)"; // binds=4
pub const SR_051: &str = "SR_051";
const SQL_SR_051: &str = "UPDATE attachments SET source_state='destroyed',destroyed_at=$1 WHERE id=$2 AND source_state='available' AND legal_hold=0 RETURNING company_id"; // binds=2
pub const SR_052: &str = "SR_052";
const SQL_SR_052: &str = "UPDATE attachment_storage_ledger SET state='destroyed',destroyed_at=$1 WHERE attachment_id=$2 AND state<>'destroyed'"; // binds=2
pub const SR_053: &str = "SR_053";
const SQL_SR_053: &str = "INSERT INTO attachment_events(id,company_id,attachment_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,'system:jobs','source.destroyed','{}',$4)"; // binds=4
pub const SR_054: &str = "SR_054";
const SQL_SR_054: &str = "INSERT INTO attachment_events(id,company_id,attachment_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,'system:jobs','source.bytes_deleted','{}',$4) ON CONFLICT(id) DO NOTHING"; // binds=4
pub const SR_055: &str = "SR_055";
const SQL_SR_055: &str = "INSERT INTO attachment_events(id,company_id,attachment_id,actor_id,action,details_json,created_at) SELECT $1,company_id,$2,'system:jobs','source.byte_delete_failed',$3,$4 FROM attachments WHERE id=$5"; // binds=5
pub const MIG_001: &str = "MIG_001";
const SQL_MIG_001: &str = "INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,retention_policy_key,retention_policy_version,retain_until,destruction_mode,required_count,max_files,state,created_by,created_at,updated_at,bound_at,bound_command_id)         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15::bigint,$16::bigint,$17,$18,$19,'draft',$20,$21,$22,NULL,NULL) ON CONFLICT(id) DO NOTHING"; // binds=22
pub const SR_068: &str = "SR_068";
const SQL_SR_068: &str = "WITH tgt AS (SELECT $1::bigint AS now, $2::text AS company_id, $3::text AS target_id, $4::bigint AS arg4), guarded AS (SELECT 1 FROM tgt WHERE EXISTS(SELECT 1 FROM leave_requests lr WHERE lr.id=tgt.target_id AND lr.company_id=tgt.company_id)), expired_links AS (UPDATE attachment_links link SET state='expired' FROM attachment_sets set_row, tgt WHERE link.set_id=set_row.id AND set_row.company_id=tgt.company_id AND set_row.target_type='leave_request' AND set_row.target_id=tgt.target_id AND set_row.state='draft' AND erpx_files_legacy_cleanup_set_allowed(set_row.id) AND link.state='draft' AND link.expires_at<=tgt.now AND EXISTS(SELECT 1 FROM guarded) RETURNING link.id,link.set_id,link.attachment_id), link_events AS (INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,action,details_json,created_at) SELECT 'attachment-event-'||gen_random_uuid()::text,set_row.company_id,expired_links.attachment_id,expired_links.id,expired_links.set_id,'system:jobs','link.expired','{}',tgt.now FROM expired_links JOIN attachment_sets set_row ON set_row.id=expired_links.set_id, tgt), expired_intents AS (UPDATE upload_intents intent SET status='expired',updated_at=tgt.now FROM attachment_sets set_row, tgt WHERE intent.attachment_set_id=set_row.id AND set_row.company_id=tgt.company_id AND set_row.target_type='leave_request' AND set_row.target_id=tgt.target_id AND set_row.state='draft' AND erpx_files_legacy_cleanup_set_allowed(set_row.id) AND intent.status='pending' AND intent.expires_at<=tgt.now AND EXISTS(SELECT 1 FROM guarded) RETURNING 1), expired_sets AS (UPDATE attachment_sets set_row SET state='expired',updated_at=tgt.now FROM tgt WHERE set_row.company_id=tgt.company_id AND set_row.target_type='leave_request' AND set_row.target_id=tgt.target_id AND set_row.state='draft' AND erpx_files_legacy_cleanup_set_allowed(set_row.id) AND NOT EXISTS(SELECT 1 FROM attachment_links active WHERE active.set_id=set_row.id AND active.state IN ('draft','bound')) AND ((EXISTS(SELECT 1 FROM attachment_links any_link WHERE any_link.set_id=set_row.id) AND NOT EXISTS(SELECT 1 FROM attachment_links future_link WHERE future_link.set_id=set_row.id AND future_link.expires_at>tgt.now)) OR (NOT EXISTS(SELECT 1 FROM attachment_links any_link WHERE any_link.set_id=set_row.id) AND set_row.created_at<=tgt.arg4)) AND EXISTS(SELECT 1 FROM guarded) RETURNING set_row.id,set_row.company_id), set_events AS (INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) SELECT 'attachment-event-'||gen_random_uuid()::text,expired_sets.company_id,expired_sets.id,'system:jobs','set.expired','{}',tgt.now FROM expired_sets, tgt) SELECT COALESCE(json_agg(json_build_object('links',(SELECT COALESCE(json_agg(expired_links),'[]'::json) FROM expired_links),'sets',(SELECT COALESCE(json_agg(expired_sets),'[]'::json) FROM expired_sets))),'[]'::json)::text FROM (SELECT 1) anchor"; // binds=4
pub const SR_065: &str = "SR_065";
const SQL_SR_065: &str = "WITH expired AS (UPDATE attachment_links link SET state='expired' FROM attachment_sets set_row WHERE link.set_id=set_row.id AND set_row.target_type<>'leave_request' AND erpx_files_legacy_cleanup_set_allowed(set_row.id) AND link.state='draft' AND link.expires_at<=$1 RETURNING link.id,link.set_id,link.attachment_id), events AS (INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,action,details_json,created_at) SELECT 'attachment-event-'||gen_random_uuid()::text,set_row.company_id,expired.attachment_id,expired.id,expired.set_id,'system:jobs','link.expired','{}',$1 FROM expired JOIN attachment_sets set_row ON set_row.id=expired.set_id) SELECT COALESCE(json_agg(expired),'[]'::json)::text FROM expired"; // binds=1
pub const SR_067: &str = "SR_067";
const SQL_SR_067: &str = "WITH expired AS (UPDATE attachment_sets s SET state='expired',updated_at=$1 WHERE s.state='draft' AND s.target_type<>'leave_request' AND erpx_files_legacy_cleanup_set_allowed(s.id) AND NOT EXISTS(SELECT 1 FROM attachment_links active WHERE active.set_id=s.id AND active.state IN ('draft','bound')) AND ((EXISTS(SELECT 1 FROM attachment_links any_link WHERE any_link.set_id=s.id) AND NOT EXISTS(SELECT 1 FROM attachment_links future_link WHERE future_link.set_id=s.id AND future_link.expires_at>$2)) OR (NOT EXISTS(SELECT 1 FROM attachment_links any_link WHERE any_link.set_id=s.id) AND s.created_at<=$3)) RETURNING id,company_id), events AS (INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) SELECT 'attachment-event-'||gen_random_uuid()::text,expired.company_id,expired.id,'system:jobs','set.expired','{}',$1 FROM expired) SELECT COALESCE(json_agg(expired),'[]'::json)::text FROM expired"; // binds=3
pub const SR_059: &str = "SR_059";
const SQL_SR_059: &str = "WITH expired AS (UPDATE attachment_links link SET state='expired' FROM attachment_sets set_row WHERE link.set_id=set_row.id AND set_row.target_type<>'leave_request' AND erpx_files_legacy_cleanup_set_allowed(set_row.id) AND link.state='draft' AND link.expires_at<=$1 RETURNING link.id,link.set_id,link.attachment_id) SELECT COALESCE(json_agg(expired),'[]'::json)::text FROM expired"; // binds=1
pub const SR_060: &str = "SR_060";
const SQL_SR_060: &str = "WITH expired AS (UPDATE upload_intents intent SET status='expired',updated_at=$1 WHERE intent.attachment_set_id IS NOT NULL AND intent.status='pending' AND intent.expires_at<=$2 AND erpx_files_legacy_cleanup_set_allowed(intent.attachment_set_id) AND NOT EXISTS(SELECT 1 FROM attachment_sets set_row WHERE set_row.id=intent.attachment_set_id AND set_row.target_type='leave_request') RETURNING 1) SELECT COALESCE(json_agg(expired),'[]'::json)::text FROM expired"; // binds=2
pub const SR_061: &str = "SR_061";
const SQL_SR_061: &str = "WITH expired AS (UPDATE attachment_sets s SET state='expired',updated_at=$1 WHERE s.state='draft' AND s.target_type<>'leave_request' AND erpx_files_legacy_cleanup_set_allowed(s.id) AND NOT EXISTS(SELECT 1 FROM attachment_links active WHERE active.set_id=s.id AND active.state IN ('draft','bound')) AND ((EXISTS(SELECT 1 FROM attachment_links any_link WHERE any_link.set_id=s.id) AND NOT EXISTS(SELECT 1 FROM attachment_links future_link WHERE future_link.set_id=s.id AND future_link.expires_at>$2)) OR (NOT EXISTS(SELECT 1 FROM attachment_links any_link WHERE any_link.set_id=s.id) AND s.created_at<=$3)) RETURNING id,company_id) SELECT COALESCE(json_agg(expired),'[]'::json)::text FROM expired"; // binds=3
pub const SR_062: &str = "SR_062";
const SQL_SR_062: &str = "WITH expired AS (UPDATE attachment_links link SET state='expired' FROM attachment_sets set_row WHERE link.set_id=set_row.id AND set_row.company_id=$1 AND set_row.target_type='leave_request' AND set_row.target_id=$2 AND set_row.state='draft' AND erpx_files_legacy_cleanup_set_allowed(set_row.id) AND link.state='draft' AND link.expires_at<=$3 RETURNING link.id,link.set_id,link.attachment_id) SELECT COALESCE(json_agg(expired),'[]'::json)::text FROM expired"; // binds=3
pub const SR_063: &str = "SR_063";
const SQL_SR_063: &str = "WITH expired AS (UPDATE upload_intents intent SET status='expired',updated_at=$1 FROM attachment_sets set_row WHERE intent.attachment_set_id=set_row.id AND set_row.company_id=$2 AND set_row.target_type='leave_request' AND set_row.target_id=$3 AND set_row.state='draft' AND erpx_files_legacy_cleanup_set_allowed(set_row.id) AND intent.status='pending' AND intent.expires_at<=$4 RETURNING 1) SELECT COALESCE(json_agg(expired),'[]'::json)::text FROM expired"; // binds=4
pub const SR_064: &str = "SR_064";
const SQL_SR_064: &str = "WITH expired AS (UPDATE attachment_sets set_row SET state='expired',updated_at=$1 WHERE set_row.company_id=$2 AND set_row.target_type='leave_request' AND set_row.target_id=$3 AND set_row.state='draft' AND erpx_files_legacy_cleanup_set_allowed(set_row.id) AND NOT EXISTS(SELECT 1 FROM attachment_links active WHERE active.set_id=set_row.id AND active.state IN ('draft','bound')) AND ((EXISTS(SELECT 1 FROM attachment_links any_link WHERE any_link.set_id=set_row.id) AND NOT EXISTS(SELECT 1 FROM attachment_links future_link WHERE future_link.set_id=set_row.id AND future_link.expires_at>$4)) OR (NOT EXISTS(SELECT 1 FROM attachment_links any_link WHERE any_link.set_id=set_row.id) AND set_row.created_at<=$5)) RETURNING set_row.id,set_row.company_id) SELECT COALESCE(json_agg(expired),'[]'::json)::text FROM expired"; // binds=5
pub const SR_056: &str = "SR_056";
const SQL_SR_056: &str = "UPDATE attachment_links l SET attachment_id=$1 FROM attachment_sets s WHERE l.id=$2 AND l.set_id=s.id AND s.company_id=$3 AND l.state='draft'"; // binds=3
pub const SR_057: &str = "SR_057";
const SQL_SR_057: &str = "UPDATE attachment_links l SET attachment_id=$1 FROM attachment_sets s WHERE l.id=$2 AND l.set_id=s.id AND s.company_id=$3 AND l.state='draft' AND s.state='draft'"; // binds=3
pub const SR_058: &str = "SR_058";
const SQL_SR_058: &str = "UPDATE attachment_links l SET state='bound',bound_at=$1,binding_type=$2,binding_id=$3 FROM attachment_sets s WHERE l.id=$4 AND l.set_id=s.id AND s.company_id=$5 AND l.state='draft'"; // binds=5
pub const MIG_002: &str = "MIG_002";
const SQL_MIG_002: &str = "INSERT INTO attachment_links(id,set_id,state,created_by,created_at,expires_at) VALUES($1,$2,'draft',$3,$4,$5) ON CONFLICT(id) DO NOTHING"; // binds=5
pub const MIG_003: &str = "MIG_003";
const SQL_MIG_003: &str = "INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,actual_bytes,checksum_sha256,staging_key,final_key,revision,status,created_by,expires_at,created_at,updated_at,owner_version,attachment_set_id,attachment_link_id,company_id,quarantine_key)         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12, 'uploaded',$13,$14,$15,$16,$17,$18,$19,$20,$21) ON CONFLICT(id) DO NOTHING"; // binds=21
pub const MIG_004: &str = "MIG_004";
const SQL_MIG_004: &str =
    "UPDATE attachment_links SET upload_intent_id=$1 WHERE id=$2 AND upload_intent_id IS NULL"; // binds=2
pub const MIG_005: &str = "MIG_005";
const SQL_MIG_005: &str = "INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,legal_hold,created_at,company_id,source_state)         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13, $14,$15,'quarantined') ON CONFLICT(id) DO NOTHING"; // binds=15
pub const MIG_006: &str = "MIG_006";
const SQL_MIG_006: &str =
    "UPDATE attachment_links SET attachment_id=$1 WHERE id=$2 AND attachment_id IS NULL"; // binds=2
pub const MIG_007: &str = "MIG_007";
const SQL_MIG_007: &str = "INSERT INTO attachment_scan_attempts(id,attachment_id,attempt,state,created_at) VALUES($1,$2,1,'pending',$3) ON CONFLICT(attachment_id,attempt) DO NOTHING"; // binds=3
pub const MIG_008: &str = "MIG_008";
const SQL_MIG_008: &str = "INSERT INTO attachment_storage_ledger(id,company_id,attachment_id,variant,object_key,bytes,state,created_at) VALUES($1,$2,$3,'original',$4,$5,'stored',$6) ON CONFLICT(object_key) DO NOTHING"; // binds=6
pub const MIG_009: &str = "MIG_009";
const SQL_MIG_009: &str = "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,'system:migration','legacy.specialized_backfilled',$6,$7) ON CONFLICT(id) DO NOTHING"; // binds=7
pub const MIG_010: &str = "MIG_010";
const SQL_MIG_010: &str = "UPDATE attachment_links SET state='bound',bound_at=$1,binding_type=$2,binding_id=$3 WHERE id=$4 AND state='draft'"; // binds=4
pub const MIG_011: &str = "MIG_011";
const SQL_MIG_011: &str = "UPDATE attachment_sets SET state='bound',bound_at=$1,bound_command_id=$2,updated_at=$3 WHERE id=$4 AND state='draft'"; // binds=4
pub const MIG_012: &str = "MIG_012";
const SQL_MIG_012: &str = "UPDATE attachments SET legacy_sanitized_only=true WHERE id=$1 AND company_id IS NULL AND source_state='legacy_unscanned'"; // binds=1
pub const MIG_013: &str = "MIG_013";
const SQL_MIG_013: &str = "UPDATE attachments SET source_state='quarantined' WHERE id=$1 AND company_id IS NULL AND source_state='legacy_unscanned'"; // binds=1
pub const MIG_014: &str = "MIG_014";
const SQL_MIG_014: &str = "UPDATE attachments SET source_state='quarantined' WHERE id=$1 AND company_id IS NULL AND source_state='legacy_unscanned'"; // binds=1
pub const MIG_015: &str = "MIG_015";
const SQL_MIG_015: &str = "UPDATE attachments SET source_state='quarantined' WHERE id=$1 AND company_id IS NULL AND source_state='legacy_unscanned'"; // binds=1
pub const MIG_016: &str = "MIG_016";
const SQL_MIG_016: &str = "INSERT INTO attachment_sets(id,company_id,branch_id,department_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,policy_version,classification,audience_json,retention_policy_key,retention_policy_version,retain_until,destruction_mode,required_count,max_files,state,created_by,created_at,updated_at,bound_at,bound_command_id)         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15::bigint,$16::bigint,$17,$18,$19,'bound',$20,$21,$22,$23,$24) ON CONFLICT(id) DO NOTHING"; // binds=24
pub const MIG_017: &str = "MIG_017";
const SQL_MIG_017: &str = "INSERT INTO attachment_links(id,set_id,attachment_id,upload_intent_id,state,created_by,created_at,expires_at,bound_at,binding_type,binding_id)         VALUES($1,$2,$3,$4,'bound',$5,$6,$7,$8, 'legacy_import',$9) ON CONFLICT(id) DO NOTHING"; // binds=9
pub const MIG_018: &str = "MIG_018";
const SQL_MIG_018: &str = "UPDATE attachments SET company_id=$1,source_state='quarantined' WHERE id=$2 AND company_id IS NULL"; // binds=2
pub const MIG_019: &str = "MIG_019";
const SQL_MIG_019: &str = "UPDATE upload_intents SET attachment_set_id=$1,attachment_link_id=$2,company_id=$3,quarantine_key=$4,status='uploaded',updated_at=$5 WHERE id=$6"; // binds=6
pub const MIG_020: &str = "MIG_020";
const SQL_MIG_020: &str = "INSERT INTO attachment_scan_attempts(id,attachment_id,attempt,state,created_at) VALUES($1,$2,1,'pending',$3) ON CONFLICT(attachment_id,attempt) DO NOTHING"; // binds=3
pub const MIG_021: &str = "MIG_021";
const SQL_MIG_021: &str = "INSERT INTO attachment_storage_ledger(id,company_id,attachment_id,variant,object_key,bytes,state,created_at) VALUES($1,$2,$3,'original',$4,$5,'stored',$6) ON CONFLICT(object_key) DO NOTHING"; // binds=6
pub const MIG_022: &str = "MIG_022";
const SQL_MIG_022: &str = "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,$5,'system:migration','legacy.backfilled',$6,$7) ON CONFLICT(id) DO NOTHING"; // binds=7
pub const ORPH_001: &str = "ORPH_001";
const SQL_ORPH_001: &str = "INSERT INTO attachment_orphan_preservations(id,object_key,object_sha256,manifest_sha256,bytes,preserved_directory,reference_proof_sha256,operator_id,reason,created_at,preservation_mode) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,'file-store-sealed') ON CONFLICT(object_key) DO NOTHING"; // binds=10
pub const ORPH_002: &str = "ORPH_002";
const SQL_ORPH_002: &str = "INSERT INTO attachment_orphan_preservation_events(id,preservation_id,event_kind,operator_id,recorded_at) VALUES($1,$2,'preserved',$3,$4) ON CONFLICT(preservation_id,event_kind) DO NOTHING"; // binds=4
pub const ORPH_003: &str = "ORPH_003";
const SQL_ORPH_003: &str = "INSERT INTO attachment_orphan_preservations(id,object_key,object_sha256,manifest_sha256,bytes,preserved_directory,reference_proof_sha256,operator_id,reason,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)"; // binds=10
pub const MIG_023: &str = "MIG_023";
const SQL_MIG_023: &str = "INSERT INTO attachment_derivatives(id,attachment_id,company_id,page_number,object_key,checksum_sha256,original_checksum,bytes,created_by,created_at) VALUES($1,$2,$3,1,$4,$5,$6,$7,$8,$9) ON CONFLICT(id) DO NOTHING"; // binds=9
pub const MIG_024: &str = "MIG_024";
const SQL_MIG_024: &str = "INSERT INTO attachment_storage_ledger(id,company_id,attachment_id,variant,object_key,bytes,state,created_at) VALUES($1,$2,$3,'derivative',$4,$5,'stored',$6) ON CONFLICT(object_key) DO NOTHING"; // binds=6

/// Ledger-only command: the business write already executed as its own native
/// kind; the commit backend writes the caller receipt under this kind. The
/// statement is a harmless owner SELECT that accepts the eight receipt facts.
pub const COMMAND_RECEIPT_KIND: &str = "files_command_receipt";
const SQL_COMMAND_RECEIPT: &str = "SELECT $1::text AS operation,$2::text AS record_id,$3::text AS request_hash,$4::text AS result,$5::text AS authority,$6::text AS version,$7::text AS actor,$8::text AS key"; // binds=8

/// Social-draft revoke writers (were the last 3 Files owner TS writes).
pub const SF_EXPIRE_POST_UPLOADS: &str = "SF_EXPIRE_POST_UPLOADS";
const SQL_SF_EXPIRE_POST_UPLOADS: &str = "UPDATE upload_intents u SET status='expired',updated_at=$1 WHERE u.owner_type='social_draft' AND u.status='ready' AND u.owner_id IN (SELECT id FROM (SELECT id,author_id,company_id,published_post_id,edit_post_id,edit_saved_version,cancelled_at,edit_post_version,comment_parent_post_id,published_comment_id FROM social_post_drafts) drafts WHERE published_post_id=$2 OR edit_post_id=$3) AND NOT EXISTS(SELECT 1 FROM attachments a WHERE a.upload_id=u.id AND a.revoked_at IS NULL)"; // binds=3
pub const SF_EXPIRE_DRAFT_UPLOADS: &str = "SF_EXPIRE_DRAFT_UPLOADS";
const SQL_SF_EXPIRE_DRAFT_UPLOADS: &str = "UPDATE upload_intents u SET status='expired',updated_at=$1 WHERE u.owner_type='social_draft' AND u.owner_id=$2 AND u.status='ready' AND NOT EXISTS(SELECT 1 FROM attachments a WHERE a.upload_id=u.id AND a.revoked_at IS NULL)"; // binds=2
pub const SF_REVOKE_DRAFT: &str = "SF_REVOKE_DRAFT";
const SQL_SF_REVOKE_DRAFT: &str = "UPDATE attachments SET revoked_at=$1 WHERE owner_type='social_draft' AND owner_id=$2 AND revoked_at IS NULL AND NOT (id = ANY(ARRAY(SELECT jsonb_array_elements_text($3::jsonb))))";
pub const SF_REVOKE_POST: &str = "SF_REVOKE_POST";
const SQL_SF_REVOKE_POST: &str = "UPDATE attachments SET revoked_at=$1 WHERE owner_type='social_draft' AND revoked_at IS NULL AND owner_id IN (SELECT id FROM (SELECT id,author_id,company_id,published_post_id,edit_post_id,edit_saved_version,cancelled_at,edit_post_version,comment_parent_post_id,published_comment_id FROM social_post_drafts) drafts WHERE published_post_id=$2 OR edit_post_id=$3) AND NOT (id = ANY(ARRAY(SELECT jsonb_array_elements_text($4::jsonb))))";
pub const SF_REVOKE_COMMENT: &str = "SF_REVOKE_COMMENT";
const SQL_SF_REVOKE_COMMENT: &str = "UPDATE attachments SET revoked_at=$1 WHERE owner_type='social_draft' AND owner_id=$2 AND revoked_at IS NULL AND NOT (id = ANY(ARRAY(SELECT jsonb_array_elements_text($3::jsonb))))";

/// Brand publication writers (were the last 4 brand TS writers, retired as
/// 503 stubs). Byte-identical to the retired TypeScript facts writers, with
/// the purpose-key column choice frozen per kind: primary vs inverse
/// publication columns are separate kinds so owner SQL stays static.
pub const BRAND_PUB_71P: &str = "BRAND_PUB_71P";
const SQL_BRAND_PUB_71P: &str = "INSERT INTO organization_brand_profiles(scope_kind,scope_id,company_id,document_mode,updated_by,updated_at,primary_publication_id) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(scope_kind,scope_id) DO UPDATE SET primary_publication_id=excluded.primary_publication_id,updated_by=excluded.updated_by,updated_at=excluded.updated_at"; // binds=7
pub const BRAND_PUB_71I: &str = "BRAND_PUB_71I";
const SQL_BRAND_PUB_71I: &str = "INSERT INTO organization_brand_profiles(scope_kind,scope_id,company_id,document_mode,updated_by,updated_at,inverse_publication_id) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(scope_kind,scope_id) DO UPDATE SET inverse_publication_id=excluded.inverse_publication_id,updated_by=excluded.updated_by,updated_at=excluded.updated_at"; // binds=7
pub const BRAND_PUB_72: &str = "BRAND_PUB_72";
const SQL_BRAND_PUB_72: &str = "INSERT INTO storefront_app_brands(company_id,short_name,accent_color,updated_by,updated_at,logo_publication_id) SELECT id,left(display_name,40),'#3659c9',$1,$2,$3 FROM organization_nodes WHERE id=$4 AND kind='company' AND status='active' ON CONFLICT(company_id) DO UPDATE SET logo_publication_id=excluded.logo_publication_id,updated_by=excluded.updated_by,updated_at=excluded.updated_at"; // binds=4
pub const BRAND_PUB_73P: &str = "BRAND_PUB_73P";
const SQL_BRAND_PUB_73P: &str = "UPDATE organization_brand_profiles SET primary_publication_id=NULL WHERE scope_kind=$1 AND scope_id=$2 AND primary_publication_id=$3"; // binds=3
pub const BRAND_PUB_73I: &str = "BRAND_PUB_73I";
const SQL_BRAND_PUB_73I: &str = "UPDATE organization_brand_profiles SET inverse_publication_id=NULL WHERE scope_kind=$1 AND scope_id=$2 AND inverse_publication_id=$3"; // binds=3
pub const BRAND_PUB_74: &str = "BRAND_PUB_74";
const SQL_BRAND_PUB_74: &str = "UPDATE storefront_app_brands SET logo_publication_id=NULL WHERE company_id=$1 AND logo_publication_id=$2"; // binds=2

/// Owner-owned read: the project attachment-set routing fact. This is the
/// native successor of the retired TypeScript project-attachment selector. It
/// carries no write ledger: the caller's unit already holds the read scope.
pub const RD_PROJECT_ATTACHMENT_TARGET: &str = "RD_PROJECT_ATTACHMENT_TARGET";
const SQL_RD_PROJECT_ATTACHMENT_TARGET: &str =
    "SELECT target_type FROM attachment_sets WHERE id=$1 AND company_id=$2"; // binds=2

/// Owner-owned read: the Support ticket attachment-set routing fact. Native
/// successor of the retired TypeScript `supportAttachmentSetTarget` selector.
/// It carries no write ledger: the caller's unit already holds the read scope.
pub const RD_SUPPORT_ATTACHMENT_TARGET: &str = "RD_SUPPORT_ATTACHMENT_TARGET";
const SQL_RD_SUPPORT_ATTACHMENT_TARGET: &str =
    "SELECT target_type FROM attachment_sets WHERE id=$1 AND company_id=$2"; // binds=2

/// Owner-owned read: the PMS front attachment-link -> set fact. Native
/// successor of the retired TypeScript `pmsFrontAttachmentFacts.linkSet`
/// SELECT. It carries no write ledger: the caller's unit already holds the read
/// scope. The `setTarget` fact reuses the existing `RD_PROJECT_ATTACHMENT_TARGET`
/// kind because its SQL is byte-identical.
pub const RD_PMS_ATTACHMENT_LINK_SET: &str = "RD_PMS_ATTACHMENT_LINK_SET";
const SQL_RD_PMS_ATTACHMENT_LINK_SET: &str = "SELECT l.set_id FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.id=$1 AND s.company_id=$2"; // binds=2

/// Owner-owned read: the PMS front upload-intent fact. Native successor of the
/// retired TypeScript `pmsFrontAttachmentFacts.upload` SELECT. It carries no
/// write ledger: the caller's unit already holds the read scope.
pub const RD_PMS_UPLOAD_FACT: &str = "RD_PMS_UPLOAD_FACT";
const SQL_RD_PMS_UPLOAD_FACT: &str = "SELECT attachment_set_id,declared_bytes,media_type FROM upload_intents WHERE id=$1 AND company_id=$2 AND created_by=$3"; // binds=3

/// Owner-owned array read: the overtime command evidence attachment-set facts.
/// Native successor of the retired TypeScript `readCommandOvertimeSets` read.
/// The set IDs arrive as one JSON-array bind so owner arity stays static for
/// any caller cardinality; no receipt/audit/outbox write ledger is planned.
pub const RD_OVERTIME_EVIDENCE_SETS: &str = "RD_OVERTIME_EVIDENCE_SETS";
const SQL_RD_OVERTIME_EVIDENCE_SETS: &str = "SELECT id,purpose_key,component_kind FROM attachment_sets WHERE company_id=$1 AND id = ANY(ARRAY(SELECT jsonb_array_elements_text($2::jsonb)))"; // binds=2

/// Owner-owned array read: the finance refund-proof attachment-set facts.
/// Native successor of the retired TypeScript `refundProofSets` read. The set
/// IDs arrive as one JSON-array bind so owner arity stays static for any caller
/// cardinality; `component_ref` is carried back to the caller; no
/// receipt/audit/outbox write ledger is planned.
pub const RD_FINANCE_REFUND_PROOF_SETS: &str = "RD_FINANCE_REFUND_PROOF_SETS";
const SQL_RD_FINANCE_REFUND_PROOF_SETS: &str = "SELECT id,purpose_key,component_kind,component_ref FROM attachment_sets WHERE company_id=$1 AND id = ANY(ARRAY(SELECT jsonb_array_elements_text($2::jsonb)))"; // binds=2

/// Owner-owned read: the Legal clean-source attachment fact. Native successor
/// of the retired TypeScript `legalDocumentSourceFacts.cleanSource` SELECT. It
/// carries no write ledger: the caller's unit already holds the read scope.
pub const RD_LEGAL_DOCUMENT_CLEAN_SOURCE: &str = "RD_LEGAL_DOCUMENT_CLEAN_SOURCE";
const SQL_RD_LEGAL_DOCUMENT_CLEAN_SOURCE: &str = "SELECT object_key,checksum_sha256,media_type,bytes FROM attachments WHERE id=$1 AND company_id=$2 AND source_state='available'"; // binds=2

/// Owner-owned read: the POS product-image source fact. Native successor of
/// the retired TypeScript `posImagesFilesFacts.readAttachments1` SELECT. It
/// carries no write ledger: the caller's unit already holds the read scope.
pub const RD_POS_IMAGE_SOURCE: &str = "RD_POS_IMAGE_SOURCE";
const SQL_RD_POS_IMAGE_SOURCE: &str = "SELECT object_key,preview_object_key,preview_checksum_sha256 FROM attachments WHERE id=$1 AND company_id=$2 AND source_state='available'"; // binds=2

/// Owner-owned read: the Workflow expense-decision evidence attachment fact.
/// Native successor of the retired TypeScript
/// `createApprovalsSourceRepository.readExpenseDecisionEvidenceAssignmentsreceiptsperson2`
/// SELECT. It carries no write ledger: the caller's unit already holds the
/// read scope. The statement is byte-identical to the retired SQL, including
/// its single `owner_id` bind and lack of a company predicate.
pub const RD_WORKFLOW_APPROVAL_EVIDENCE: &str = "RD_WORKFLOW_APPROVAL_EVIDENCE";
const SQL_RD_WORKFLOW_APPROVAL_EVIDENCE: &str = "SELECT id,revision,checksum_sha256,original_name FROM attachments WHERE owner_type='expense_claim' AND owner_id=$1 AND revoked_at IS NULL ORDER BY id"; // binds=1

/// Owner-owned read: the Front app storefront logo-publication fact. Native
/// successor of the retired TypeScript `frontLogoFacts.logoPublication` SELECT.
/// It carries no write ledger: the caller's unit already holds the read scope.
/// The statement keeps the retired column aliases and three static binds:
/// company id, brand target id and publication id.
pub const RD_FRONT_LOGO_PUBLICATION: &str = "RD_FRONT_LOGO_PUBLICATION";
const SQL_RD_FRONT_LOGO_PUBLICATION: &str = "SELECT p.derivative_object_key object_key,p.derivative_media_type media_type FROM attachment_publications p WHERE p.company_id=$1 AND p.target_type='company_storefront_brand' AND p.target_id=$2 AND p.id=$3 AND p.state='approved'"; // binds=3

/// Owner-owned array read: the PMS published-booking publication ids. Native
/// successor of the retired TypeScript `pmsBookingPublications.approved` SELECT.
/// The publication ids arrive as one JSON-array bind so owner arity stays
/// static for any number of published hotel images; the PMS-owned id selector
/// stays with the caller. No receipt/audit/outbox write ledger is planned.
pub const RD_PMS_BOOKING_PUBLICATIONS: &str = "RD_PMS_BOOKING_PUBLICATIONS";
const SQL_RD_PMS_BOOKING_PUBLICATIONS: &str = "SELECT id FROM attachment_publications WHERE state='approved' AND id = ANY(ARRAY(SELECT jsonb_array_elements_text($1::jsonb)))"; // binds=1

/// Owner-owned array read: the Records business-evidence attachment-set kinds.
/// Native successor of the retired TypeScript `recordEvidenceFacts.readPrepareBusinessEvidenceRows`
/// SELECT. The set ids arrive as one JSON-array bind so owner arity stays
/// static for any caller cardinality; no receipt/audit/outbox write ledger is
/// planned. Company isolation stays in the owner SQL via the company bind.
pub const RD_RECORDS_EVIDENCE_SETS: &str = "RD_RECORDS_EVIDENCE_SETS";
pub const RD_FILES_USED_STORAGE: &str = "RD_FILES_USED_STORAGE";
const SQL_RD_FILES_USED_STORAGE: &str = "SELECT COALESCE(sum(bytes),0)::bigint FROM attachment_storage_ledger WHERE company_id=$1 AND state IN ('reserved','stored')"; // binds=1
pub const RD_FILES_PENDING_STORAGE: &str = "RD_FILES_PENDING_STORAGE";
pub const RD_FILES_SET_BY_ID: &str = "RD_FILES_SET_BY_ID";
const SQL_RD_FILES_SET_BY_ID: &str = "SELECT * FROM attachment_sets WHERE id=$1 AND company_id=$2"; // binds=2
pub const RD_FILES_PUBLICATION_ORDER_VERSION: &str = "RD_FILES_PUBLICATION_ORDER_VERSION";
pub const RD_FILES_SCAN_ATTEMPT: &str = "RD_FILES_SCAN_ATTEMPT";
const SQL_RD_FILES_SCAN_ATTEMPT: &str = "SELECT attempt,state,result_code,error_code,scanner_signature,scanner_definition_at,completed_at FROM attachment_scan_attempts WHERE attachment_id=$1 ORDER BY attempt DESC LIMIT 1"; // binds=1
pub const RD_FILES_ADVISORY: &str = "RD_FILES_ADVISORY";
pub const RD_FILES_SET_ALIAS: &str = "RD_FILES_SET_ALIAS";
pub const RD_FILES_DRAFT_SET_COUNT: &str = "RD_FILES_DRAFT_SET_COUNT";
pub const RD_FILES_SOURCE_STATE: &str = "RD_FILES_SOURCE_STATE";
pub const RD_FILES_SETS_BOUND: &str = "RD_FILES_SETS_BOUND";
pub const RD_FILES_MIG_LEGACY_SOURCES: &str = "RD_FILES_MIG_LEGACY_SOURCES";
pub const RD_FILES_SOCIAL_PUBLISH_IMAGES: &str = "RD_FILES_SOCIAL_PUBLISH_IMAGES";
pub const RD_FILES_LEGAL_CANONICAL_SOURCE: &str = "RD_FILES_LEGAL_CANONICAL_SOURCE";
pub const RD_FILES_LEAVE_AVAILABLE_CANONICAL: &str = "RD_FILES_LEAVE_AVAILABLE_CANONICAL";
pub const RD_FILES_ORPHAN_COLUMNS: &str = "RD_FILES_ORPHAN_COLUMNS";
pub const RD_FILES_ORPHAN_REFERENCE: &str = "RD_FILES_ORPHAN_REFERENCE";
pub const RD_FILES_BETA_MANAGEMENT_STORAGE: &str = "RD_FILES_BETA_MANAGEMENT_STORAGE";
pub const RD_FILES_DOCUMENT_SOURCE: &str = "RD_FILES_DOCUMENT_SOURCE";
pub const RD_FILES_SUPPORT_SHARED: &str = "RD_FILES_SUPPORT_SHARED";
pub const RD_FILES_MARKETING_CREATIVE: &str = "RD_FILES_MARKETING_CREATIVE";
pub const RD_FILES_APP_PORTAL_RESERVATION: &str = "RD_FILES_APP_PORTAL_RESERVATION";
pub const RD_FILES_COMMERCE_DELIVERY_ROWS: &str = "RD_FILES_COMMERCE_DELIVERY_ROWS";
pub const RD_FILES_PRIVATE_READ_ROUTE: &str = "RD_FILES_PRIVATE_READ_ROUTE";
pub const RD_FILES_OBJECT_REFERENCED: &str = "RD_FILES_OBJECT_REFERENCED";
pub const RD_FILES_ORPHAN_PENDING: &str = "RD_FILES_ORPHAN_PENDING";
pub const RD_FILES_LEGACY_SOURCE_ALLOWED: &str = "RD_FILES_LEGACY_SOURCE_ALLOWED";
pub const RD_FILES_PORTAL_TARGET_SET: &str = "RD_FILES_PORTAL_TARGET_SET";
pub const RD_FILES_PUBLICATION_IMAGE: &str = "RD_FILES_PUBLICATION_IMAGE";
pub const RD_FILES_FIELD_PAYMENT_SET: &str = "RD_FILES_FIELD_PAYMENT_SET";
const SQL_RD_FILES_FIELD_PAYMENT_SET: &str = "SELECT EXISTS(SELECT 1 FROM attachment_sets s WHERE s.id=$1 AND ((s.target_type='finance_payment' AND erpx_finance_field_payment_owned(s.target_id)) OR EXISTS(SELECT 1 FROM attachment_links l LEFT JOIN upload_intents u ON u.id=l.upload_intent_id LEFT JOIN attachment_sets us ON us.id=u.attachment_set_id LEFT JOIN attachments a ON a.id=l.attachment_id WHERE l.set_id=s.id AND ((u.owner_type='finance_payment' AND erpx_finance_field_payment_owned(u.owner_id)) OR (us.target_type='finance_payment' AND erpx_finance_field_payment_owned(us.target_id)) OR (a.owner_type='finance_payment' AND erpx_finance_field_payment_owned(a.owner_id)))) OR EXISTS(SELECT 1 FROM upload_intents u WHERE u.attachment_set_id=s.id AND (u.owner_type='finance_payment' AND erpx_finance_field_payment_owned(u.owner_id))))) marker,EXISTS(SELECT 1 FROM attachment_sets WHERE id=$2 AND company_id=$3) scoped"; // binds=3
pub const RD_FILES_FIELD_PAYMENT_UPLOAD: &str = "RD_FILES_FIELD_PAYMENT_UPLOAD";
const SQL_RD_FILES_FIELD_PAYMENT_UPLOAD: &str = "SELECT EXISTS(SELECT 1 FROM upload_intents u LEFT JOIN attachment_sets s ON s.id=u.attachment_set_id WHERE u.id=$1 AND ((u.owner_type='finance_payment' AND erpx_finance_field_payment_owned(u.owner_id)) OR (s.target_type='finance_payment' AND erpx_finance_field_payment_owned(s.target_id)))) OR EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.upload_intent_id=$2 AND (s.target_type='finance_payment' AND erpx_finance_field_payment_owned(s.target_id))) marker,EXISTS(SELECT 1 FROM upload_intents WHERE id=$3 AND company_id=$4) scoped"; // binds=4
pub const RD_FILES_FIELD_PAYMENT_LINK: &str = "RD_FILES_FIELD_PAYMENT_LINK";
const SQL_RD_FILES_FIELD_PAYMENT_LINK: &str = "SELECT EXISTS(SELECT 1 FROM attachment_links l LEFT JOIN attachment_sets s ON s.id=l.set_id LEFT JOIN upload_intents u ON u.id=l.upload_intent_id LEFT JOIN attachment_sets us ON us.id=u.attachment_set_id LEFT JOIN attachments a ON a.id=l.attachment_id WHERE l.id=$1 AND ((s.target_type='finance_payment' AND erpx_finance_field_payment_owned(s.target_id)) OR (u.owner_type='finance_payment' AND erpx_finance_field_payment_owned(u.owner_id)) OR (us.target_type='finance_payment' AND erpx_finance_field_payment_owned(us.target_id)) OR (a.owner_type='finance_payment' AND erpx_finance_field_payment_owned(a.owner_id)))) marker,EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.id=$2 AND s.company_id=$3) scoped"; // binds=3
pub const RD_FILES_FIELD_PAYMENT_ATTACHMENT: &str = "RD_FILES_FIELD_PAYMENT_ATTACHMENT";
const SQL_RD_FILES_FIELD_PAYMENT_ATTACHMENT: &str = "SELECT EXISTS(SELECT 1 FROM attachments a WHERE a.id=$1 AND ((a.owner_type='finance_payment' AND erpx_finance_field_payment_owned(a.owner_id)) OR EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.attachment_id=a.id AND (s.target_type='finance_payment' AND erpx_finance_field_payment_owned(s.target_id))))) marker,EXISTS(SELECT 1 FROM attachments WHERE id=$2 AND company_id=$3) scoped"; // binds=3
pub const RD_FILES_FIELD_JOURNAL_SET: &str = "RD_FILES_FIELD_JOURNAL_SET";
const SQL_RD_FILES_FIELD_JOURNAL_SET: &str = "SELECT EXISTS(SELECT 1 FROM attachment_sets s WHERE s.id=$1 AND ((s.target_type='finance_journal' AND erpx_finance_field_journal_owned(s.target_id,NULL)) OR EXISTS(SELECT 1 FROM attachment_links l LEFT JOIN upload_intents u ON u.id=l.upload_intent_id LEFT JOIN attachment_sets us ON us.id=u.attachment_set_id LEFT JOIN attachments a ON a.id=l.attachment_id WHERE l.set_id=s.id AND ((u.owner_type='finance_journal' AND erpx_finance_field_journal_owned(u.owner_id,NULL)) OR (us.target_type='finance_journal' AND erpx_finance_field_journal_owned(us.target_id,NULL)) OR (a.owner_type='finance_journal' AND erpx_finance_field_journal_owned(a.owner_id,NULL)))) OR EXISTS(SELECT 1 FROM upload_intents u WHERE u.attachment_set_id=s.id AND (u.owner_type='finance_journal' AND erpx_finance_field_journal_owned(u.owner_id,NULL))))) marker,EXISTS(SELECT 1 FROM attachment_sets WHERE id=$2 AND company_id=$3) scoped"; // binds=3
pub const RD_FILES_FIELD_JOURNAL_UPLOAD: &str = "RD_FILES_FIELD_JOURNAL_UPLOAD";
const SQL_RD_FILES_FIELD_JOURNAL_UPLOAD: &str = "SELECT EXISTS(SELECT 1 FROM upload_intents u LEFT JOIN attachment_sets s ON s.id=u.attachment_set_id WHERE u.id=$1 AND ((u.owner_type='finance_journal' AND erpx_finance_field_journal_owned(u.owner_id,NULL)) OR (s.target_type='finance_journal' AND erpx_finance_field_journal_owned(s.target_id,NULL)))) OR EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.upload_intent_id=$2 AND (s.target_type='finance_journal' AND erpx_finance_field_journal_owned(s.target_id,NULL))) marker,EXISTS(SELECT 1 FROM upload_intents WHERE id=$3 AND company_id=$4) scoped"; // binds=4
pub const RD_FILES_FIELD_JOURNAL_LINK: &str = "RD_FILES_FIELD_JOURNAL_LINK";
const SQL_RD_FILES_FIELD_JOURNAL_LINK: &str = "SELECT EXISTS(SELECT 1 FROM attachment_links l LEFT JOIN attachment_sets s ON s.id=l.set_id LEFT JOIN upload_intents u ON u.id=l.upload_intent_id LEFT JOIN attachment_sets us ON us.id=u.attachment_set_id LEFT JOIN attachments a ON a.id=l.attachment_id WHERE l.id=$1 AND ((s.target_type='finance_journal' AND erpx_finance_field_journal_owned(s.target_id,NULL)) OR (u.owner_type='finance_journal' AND erpx_finance_field_journal_owned(u.owner_id,NULL)) OR (us.target_type='finance_journal' AND erpx_finance_field_journal_owned(us.target_id,NULL)) OR (a.owner_type='finance_journal' AND erpx_finance_field_journal_owned(a.owner_id,NULL)))) marker,EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.id=$2 AND s.company_id=$3) scoped"; // binds=3
pub const RD_FILES_FIELD_JOURNAL_ATTACHMENT: &str = "RD_FILES_FIELD_JOURNAL_ATTACHMENT";
const SQL_RD_FILES_FIELD_JOURNAL_ATTACHMENT: &str = "SELECT EXISTS(SELECT 1 FROM attachments a WHERE a.id=$1 AND ((a.owner_type='finance_journal' AND erpx_finance_field_journal_owned(a.owner_id,NULL)) OR EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.attachment_id=a.id AND (s.target_type='finance_journal' AND erpx_finance_field_journal_owned(s.target_id,NULL))))) marker,EXISTS(SELECT 1 FROM attachments WHERE id=$2 AND company_id=$3) scoped"; // binds=3
pub const RD_FILES_FIELD_WRITER_SET: &str = "RD_FILES_FIELD_WRITER_SET";
const SQL_RD_FILES_FIELD_WRITER_SET: &str = "SELECT EXISTS(SELECT 1 FROM attachment_sets s WHERE s.id=$1 AND (s.target_type='field_service_visit' OR EXISTS(SELECT 1 FROM attachment_links l LEFT JOIN upload_intents u ON u.id=l.upload_intent_id LEFT JOIN attachment_sets us ON us.id=u.attachment_set_id WHERE l.set_id=s.id AND (u.owner_type='field_service_visit' OR us.target_type='field_service_visit' OR erpx_files_field_attachment_owned(l.attachment_id))) OR EXISTS(SELECT 1 FROM upload_intents u WHERE u.attachment_set_id=s.id AND (u.owner_type='field_service_visit' OR EXISTS(SELECT 1 FROM attachments a WHERE a.upload_id=u.id AND erpx_files_field_attachment_owned(a.id)))))) marker,EXISTS(SELECT 1 FROM attachment_sets WHERE id=$2 AND company_id=$3) scoped"; // binds=3
pub const RD_FILES_FIELD_WRITER_UPLOAD: &str = "RD_FILES_FIELD_WRITER_UPLOAD";
const SQL_RD_FILES_FIELD_WRITER_UPLOAD: &str = "SELECT EXISTS(SELECT 1 FROM upload_intents u LEFT JOIN attachment_sets s ON s.id=u.attachment_set_id WHERE u.id=$1 AND (u.owner_type='field_service_visit' OR s.target_type='field_service_visit' OR EXISTS(SELECT 1 FROM attachments a WHERE a.upload_id=u.id AND erpx_files_field_attachment_owned(a.id)))) OR EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.upload_intent_id=$2 AND s.target_type='field_service_visit') marker,EXISTS(SELECT 1 FROM upload_intents WHERE id=$3 AND company_id=$4) scoped"; // binds=4
pub const RD_FILES_FIELD_WRITER_LINK: &str = "RD_FILES_FIELD_WRITER_LINK";
const SQL_RD_FILES_FIELD_WRITER_LINK: &str = "SELECT EXISTS(SELECT 1 FROM attachment_links l LEFT JOIN attachment_sets s ON s.id=l.set_id LEFT JOIN upload_intents u ON u.id=l.upload_intent_id LEFT JOIN attachment_sets us ON us.id=u.attachment_set_id WHERE l.id=$1 AND (s.target_type='field_service_visit' OR u.owner_type='field_service_visit' OR us.target_type='field_service_visit' OR erpx_files_field_attachment_owned(l.attachment_id))) marker,EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.id=$2 AND s.company_id=$3) scoped"; // binds=3
pub const RD_FILES_FIELD_WRITER_ATTACHMENT: &str = "RD_FILES_FIELD_WRITER_ATTACHMENT";
const SQL_RD_FILES_FIELD_WRITER_ATTACHMENT: &str = "SELECT erpx_files_field_attachment_owned($1) marker,EXISTS(SELECT 1 FROM attachments WHERE id=$2 AND company_id=$3) scoped"; // binds=3
pub const RD_FILES_FIELD_TARGET_MARKER: &str = "RD_FILES_FIELD_TARGET_MARKER";
const SQL_RD_FILES_FIELD_TARGET_MARKER: &str = "SELECT EXISTS(SELECT 1 FROM attachment_sets s WHERE s.company_id=$1 AND s.target_type=$2 AND s.target_id=$3 AND (s.target_type='field_service_visit' OR EXISTS(SELECT 1 FROM attachment_links l LEFT JOIN upload_intents u ON u.id=l.upload_intent_id LEFT JOIN attachment_sets us ON us.id=u.attachment_set_id WHERE l.set_id=s.id AND (u.owner_type='field_service_visit' OR us.target_type='field_service_visit' OR erpx_files_field_attachment_owned(l.attachment_id))) OR EXISTS(SELECT 1 FROM upload_intents u WHERE u.attachment_set_id=s.id AND (u.owner_type='field_service_visit' OR EXISTS(SELECT 1 FROM attachments a WHERE a.upload_id=u.id AND erpx_files_field_attachment_owned(a.id)))))) marker"; // binds=3

const SQL_RD_FILES_PUBLICATION_IMAGE: &str =
    "SELECT to_jsonb(publication)::text image FROM attachment_publications publication WHERE id=$1"; // binds=1
pub const RD_FILES_PMS_APPROVED_PUBLICATION: &str = "RD_FILES_PMS_APPROVED_PUBLICATION";
const SQL_RD_FILES_PMS_APPROVED_PUBLICATION: &str = "SELECT id FROM attachment_publications WHERE id=$1 AND company_id=$2 AND target_type=$3 AND target_id=$4 AND state='approved'"; // binds=4
pub const RD_FILES_AGENT_LEGACY_POST_IMAGES: &str = "RD_FILES_AGENT_LEGACY_POST_IMAGES";
const SQL_RD_FILES_AGENT_LEGACY_POST_IMAGES: &str = "SELECT a.id FROM attachments a JOIN social_post_drafts d ON d.id=a.owner_id WHERE (d.published_post_id=$1 OR (d.edit_post_id=$2 AND d.edit_saved_version IS NOT NULL)) AND d.company_id=$3 AND a.owner_type='social_draft' AND a.revoked_at IS NULL AND a.media_type IN ('image/jpeg','image/png','image/webp') ORDER BY a.created_at,a.id"; // binds=3
pub const RD_FILES_AGENT_IMAGE_SOURCE: &str = "RD_FILES_AGENT_IMAGE_SOURCE";
pub const RD_FILES_ORPHAN_CLEANUP_CANDIDATES: &str = "RD_FILES_ORPHAN_CLEANUP_CANDIDATES";
const SQL_RD_FILES_ORPHAN_CLEANUP_CANDIDATES: &str = "SELECT a.id FROM attachments a WHERE a.company_id IS NOT NULL AND a.legal_hold=0 AND a.source_state='available' AND NOT erpx_files_field_attachment_owned(a.id)\n    AND EXISTS(SELECT 1 FROM attachment_links closed WHERE closed.attachment_id=a.id AND closed.state IN ('expired','withdrawn') AND closed.expires_at<=$1)\n    AND NOT EXISTS(SELECT 1 FROM attachment_links l WHERE l.attachment_id=a.id AND l.state IN ('draft','bound'))\n    AND NOT EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.attachment_id=a.id AND s.retention_policy_key IS NOT NULL\n      AND (s.destruction_mode IS DISTINCT FROM 'automatic' OR s.retain_until IS NULL OR s.retain_until>$2))\n    AND NOT EXISTS(SELECT 1 FROM (SELECT \"object_key\",\"item_id\",\"source_type\",\"source_id\",\"checksum\",\"created_by\",\"created_at\" FROM legal_file_preservations) p JOIN (SELECT \"hold_id\",\"item_id\" FROM legal_hold_targets) target ON target.item_id=p.item_id JOIN (SELECT \"id\",\"item_id\",\"reason\",\"state\",\"created_by\",\"release_requested_by\",\"released_by\",\"created_at\",\"released_at\" FROM legal_holds) hold ON hold.id=target.hold_id\n      WHERE p.source_type='attachment' AND p.source_id=a.id AND hold.state<>'released')\n    AND NOT EXISTS(SELECT 1 FROM attachment_links legal_link JOIN attachment_sets legal_set ON legal_set.id=legal_link.set_id\n      JOIN (SELECT \"hold_id\",\"item_id\" FROM legal_hold_targets) target ON target.item_id=legal_set.target_id JOIN (SELECT \"id\",\"item_id\",\"reason\",\"state\",\"created_by\",\"release_requested_by\",\"released_by\",\"created_at\",\"released_at\" FROM legal_holds) hold ON hold.id=target.hold_id\n      WHERE legal_link.attachment_id=a.id AND legal_set.target_type='legal_item' AND hold.state<>'released') LIMIT 100"; // binds=2
pub const RD_FILES_LEGAL_PORTAL_STAGED: &str = "RD_FILES_LEGAL_PORTAL_STAGED";
const SQL_RD_FILES_LEGAL_PORTAL_STAGED: &str = "SELECT a.object_key,a.checksum_sha256,a.media_type,a.bytes,s.expected_target_version,\n CASE WHEN s.state='draft' AND l.state='draft' AND i.status='ready' AND a.source_state='available' AND a.revoked_at IS NULL THEN 1 ELSE 0 END recovery_draft,\n jsonb_build_object('source',to_jsonb(a),'upload',to_jsonb(i),'link',to_jsonb(l),'set',to_jsonb(s))::text image,\n CASE WHEN a.owner_type='legal_item' AND a.owner_id=$1 AND a.purpose='legal_portal_submission' AND a.created_by=$2 AND a.object_key=$3 AND a.original_name=$4\n  AND i.id=$5 AND i.company_id=a.company_id AND i.owner_type=a.owner_type AND i.owner_id=a.owner_id AND i.purpose=a.purpose\n  AND i.created_by=a.created_by AND i.owner_version=s.expected_target_version AND i.final_key=a.object_key AND i.original_name=a.original_name\n  AND i.attachment_set_id=s.id AND i.attachment_link_id=l.id\n  AND l.id=$6 AND l.created_by=a.created_by AND l.attachment_id=a.id\n  AND s.id=$7 AND s.company_id=a.company_id AND s.target_type=a.owner_type AND s.target_id=a.owner_id\n  AND s.component_kind='action' AND s.component_ref=$8 AND s.purpose_key=a.purpose AND s.created_by=a.created_by\n  AND s.audience_json::jsonb->>'portalShareId'=$9 THEN 1 ELSE 0 END scope_matches\n FROM attachments a LEFT JOIN upload_intents i ON i.id=a.upload_id\n LEFT JOIN attachment_links l ON l.id=i.attachment_link_id LEFT JOIN attachment_sets s ON s.id=l.set_id\n WHERE a.id=$10 AND a.company_id=$11"; // binds=11
pub const RD_FILES_PORTAL_SHARED_FILE_ROWS: &str = "RD_FILES_PORTAL_SHARED_FILE_ROWS";
const SQL_RD_FILES_PORTAL_SHARED_FILE_ROWS: &str = "SELECT b.company_id,b.id AS binding_id,l.id AS link_id,\n      COALESCE(NULLIF(l.caption,''),'Shared support document') AS label\n    FROM (SELECT \"id\",\"company_id\",\"order_id\",\"customer_id\",\"email\",\"expires_at\",\"status\",\"reason\",\"created_by\",\"approved_by\",\"reviewed_at\",\"version\",\"created_at\",\"updated_at\" FROM customer_access_bindings) b\n    JOIN (SELECT \"binding_id\",\"user_id\",\"email\",\"bound_at\" FROM customer_access_identities) i ON i.binding_id=b.id AND i.user_id=$1 AND i.email=$2\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id\n      AND o.kind IN ('sales','quote') AND o.state IN ('confirmed','converted','partially_fulfilled','fulfilled')\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"order_id\",\"customer_id\",\"title\",\"issue\",\"owner_id\",\"due_date\",\"status\",\"blocked_reason\",\"resolution\",\"resolved_by\",\"resolved_at\",\"confirmation_note_id\",\"confirmation_note_version\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"sla_policy_id\",\"sla_policy_version\",\"sla_clock_json\",\"source_kind\",\"confirmed_by\",\"confirmed_at\",\"confirmation_reason\",\"source_record_json\" FROM support_tickets) t ON t.order_id=b.order_id AND t.company_id=b.company_id AND t.source_kind='sales_order'\n    JOIN attachment_sets s ON s.company_id=t.company_id AND s.target_type='support_ticket'\n      AND s.target_id=t.id AND s.purpose_key='customer_shareable' AND s.state='bound'\n    JOIN attachment_links l ON l.set_id=s.id AND l.state='bound'\n    JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id\n      AND a.source_state='available' AND a.preview_object_key IS NOT NULL\n    WHERE b.id = ANY(ARRAY(SELECT jsonb_array_elements_text($3::jsonb))) AND b.email=$4\n      AND b.status='approved' AND b.expires_at>$5 AND TRUE\n    ORDER BY b.id,l.bound_at,l.id"; // binds=5
pub const RD_FILES_PORTAL_PREVIEW_ROW: &str = "RD_FILES_PORTAL_PREVIEW_ROW";
const SQL_RD_FILES_PORTAL_PREVIEW_ROW: &str = "SELECT s.company_id,l.id AS link_id,a.id AS attachment_id,\n      a.preview_object_key,a.preview_media_type\n    FROM attachment_links l\n    JOIN attachment_sets s ON s.id=l.set_id AND s.target_type='support_ticket'\n      AND s.purpose_key='customer_shareable' AND s.state='bound'\n    JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id\n      AND a.source_state='available' AND a.preview_object_key IS NOT NULL\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"order_id\",\"customer_id\",\"title\",\"issue\",\"owner_id\",\"due_date\",\"status\",\"blocked_reason\",\"resolution\",\"resolved_by\",\"resolved_at\",\"confirmation_note_id\",\"confirmation_note_version\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"sla_policy_id\",\"sla_policy_version\",\"sla_clock_json\",\"source_kind\",\"confirmed_by\",\"confirmed_at\",\"confirmation_reason\",\"source_record_json\" FROM support_tickets) t ON t.id=s.target_id AND t.company_id=s.company_id AND t.source_kind='sales_order'\n    JOIN (SELECT \"id\",\"company_id\",\"order_id\",\"customer_id\",\"email\",\"expires_at\",\"status\",\"reason\",\"created_by\",\"approved_by\",\"reviewed_at\",\"version\",\"created_at\",\"updated_at\" FROM customer_access_bindings) b ON b.order_id=t.order_id AND b.company_id=t.company_id\n      AND b.email=$1 AND b.status='approved' AND b.expires_at>$2\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=b.order_id AND o.company_id=b.company_id AND o.party_id=b.customer_id\n      AND o.kind IN ('sales','quote') AND o.state IN ('confirmed','converted','partially_fulfilled','fulfilled')\n    JOIN (SELECT \"binding_id\",\"user_id\",\"email\",\"bound_at\" FROM customer_access_identities) i ON i.binding_id=b.id AND i.user_id=$3 AND i.email=$4\n    WHERE l.id=$5 AND l.state='bound' AND TRUE"; // binds=5
pub const RD_FILES_COLLABORATION_MESSAGE_SOURCE: &str = "RD_FILES_COLLABORATION_MESSAGE_SOURCE";
const SQL_RD_FILES_COLLABORATION_MESSAGE_SOURCE: &str =
    "SELECT object_key,checksum_sha256 FROM attachments WHERE id=$1 AND company_id=$2"; // binds=2
pub const RD_FILES_PORTAL_DENIED_READ_AUDITS: &str = "RD_FILES_PORTAL_DENIED_READ_AUDITS";
const SQL_RD_FILES_PORTAL_DENIED_READ_AUDITS: &str = "SELECT event.id,event.reason,to_jsonb(event)::text witness FROM attachment_access_events event JOIN attachment_links link ON link.id=event.link_id AND link.attachment_id=event.attachment_id JOIN attachment_sets native_set ON native_set.id=link.set_id AND native_set.company_id=event.company_id WHERE event.company_id=$1 AND event.actor_id=$2 AND event.link_id=$3 AND event.outcome='denied' AND event.variant IN ('original','preview') ORDER BY event.id"; // binds=3
pub const RD_FILES_LEGAL_PORTAL_READABLE: &str = "RD_FILES_LEGAL_PORTAL_READABLE";
const SQL_RD_FILES_LEGAL_PORTAL_READABLE: &str = "SELECT l.id AS link_id,l.attachment_id,a.object_key,a.media_type,a.original_name,a.checksum_sha256,a.source_state\n       FROM attachment_links l\n       JOIN attachment_sets s ON s.id=l.set_id\n       JOIN attachments a ON a.id=l.attachment_id\n       WHERE l.id=$1 AND l.state='bound' AND s.company_id=$2 AND s.target_type='legal_item'\n         AND s.target_id=$3 AND s.purpose_key=$4 AND a.source_state='available'"; // binds=4
pub const RD_FILES_MESSAGING_UPLOAD_ROLLBACK_LOCK: &str = "RD_FILES_MESSAGING_UPLOAD_ROLLBACK_LOCK";
const SQL_RD_FILES_MESSAGING_UPLOAD_ROLLBACK_LOCK: &str = "LOCK TABLE attachments,upload_intents,attachment_links,attachment_sets,attachment_scan_attempts,attachment_storage_ledger,attachment_publications,attachment_orphan_preservations IN SHARE ROW EXCLUSIVE MODE"; // binds=0
pub const RD_FILES_CLAIM_LEGACY_SCAN: &str = "RD_FILES_CLAIM_LEGACY_SCAN";
const SQL_RD_FILES_CLAIM_LEGACY_SCAN: &str =
    "SELECT * FROM erpx_files_claim_legacy_scan($1,$2,$3,$4)"; // binds=4
pub const RD_FILES_PORTAL_SHARED_PREVIEW_SOURCE: &str = "RD_FILES_PORTAL_SHARED_PREVIEW_SOURCE";
const SQL_RD_FILES_PORTAL_SHARED_PREVIEW_SOURCE: &str = "SELECT s.company_id,t.id ticket_id,t.order_id,\n jsonb_build_array(to_jsonb(l),to_jsonb(s),to_jsonb(a),to_jsonb(u),to_jsonb(t),to_jsonb(o),\n (SELECT jsonb_agg(to_jsonb(scan) ORDER BY scan.id) FROM attachment_scan_attempts scan WHERE scan.attachment_id=a.id),\n (SELECT jsonb_agg(jsonb_build_array(to_jsonb(b),to_jsonb(i)) ORDER BY b.id,i.user_id)\n FROM (SELECT \"id\",\"company_id\",\"order_id\",\"customer_id\",\"email\",\"expires_at\",\"status\",\"reason\",\"created_by\",\"approved_by\",\"reviewed_at\",\"version\",\"created_at\",\"updated_at\" FROM customer_access_bindings) b JOIN (SELECT \"binding_id\",\"user_id\",\"email\",\"bound_at\" FROM customer_access_identities) i ON i.binding_id=b.id\n WHERE b.company_id=t.company_id AND b.order_id=t.order_id AND b.customer_id=o.party_id AND b.email=$1 AND i.user_id=$2 AND i.email=$3))::text image\n FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id AND s.target_type='support_ticket' AND s.purpose_key='customer_shareable'\n LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id LEFT JOIN upload_intents u ON u.id=coalesce(l.upload_intent_id,a.upload_id) AND u.company_id=s.company_id\n JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"order_id\",\"customer_id\",\"title\",\"issue\",\"owner_id\",\"due_date\",\"status\",\"blocked_reason\",\"resolution\",\"resolved_by\",\"resolved_at\",\"confirmation_note_id\",\"confirmation_note_version\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"sla_policy_id\",\"sla_policy_version\",\"sla_clock_json\",\"source_kind\",\"confirmed_by\",\"confirmed_at\",\"confirmation_reason\",\"source_record_json\" FROM support_tickets) t ON t.id=s.target_id AND t.company_id=s.company_id AND t.source_kind='sales_order'\n JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o ON o.id=t.order_id AND o.company_id=t.company_id\n WHERE l.id=$4"; // binds=4
pub const RD_FILES_SET_TARGET_TYPE: &str = "RD_FILES_SET_TARGET_TYPE";
const SQL_RD_FILES_SET_TARGET_TYPE: &str =
    "SELECT target_type FROM attachment_sets WHERE id=$1 AND company_id=$2"; // binds=2
pub const RD_FILES_PUBLICATION_CONTENT_LOCK: &str = "RD_FILES_PUBLICATION_CONTENT_LOCK";
const SQL_RD_FILES_PUBLICATION_CONTENT_LOCK: &str =
    "LOCK TABLE attachment_publications IN SHARE ROW EXCLUSIVE MODE"; // binds=0
pub const RD_FILES_SET_PURPOSES: &str = "RD_FILES_SET_PURPOSES";
const SQL_RD_FILES_SET_PURPOSES: &str = "SELECT id,purpose_key,component_kind,component_ref FROM attachment_sets WHERE company_id=$1 AND id = ANY(ARRAY(SELECT jsonb_array_elements_text($2::jsonb)))"; // binds=2

pub const RD_FILES_PORTAL_OBLIGATION_LOCK: &str = "RD_FILES_PORTAL_OBLIGATION_LOCK";
const SQL_RD_FILES_PORTAL_OBLIGATION_LOCK: &str = "LOCK TABLE attachment_sets,attachment_links,attachments,upload_intents,attachment_scan_attempts,attachment_publications,attachment_events IN SHARE MODE"; // binds=0
pub const RD_FILES_PORTAL_OBLIGATION_FACTS: &str = "RD_FILES_PORTAL_OBLIGATION_FACTS";
const SQL_RD_FILES_PORTAL_OBLIGATION_FACTS: &str = "WITH scope AS(SELECT $1::text company_id),sets AS MATERIALIZED(SELECT native.* FROM attachment_sets native,scope WHERE native.company_id=scope.company_id AND native.target_type='customer_access_binding')\n SELECT 'file-link' kind,link.id,to_jsonb(link)||jsonb_build_object('set',to_jsonb(set),'attachment',to_jsonb(attachment),'upload',to_jsonb(upload)) fact,COALESCE(link.state='draft' OR link.state='bound' AND (set.state<>'bound' OR binding.id IS NULL OR binding.company_id<>set.company_id OR attachment.id IS NULL OR attachment.company_id<>set.company_id OR attachment.source_state='quarantined' OR EXISTS(SELECT 1 FROM attachment_scan_attempts attempt WHERE attempt.attachment_id=attachment.id AND attempt.state IN ('pending','running','error') AND NOT EXISTS(SELECT 1 FROM attachment_scan_attempts newer WHERE newer.attachment_id=attempt.attachment_id AND newer.attempt>attempt.attempt))),true) pending FROM sets set JOIN attachment_links link ON link.set_id=set.id LEFT JOIN customer_access_bindings binding ON binding.id=set.target_id LEFT JOIN attachments attachment ON attachment.id=link.attachment_id LEFT JOIN upload_intents upload ON upload.id=link.upload_intent_id\n UNION ALL SELECT 'unexpected-publication',publication.id,to_jsonb(publication),publication.state='approved' OR publication.state='draft' AND COALESCE(link.state IN ('draft','bound'),false) FROM attachment_publications publication CROSS JOIN scope LEFT JOIN attachment_links link ON link.id=publication.source_link_id WHERE publication.company_id=scope.company_id AND publication.target_type='customer_access_binding' ORDER BY kind,id"; // binds=1
pub const RD_FILES_PERFORMANCE_OBLIGATION_LOCK: &str = "RD_FILES_PERFORMANCE_OBLIGATION_LOCK";
const SQL_RD_FILES_PERFORMANCE_OBLIGATION_LOCK: &str = "LOCK TABLE attachment_sets,attachment_links,attachments,upload_intents,attachment_scan_attempts,attachment_publications,attachment_events IN SHARE MODE"; // binds=0
pub const RD_FILES_PERFORMANCE_OBLIGATION_FACTS: &str = "RD_FILES_PERFORMANCE_OBLIGATION_FACTS";
const SQL_RD_FILES_PERFORMANCE_OBLIGATION_FACTS: &str = "WITH scope AS(SELECT $1::text company_id),sets AS MATERIALIZED(SELECT s.* FROM attachment_sets s,scope WHERE s.company_id=scope.company_id AND s.target_type='hr_evaluation_assessment')\n SELECT 'file-set' kind,s.id,s.target_id,to_jsonb(s) image,s.state='draft' pending FROM sets s\n UNION ALL SELECT 'file-link',l.id,s.target_id,to_jsonb(l)||jsonb_build_object('set',to_jsonb(s),'attachment',to_jsonb(a),'upload',to_jsonb(u),'scans',(SELECT jsonb_agg(to_jsonb(scan) ORDER BY scan.id) FROM attachment_scan_attempts scan WHERE scan.attachment_id=a.id)),\n COALESCE(l.state='draft' OR l.state='bound' AND (s.state<>'bound' OR a.id IS NULL OR a.company_id IS DISTINCT FROM s.company_id OR a.source_state='quarantined' OR EXISTS(SELECT 1 FROM attachment_scan_attempts scan WHERE scan.attachment_id=a.id AND scan.state IN ('pending','running','error') AND NOT EXISTS(SELECT 1 FROM attachment_scan_attempts newer WHERE newer.attachment_id=scan.attachment_id AND newer.attempt>scan.attempt))),true)\n FROM sets s JOIN attachment_links l ON l.set_id=s.id LEFT JOIN attachments a ON a.id=l.attachment_id LEFT JOIN upload_intents u ON u.id=l.upload_intent_id\n UNION ALL SELECT 'publication',p.id,p.target_id,to_jsonb(p),p.state IN ('approved','draft') FROM attachment_publications p,scope WHERE p.company_id=scope.company_id AND p.target_type='hr_evaluation_assessment'\n ORDER BY kind,id"; // binds=1
pub const RD_FILES_MARKETING_OBLIGATION_LOCK: &str = "RD_FILES_MARKETING_OBLIGATION_LOCK";
const SQL_RD_FILES_MARKETING_OBLIGATION_LOCK: &str = "LOCK TABLE attachment_sets,attachment_links,attachments,upload_intents,attachment_scan_attempts,attachment_publications,attachment_events IN SHARE MODE"; // binds=0
pub const RD_FILES_MARKETING_OBLIGATION_FACTS: &str = "RD_FILES_MARKETING_OBLIGATION_FACTS";
const SQL_RD_FILES_MARKETING_OBLIGATION_FACTS: &str = "WITH scope AS(SELECT $1::text company_id),sets AS MATERIALIZED(SELECT s.* FROM attachment_sets s,scope WHERE s.company_id=scope.company_id AND s.target_type IN ('marketing_asset','marketing_campaign'))\n SELECT 'file-link' kind,l.id,s.target_type,s.target_id,to_jsonb(l)||jsonb_build_object('set',to_jsonb(s),'source',to_jsonb(a),'upload',to_jsonb(u)) fact,\n COALESCE(l.state='draft' OR l.state='bound' AND (s.state<>'bound' OR a.id IS NULL OR a.company_id<>s.company_id OR a.source_state='quarantined' OR EXISTS(SELECT 1 FROM attachment_scan_attempts scan WHERE scan.attachment_id=a.id AND scan.state IN ('pending','running','error') AND NOT EXISTS(SELECT 1 FROM attachment_scan_attempts newer WHERE newer.attachment_id=scan.attachment_id AND newer.attempt>scan.attempt))),true) pending\n FROM sets s JOIN attachment_links l ON l.set_id=s.id LEFT JOIN attachments a ON a.id=l.attachment_id LEFT JOIN upload_intents u ON u.id=l.upload_intent_id\n UNION ALL SELECT 'public-creative',p.id,p.target_type,p.target_id,to_jsonb(p)||jsonb_build_object('set',to_jsonb(s),'link',to_jsonb(l)),p.state='approved' OR p.state='draft' AND COALESCE(l.state IN ('draft','bound'),false)\n FROM attachment_publications p CROSS JOIN scope LEFT JOIN attachment_links l ON l.id=p.source_link_id LEFT JOIN sets s ON s.id=l.set_id\n WHERE p.company_id=scope.company_id AND p.target_type IN ('marketing_asset','marketing_campaign') ORDER BY kind,id"; // binds=1
pub const RD_FILES_ECOMMERCE_OBLIGATION_LOCK: &str = "RD_FILES_ECOMMERCE_OBLIGATION_LOCK";
const SQL_RD_FILES_ECOMMERCE_OBLIGATION_LOCK: &str = "LOCK TABLE attachment_sets,attachment_links,attachments,upload_intents,attachment_scan_attempts,attachment_publications,attachment_events IN SHARE MODE"; // binds=0
pub const RD_FILES_ECOMMERCE_OBLIGATION_FACTS: &str = "RD_FILES_ECOMMERCE_OBLIGATION_FACTS";
const SQL_RD_FILES_ECOMMERCE_OBLIGATION_FACTS: &str = "WITH scope AS(SELECT $1::text company_id),sets AS MATERIALIZED(SELECT s.* FROM attachment_sets s,scope WHERE s.company_id=scope.company_id AND s.target_type='ecommerce_listing')\n SELECT 'file-link' kind,l.id,s.target_id,to_jsonb(l)||jsonb_build_object('set',to_jsonb(s),'source',to_jsonb(a),'upload',to_jsonb(u)) fact,COALESCE(l.state='draft' OR l.state='bound' AND (s.state<>'bound' OR a.id IS NULL OR a.company_id<>s.company_id OR a.source_state='quarantined' OR EXISTS(SELECT 1 FROM attachment_scan_attempts scan WHERE scan.attachment_id=a.id AND scan.state IN ('pending','running','error') AND NOT EXISTS(SELECT 1 FROM attachment_scan_attempts newer WHERE newer.attachment_id=scan.attachment_id AND newer.attempt>scan.attempt))),true) pending\n FROM sets s JOIN attachment_links l ON l.set_id=s.id LEFT JOIN attachments a ON a.id=l.attachment_id LEFT JOIN upload_intents u ON u.id=l.upload_intent_id\n UNION ALL SELECT 'publication',p.id,p.target_id,to_jsonb(p)||jsonb_build_object('set',to_jsonb(s),'link',to_jsonb(l)),p.state='approved' OR p.state='draft' AND COALESCE(l.state IN ('draft','bound'),false) FROM attachment_publications p CROSS JOIN scope LEFT JOIN attachment_links l ON l.id=p.source_link_id LEFT JOIN sets s ON s.id=l.set_id WHERE p.company_id=scope.company_id AND p.target_type='ecommerce_listing' ORDER BY kind,id"; // binds=1

const SQL_RD_FILES_AGENT_IMAGE_SOURCE: &str = "SELECT a.object_key,a.checksum_sha256,a.media_type,a.bytes FROM attachments a JOIN social_post_drafts d ON d.id=a.owner_id WHERE a.id=$1 AND d.company_id=$2 AND a.owner_type='social_draft' AND (d.published_post_id=$3 OR (d.edit_post_id=$4 AND d.edit_saved_version IS NOT NULL) OR (d.comment_parent_post_id=$5 AND d.published_comment_id=$6)) AND a.revoked_at IS NULL AND a.media_type IN ('image/jpeg','image/png','image/webp')"; // binds=6

pub const RD_FILES_FINANCE_FIELD_JOURNAL_OWNED: &str = "RD_FILES_FINANCE_FIELD_JOURNAL_OWNED";
const SQL_RD_FILES_FINANCE_FIELD_JOURNAL_OWNED: &str =
    "SELECT erpx_finance_field_journal_owned($1,NULL) marker"; // binds=1
pub const RD_FILES_FINANCE_FIELD_PAYMENT_OWNED: &str = "RD_FILES_FINANCE_FIELD_PAYMENT_OWNED";
const SQL_RD_FILES_FINANCE_FIELD_PAYMENT_OWNED: &str =
    "SELECT erpx_finance_field_payment_owned($1) marker"; // binds=1

const SQL_RD_FILES_PORTAL_TARGET_SET: &str = "SELECT s.target_id,s.target_type,s.purpose_key FROM attachment_sets s WHERE s.id=$1 AND s.target_type='customer_access_binding' AND s.purpose_key='customer_support_evidence'"; // binds=1
pub const RD_FILES_PORTAL_TARGET_LINK: &str = "RD_FILES_PORTAL_TARGET_LINK";
const SQL_RD_FILES_PORTAL_TARGET_LINK: &str = "SELECT s.target_id,s.target_type,s.purpose_key FROM attachment_sets s JOIN attachment_links l ON l.set_id=s.id WHERE l.id=$1 AND s.target_type='customer_access_binding' AND s.purpose_key='customer_support_evidence'"; // binds=1
pub const RD_FILES_PORTAL_TARGET_UPLOAD: &str = "RD_FILES_PORTAL_TARGET_UPLOAD";
const SQL_RD_FILES_PORTAL_TARGET_UPLOAD: &str = "SELECT s.target_id,s.target_type,s.purpose_key FROM attachment_sets s JOIN upload_intents u ON u.attachment_set_id=s.id WHERE u.id=$1 AND s.target_type='customer_access_binding' AND s.purpose_key='customer_support_evidence'"; // binds=1
pub const RD_FILES_PORTAL_PREVIEW_AUDITS: &str = "RD_FILES_PORTAL_PREVIEW_AUDITS";
const SQL_RD_FILES_PORTAL_PREVIEW_AUDITS: &str = "SELECT event.id,to_jsonb(event)::text image FROM attachment_access_events event WHERE event.link_id=$1 AND event.actor_id=$2 AND event.variant='preview' AND event.outcome='allowed' ORDER BY event.id"; // binds=2

const SQL_RD_FILES_LEGACY_SOURCE_ALLOWED: &str =
    "SELECT erpx_files_legacy_cleanup_source_allowed($1) AS allowed"; // binds=1
pub const RD_FILES_LEGACY_OBJECT_ALLOWED: &str = "RD_FILES_LEGACY_OBJECT_ALLOWED";
const SQL_RD_FILES_LEGACY_OBJECT_ALLOWED: &str = "SELECT erpx_files_legacy_cleanup_object_allowed($1,$2) AND NOT EXISTS(SELECT 1 FROM field_upload_publication_pins WHERE company_id=$3 AND object_key=$4 AND state='active') AND NOT EXISTS(SELECT 1 FROM field_upload_object_cleanup_claims WHERE company_id=$5 AND object_key=$6) AND NOT EXISTS(SELECT 1 FROM upload_intents u LEFT JOIN attachment_sets s ON s.id=u.attachment_set_id WHERE u.company_id=$7 AND $8 IN (u.staging_key,u.quarantine_key,u.final_key) AND (erpx_files_native_target_owned(u.owner_type,u.owner_id) OR erpx_files_native_target_owned(s.target_type,s.target_id))) AS allowed"; // binds=8
pub const RD_FILES_UPLOAD_OBJECT_REFERENCED: &str = "RD_FILES_UPLOAD_OBJECT_REFERENCED";
const SQL_RD_FILES_UPLOAD_OBJECT_REFERENCED: &str = "SELECT 1 WHERE EXISTS(SELECT 1 FROM attachments WHERE company_id=$1 AND (object_key=$2 OR preview_object_key=$3)) OR EXISTS(SELECT 1 FROM attachment_storage_ledger WHERE company_id=$4 AND object_key=$5) OR EXISTS(SELECT 1 FROM upload_intents WHERE company_id=$6 AND id<>$7 AND $8 IN (staging_key,quarantine_key,final_key))"; // binds=8
pub const RD_FILES_FIELD_ATTACHMENT_OWNED: &str = "RD_FILES_FIELD_ATTACHMENT_OWNED";
const SQL_RD_FILES_FIELD_ATTACHMENT_OWNED: &str =
    "SELECT erpx_files_field_attachment_owned($1) AS owned"; // binds=1

const SQL_RD_FILES_ORPHAN_PENDING: &str = "SELECT 1 FROM attachment_orphan_preservations p WHERE p.object_key=$1 AND NOT EXISTS(SELECT 1 FROM attachment_orphan_preservation_events e WHERE e.preservation_id=p.id AND e.event_kind='restored')"; // binds=1
pub const RD_FILES_TASK_PRIVATE_SOURCE: &str = "RD_FILES_TASK_PRIVATE_SOURCE";
const SQL_RD_FILES_TASK_PRIVATE_SOURCE: &str = "SELECT s.target_id \"targetId\",s.purpose_key \"purposeKey\",s.component_kind \"componentKind\", jsonb_build_object('link',to_jsonb(l),'set',to_jsonb(s),'source',to_jsonb(a))::text witness FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id WHERE l.id=$1 AND s.company_id=$2 AND s.target_type='staff_task'"; // binds=2
pub const RD_FILES_SOCIAL_AGENT_IMAGE: &str = "RD_FILES_SOCIAL_AGENT_IMAGE";
const SQL_RD_FILES_SOCIAL_AGENT_IMAGE: &str = "SELECT a.object_key,a.checksum_sha256,a.media_type,a.bytes, jsonb_build_object('attachment',to_jsonb(a),'draft',to_jsonb(d),'intent',to_jsonb(u), 'scans',(SELECT jsonb_agg(to_jsonb(scan) ORDER BY scan.id) FROM attachment_scan_attempts scan WHERE scan.attachment_id=a.id))::text witness FROM attachments a JOIN social_post_drafts d ON d.id=a.owner_id LEFT JOIN upload_intents u ON u.id=a.upload_id AND u.company_id=a.company_id WHERE a.id=$1 AND d.company_id=$2 AND a.owner_type='social_draft' AND (d.published_post_id=$3 OR d.edit_post_id=$4 AND d.edit_saved_version IS NOT NULL OR d.comment_parent_post_id=$5 AND d.published_comment_id=$6) AND a.revoked_at IS NULL AND a.media_type IN ('image/jpeg','image/png','image/webp')"; // binds=6

const SQL_RD_FILES_OBJECT_REFERENCED: &str = "SELECT 1 WHERE EXISTS(SELECT 1 FROM attachments WHERE object_key=$1 OR preview_object_key=$2) OR EXISTS(SELECT 1 FROM upload_intents WHERE quarantine_key=$3 OR staging_key=$4) OR EXISTS(SELECT 1 FROM attachment_storage_ledger WHERE object_key=$5) OR EXISTS(SELECT 1 FROM attachment_publications WHERE derivative_object_key=$6) OR EXISTS(SELECT 1 FROM attachment_orphan_preservations WHERE object_key=$7)"; // binds=7

const SQL_RD_FILES_PRIVATE_READ_ROUTE: &str = "SELECT s.id \"setId\",s.target_type \"targetType\",s.target_id \"targetId\",s.purpose_key \"purposeKey\",s.component_kind \"componentKind\",s.component_ref \"componentRef\" FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.id=$1 AND s.company_id=$2"; // binds=2
pub const RD_FILES_PRIVATE_READ_SOURCE: &str = "RD_FILES_PRIVATE_READ_SOURCE";
const SQL_RD_FILES_PRIVATE_READ_SOURCE: &str = "SELECT s.id \"setId\",s.target_type \"targetType\",s.target_id \"targetId\",s.purpose_key \"purposeKey\",s.component_kind \"componentKind\",s.component_ref \"componentRef\",jsonb_build_object('link',to_jsonb(l),'set',to_jsonb(s),'source',to_jsonb(a),'intent',to_jsonb(u),'scans',(SELECT jsonb_agg(to_jsonb(scan) ORDER BY scan.id) FROM attachment_scan_attempts scan WHERE scan.attachment_id=a.id))::text witness FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id LEFT JOIN upload_intents u ON u.id=coalesce(l.upload_intent_id,a.upload_id) AND u.company_id=s.company_id WHERE l.id=$1 AND s.company_id=$2"; // binds=2
pub const RD_FILES_FINANCE_REVIEW_SOURCES: &str = "RD_FILES_FINANCE_REVIEW_SOURCES";
const SQL_RD_FILES_FINANCE_REVIEW_SOURCES: &str = "SELECT l.id link_id,l.attachment_id source_id,l.state link_state,s.state set_state,s.purpose_key,a.checksum_sha256,a.media_type,a.bytes,a.source_state FROM attachment_sets s JOIN attachment_links l ON l.set_id=s.id LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id WHERE s.company_id=$1 AND s.target_type=$2 AND s.target_id=$3 AND l.state IN ('draft','bound') ORDER BY s.purpose_key,l.id"; // binds=3

const SQL_RD_FILES_COMMERCE_DELIVERY_ROWS: &str = "SELECT a.id attachment_id,a.original_name,a.media_type,a.bytes,a.checksum_sha256,a.created_at FROM attachments a WHERE a.owner_type='commerce_order_delivery' AND a.owner_id=$1 AND a.purpose='proof_of_delivery' AND a.revoked_at IS NULL AND NOT EXISTS(SELECT 1 FROM attachment_links canonical WHERE canonical.attachment_id=a.id) AND NOT EXISTS(SELECT 1 FROM (SELECT \"fulfillment_id\",\"attachment_id\",\"linked_by\",\"linked_at\" FROM commerce_fulfillment_evidence) e WHERE e.attachment_id=a.id) ORDER BY a.created_at DESC,a.id"; // binds=1
pub const RD_FILES_COMMERCE_DELIVERY_EXISTS: &str = "RD_FILES_COMMERCE_DELIVERY_EXISTS";
const SQL_RD_FILES_COMMERCE_DELIVERY_EXISTS: &str = "SELECT 1 ok FROM attachments a WHERE a.id=$1 AND a.owner_type='commerce_order_delivery' AND a.owner_id=$2 AND a.purpose='proof_of_delivery' AND a.revoked_at IS NULL AND NOT EXISTS(SELECT 1 FROM attachment_links canonical WHERE canonical.attachment_id=a.id) AND NOT EXISTS(SELECT 1 FROM (SELECT \"fulfillment_id\",\"attachment_id\",\"linked_by\",\"linked_at\" FROM commerce_fulfillment_evidence) e WHERE e.attachment_id=a.id)"; // binds=2
pub const RD_FILES_COMMERCE_DRAFT_SET: &str = "RD_FILES_COMMERCE_DRAFT_SET";
const SQL_RD_FILES_COMMERCE_DRAFT_SET: &str = "SELECT s.id FROM attachment_sets s JOIN attachment_links l ON l.set_id=s.id WHERE s.company_id=$1 AND s.target_type='invoice_payment' AND s.target_id=$2 AND s.component_kind='action' AND s.component_ref='legacy-upload-adapter' AND s.purpose_key='payment_slip' AND s.expected_target_version=$3 AND s.state='draft' AND l.state='draft' AND l.attachment_id=$4 ORDER BY s.created_at,s.id LIMIT 1"; // binds=4

const SQL_RD_FILES_APP_PORTAL_RESERVATION: &str = "SELECT declared_bytes,media_type FROM upload_intents WHERE id=$1 AND attachment_set_id IS NOT NULL AND created_by=$2 AND company_id=$3"; // binds=3
pub const RD_FILES_APP_PREVIOUS_OBJECT: &str = "RD_FILES_APP_PREVIOUS_OBJECT";
const SQL_RD_FILES_APP_PREVIOUS_OBJECT: &str = "SELECT object_key FROM attachments WHERE id=$1"; // binds=1
pub const RD_FILES_APP_RECONCILIATION_READY: &str = "RD_FILES_APP_RECONCILIATION_READY";
const SQL_RD_FILES_APP_RECONCILIATION_READY: &str = "SELECT ready FROM attachment_reconciliation_runs WHERE mode='final' AND upload_frozen=true AND checksums_verified=true ORDER BY created_at DESC LIMIT 1"; // binds=0
pub const RD_FILES_APP_CANONICAL_LINKS: &str = "RD_FILES_APP_CANONICAL_LINKS";
const SQL_RD_FILES_APP_CANONICAL_LINKS: &str = "SELECT l.id,s.target_type FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.attachment_id=$1 AND s.company_id=$2 AND l.state IN ('draft','bound') ORDER BY CASE l.state WHEN 'bound' THEN 0 ELSE 1 END,l.created_at"; // binds=2
pub const RD_FILES_APP_UNIVERSAL_RESERVATION: &str = "RD_FILES_APP_UNIVERSAL_RESERVATION";
const SQL_RD_FILES_APP_UNIVERSAL_RESERVATION: &str = "SELECT u.declared_bytes,u.media_type,u.attachment_set_id,u.owner_type,u.purpose, s.component_kind,s.component_ref,s.purpose_key,s.expected_target_version, EXISTS(SELECT 1 FROM attachment_events event WHERE set_id=s.id AND event.company_id=s.company_id AND event.action='set.created' AND COALESCE((event.details_json::jsonb->>'compatibilityAdapter')::boolean,false)=true) compatibility_adapter FROM upload_intents u JOIN attachment_sets s ON s.id=u.attachment_set_id WHERE u.id=$1 AND u.created_by=$2 AND u.company_id=$3";

const SQL_RD_FILES_MARKETING_CREATIVE: &str = "SELECT p.id,p.alt_text,p.revision,p.derivative_media_type FROM attachment_publications p WHERE p.id=$1 AND EXISTS(SELECT 1 FROM attachment_publications p JOIN attachment_links l ON l.id=p.source_link_id AND l.state='bound' JOIN attachment_sets s ON s.id=l.set_id AND s.company_id=p.company_id AND s.state='bound' JOIN attachments a ON a.id=l.attachment_id AND a.company_id=p.company_id AND a.source_state='available' WHERE p.id=$2 AND p.company_id=$3 AND p.state='approved' AND p.target_type='marketing_asset' AND p.target_id=$4 AND s.target_type=p.target_type AND s.target_id=p.target_id AND s.purpose_key='creative')"; // binds=4
pub const RD_FILES_MARKETING_IMAGE: &str = "RD_FILES_MARKETING_IMAGE";
const SQL_RD_FILES_MARKETING_IMAGE: &str = "SELECT jsonb_build_array(to_jsonb(p),to_jsonb(l),to_jsonb(s),to_jsonb(a))::text image FROM attachment_publications p JOIN attachment_links l ON l.id=p.source_link_id JOIN attachment_sets s ON s.id=l.set_id JOIN attachments a ON a.id=l.attachment_id WHERE p.id=$1 AND p.company_id=$2 AND p.target_type='marketing_asset' AND p.target_id=$3 AND s.company_id=p.company_id AND a.company_id=p.company_id"; // binds=3

const SQL_RD_FILES_SUPPORT_SHARED: &str = "SELECT link.id \"linkId\",COALESCE(NULLIF(link.caption,''),'Shared support document') label,true \"previewAvailable\" FROM attachment_sets evidence_set JOIN attachment_links link ON link.set_id=evidence_set.id AND link.state='bound' JOIN attachments attachment ON attachment.id=link.attachment_id AND attachment.company_id=evidence_set.company_id WHERE evidence_set.company_id=$1 AND evidence_set.target_type='support_ticket' AND evidence_set.target_id=$2 AND evidence_set.purpose_key='customer_shareable' AND evidence_set.state='bound' AND attachment.source_state='available' AND attachment.revoked_at IS NULL AND attachment.preview_object_key IS NOT NULL ORDER BY link.bound_at,link.id"; // binds=2
pub const RD_FILES_QUALITY_EVIDENCE_DESCRIPTORS: &str = "RD_FILES_QUALITY_EVIDENCE_DESCRIPTORS";
const SQL_RD_FILES_QUALITY_EVIDENCE_DESCRIPTORS: &str = "SELECT ia.inspection_id,ia.ordinal,a.id,a.original_name,a.media_type,a.bytes,a.checksum_sha256 FROM (SELECT \"inspection_id\",\"attachment_id\",\"ordinal\" FROM inventory_quality_inspection_attachments) ia JOIN (SELECT \"id\",\"hold_id\",\"reviewed_version\",\"result\",\"evidence\",\"inspected_by\",\"created_at\",\"spec_id\",\"spec_version\" FROM inventory_quality_inspections) i ON i.id=ia.inspection_id JOIN attachments a ON a.id=ia.attachment_id AND a.revoked_at IS NULL WHERE i.hold_id=$1 ORDER BY i.created_at,ia.ordinal"; // binds=1

const SQL_RD_FILES_DOCUMENT_SOURCE: &str = "SELECT * FROM attachments WHERE id=$1 AND company_id=$2 AND revoked_at IS NULL AND source_state='available' AND owner_type IN ('expense_claim','expense_payment')"; // binds=2
pub const RD_FILES_DOCUMENT_DERIVATIVE: &str = "RD_FILES_DOCUMENT_DERIVATIVE";
const SQL_RD_FILES_DOCUMENT_DERIVATIVE: &str = "SELECT id,checksum_sha256 FROM attachment_derivatives WHERE attachment_id=$1 AND page_number=$2 AND original_checksum=$3"; // binds=3

const SQL_RD_FILES_ORPHAN_COLUMNS: &str = "SELECT table_name,column_name FROM information_schema.columns WHERE table_schema='public' AND (data_type IN ('text','character varying','json','jsonb') OR udt_name IN ('_text','_varchar')) AND table_name NOT LIKE 'pg_%' ORDER BY table_name,column_name"; // binds=0
const SQL_RD_FILES_BETA_MANAGEMENT_STORAGE: &str = "SELECT (COALESCE(SUM(a.bytes),0)+COALESCE((SELECT SUM(bytes) FROM attachment_derivatives WHERE company_id=$1),0))::bigint bytes FROM attachments a WHERE a.revoked_at IS NULL AND (\n               (a.owner_type='social_draft' AND EXISTS(SELECT 1 FROM social_post_drafts p WHERE p.id=a.owner_id AND p.company_id=$2)) OR\n               (a.owner_type='staff_task' AND EXISTS(SELECT 1 FROM staff_tasks t WHERE t.id=a.owner_id AND t.company_id=$3)) OR\n               (a.owner_type='expense_claim' AND EXISTS(SELECT 1 FROM finance_expenses e WHERE e.id=a.owner_id AND e.company_id=$4)) OR\n               (a.owner_type='expense_payment' AND EXISTS(SELECT 1 FROM expense_payment_drafts e WHERE e.id=a.owner_id AND e.company_id=$5)) OR\n               (a.owner_type='leave_request' AND EXISTS(SELECT 1 FROM leave_requests l WHERE l.id=a.owner_id AND l.company_id=$6)))"; // binds=6
pub const RD_FILES_ORPHAN_SEALED: &str = "RD_FILES_ORPHAN_SEALED";
const SQL_RD_FILES_ORPHAN_SEALED: &str = "SELECT id,object_sha256,manifest_sha256,bytes,preservation_mode FROM attachment_orphan_preservations WHERE object_key=$1"; // binds=1
pub const RD_FILES_ORPHAN_PRIOR: &str = "RD_FILES_ORPHAN_PRIOR";
const SQL_RD_FILES_ORPHAN_PRIOR: &str =
    "SELECT * FROM attachment_orphan_preservations WHERE object_key=$1"; // binds=1
pub const RD_FILES_ORPHAN_RESTORED: &str = "RD_FILES_ORPHAN_RESTORED";
const SQL_RD_FILES_ORPHAN_RESTORED: &str = "SELECT 1 FROM attachment_orphan_preservation_events WHERE preservation_id=$1 AND event_kind='restored'"; // binds=1

const SQL_RD_FILES_LEAVE_AVAILABLE_CANONICAL: &str = "SELECT DISTINCT set_row.id,source.id source_id FROM attachment_sets set_row JOIN (SELECT \"id\",\"number\",\"employee_id\",\"company_id\",\"branch_id\",\"start_date\",\"days\",\"handover_note\",\"state\",\"version\",\"created_by\",\"prepared_by\",\"decided_by\",\"decision_note\",\"last_command_id\",\"created_at\",\"updated_at\",\"department_id\",\"person_id\",\"engagement_id\",\"leave_type_id\",\"end_date\",\"start_segment\",\"end_segment\",\"policy_version_id\",\"calculated_units\",\"calculation_snapshot\",\"cancellation_state\",\"evidence_policy_snapshot\",\"evidence_due_at\",\"evidence_version\",\"submitted_at\" FROM leave_requests) request ON request.id=set_row.target_id AND request.company_id=set_row.company_id JOIN attachment_links link ON link.set_id=set_row.id AND link.state IN ('draft','bound') JOIN attachments source ON source.id=link.attachment_id AND source.company_id=set_row.company_id AND source.source_state='available' WHERE set_row.target_type='leave_request' AND set_row.target_id=$1 AND set_row.purpose_key=$2 AND set_row.state IN ('draft','bound') ORDER BY set_row.id,source.id"; // binds=2
pub const RD_FILES_LEAVE_AVAILABLE_LEGACY: &str = "RD_FILES_LEAVE_AVAILABLE_LEGACY";
const SQL_RD_FILES_LEAVE_AVAILABLE_LEGACY: &str = "SELECT source.id FROM attachments source JOIN (SELECT \"id\",\"number\",\"employee_id\",\"company_id\",\"branch_id\",\"start_date\",\"days\",\"handover_note\",\"state\",\"version\",\"created_by\",\"prepared_by\",\"decided_by\",\"decision_note\",\"last_command_id\",\"created_at\",\"updated_at\",\"department_id\",\"person_id\",\"engagement_id\",\"leave_type_id\",\"end_date\",\"start_segment\",\"end_segment\",\"policy_version_id\",\"calculated_units\",\"calculation_snapshot\",\"cancellation_state\",\"evidence_policy_snapshot\",\"evidence_due_at\",\"evidence_version\",\"submitted_at\" FROM leave_requests) request ON request.id=source.owner_id AND request.company_id=source.company_id WHERE source.owner_type='leave_request' AND source.owner_id=$1 AND source.revoked_at IS NULL AND source.purpose=$2 AND source.source_state='available' AND NOT EXISTS(SELECT 1 FROM attachment_links link WHERE link.attachment_id=source.id)"; // binds=2
pub const RD_FILES_LEAVE_CANONICAL_MANIFEST: &str = "RD_FILES_LEAVE_CANONICAL_MANIFEST";
const SQL_RD_FILES_LEAVE_CANONICAL_MANIFEST: &str = "SELECT set_row.id set_id,set_row.state set_state,set_row.purpose_key,link.id link_id, source.id source_id,source.checksum_sha256,source.detected_media_type, source.media_type,source.bytes FROM attachment_sets set_row JOIN (SELECT \"id\",\"number\",\"employee_id\",\"company_id\",\"branch_id\",\"start_date\",\"days\",\"handover_note\",\"state\",\"version\",\"created_by\",\"prepared_by\",\"decided_by\",\"decision_note\",\"last_command_id\",\"created_at\",\"updated_at\",\"department_id\",\"person_id\",\"engagement_id\",\"leave_type_id\",\"end_date\",\"start_segment\",\"end_segment\",\"policy_version_id\",\"calculated_units\",\"calculation_snapshot\",\"cancellation_state\",\"evidence_policy_snapshot\",\"evidence_due_at\",\"evidence_version\",\"submitted_at\" FROM leave_requests) request ON request.id=set_row.target_id AND request.company_id=set_row.company_id JOIN attachment_links link ON link.set_id=set_row.id JOIN attachments source ON source.id=link.attachment_id AND source.company_id=set_row.company_id WHERE set_row.target_type='leave_request' AND set_row.target_id=$1 AND set_row.state IN ('draft','bound') AND link.state IN ('draft','bound') AND source.source_state='available' ORDER BY set_row.created_at,link.created_at,link.id"; // binds=1
pub const RD_FILES_LEAVE_LEGACY_MANIFEST: &str = "RD_FILES_LEAVE_LEGACY_MANIFEST";
const SQL_RD_FILES_LEAVE_LEGACY_MANIFEST: &str = "SELECT source.id,source.checksum_sha256,source.detected_media_type, source.media_type,source.bytes,source.purpose FROM attachments source JOIN (SELECT \"id\",\"number\",\"employee_id\",\"company_id\",\"branch_id\",\"start_date\",\"days\",\"handover_note\",\"state\",\"version\",\"created_by\",\"prepared_by\",\"decided_by\",\"decision_note\",\"last_command_id\",\"created_at\",\"updated_at\",\"department_id\",\"person_id\",\"engagement_id\",\"leave_type_id\",\"end_date\",\"start_segment\",\"end_segment\",\"policy_version_id\",\"calculated_units\",\"calculation_snapshot\",\"cancellation_state\",\"evidence_policy_snapshot\",\"evidence_due_at\",\"evidence_version\",\"submitted_at\" FROM leave_requests) request ON request.id=source.owner_id AND request.company_id=source.company_id WHERE source.owner_type='leave_request' AND source.owner_id=$1 AND source.revoked_at IS NULL AND source.source_state='available' AND NOT EXISTS(SELECT 1 FROM attachment_links link WHERE link.attachment_id=source.id) ORDER BY source.created_at,source.id"; // binds=1
pub const RD_FILES_LEAVE_PENDING: &str = "RD_FILES_LEAVE_PENDING";
const SQL_RD_FILES_LEAVE_PENDING: &str = "SELECT count(*)::int count FROM attachment_sets set_row JOIN (SELECT \"id\",\"number\",\"employee_id\",\"company_id\",\"branch_id\",\"start_date\",\"days\",\"handover_note\",\"state\",\"version\",\"created_by\",\"prepared_by\",\"decided_by\",\"decision_note\",\"last_command_id\",\"created_at\",\"updated_at\",\"department_id\",\"person_id\",\"engagement_id\",\"leave_type_id\",\"end_date\",\"start_segment\",\"end_segment\",\"policy_version_id\",\"calculated_units\",\"calculation_snapshot\",\"cancellation_state\",\"evidence_policy_snapshot\",\"evidence_due_at\",\"evidence_version\",\"submitted_at\" FROM leave_requests) request ON request.id=set_row.target_id AND request.company_id=set_row.company_id JOIN attachment_links link ON link.set_id=set_row.id LEFT JOIN attachments source ON source.id=link.attachment_id AND source.company_id=set_row.company_id LEFT JOIN upload_intents intent ON intent.id=link.upload_intent_id AND intent.company_id=set_row.company_id WHERE set_row.target_type='leave_request' AND set_row.target_id=$1 AND set_row.state='draft' AND link.state='draft' AND ((link.attachment_id IS NULL AND intent.id IS NOT NULL) OR (source.id IS NOT NULL AND source.source_state<>'available'))"; // binds=1

const SQL_RD_FILES_LEGAL_CANONICAL_SOURCE: &str = "SELECT id,object_key,checksum_sha256,source_state,legal_hold FROM attachments WHERE id=$1 AND company_id=$2 AND owner_type='legal_item' AND owner_id=$3"; // binds=3
pub const RD_FILES_LEGAL_PRESERVATION_SOURCE: &str = "RD_FILES_LEGAL_PRESERVATION_SOURCE";
const SQL_RD_FILES_LEGAL_PRESERVATION_SOURCE: &str = "SELECT a.*,(SELECT l.id FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id\n          WHERE l.attachment_id=a.id AND s.company_id=a.company_id AND s.target_type=a.owner_type AND s.target_id=a.owner_id\n            AND l.state IN ('draft','bound') ORDER BY CASE l.state WHEN 'bound' THEN 0 ELSE 1 END,l.created_at LIMIT 1) attachment_link_id\n         FROM attachments a WHERE a.id=$1 AND a.company_id=$2 AND a.revoked_at IS NULL"; // binds=2
pub const RD_FILES_LEGAL_STORED_LEDGER: &str = "RD_FILES_LEGAL_STORED_LEDGER";
const SQL_RD_FILES_LEGAL_STORED_LEDGER: &str = "SELECT id,object_key,bytes,variant FROM attachment_storage_ledger WHERE attachment_id=$1 AND state='stored' ORDER BY id"; // binds=1
pub const RD_FILES_LEGAL_LOCKED_SOURCE: &str = "RD_FILES_LEGAL_LOCKED_SOURCE";
const SQL_RD_FILES_LEGAL_LOCKED_SOURCE: &str = "SELECT object_key,checksum_sha256,source_state,legal_hold FROM attachments WHERE id=$1 AND company_id=$2 AND owner_type='legal_item' AND owner_id=$3 FOR UPDATE"; // binds=3
pub const RD_FILES_LEGAL_LINK_CURRENT: &str = "RD_FILES_LEGAL_LINK_CURRENT";
const SQL_RD_FILES_LEGAL_LINK_CURRENT: &str = "SELECT 1 FROM attachment_links link JOIN attachment_sets owner ON owner.id=link.set_id WHERE link.id=$1 AND link.attachment_id=$2 AND owner.company_id=$3 AND owner.target_type='legal_item' AND owner.target_id=$4"; // binds=4
pub const RD_FILES_LEGAL_SOURCE_SHARED: &str = "RD_FILES_LEGAL_SOURCE_SHARED";
const SQL_RD_FILES_LEGAL_SOURCE_SHARED: &str = "SELECT 1 WHERE EXISTS(SELECT 1 FROM attachment_links link JOIN attachment_sets owner ON owner.id=link.set_id WHERE link.attachment_id=$1 AND link.state IN ('draft','bound') AND (owner.target_type<>'legal_item' OR owner.target_id<>$2 OR owner.company_id<>$3)) OR EXISTS(SELECT 1 FROM (SELECT \"object_key\",\"item_id\",\"source_type\",\"source_id\",\"checksum\",\"created_by\",\"created_at\" FROM legal_file_preservations) preservation WHERE preservation.source_type='attachment' AND preservation.source_id=$4 AND preservation.item_id<>$5) OR EXISTS(SELECT 1 FROM (SELECT \"id\",\"item_id\",\"version\",\"name\",\"media_type\",\"checksum\",\"bytes\",\"body\",\"object_key\",\"locked\",\"created_by\",\"created_at\",\"attachment_link_id\",\"attachment_source_id\" FROM legal_documents) document WHERE document.attachment_source_id=$6 AND document.item_id<>$7) OR EXISTS(SELECT 1 FROM attachment_publications publication JOIN attachment_links link ON link.id=publication.source_link_id WHERE link.attachment_id=$8 AND publication.state='approved')"; // binds=8
pub const RD_FILES_LEGAL_SOURCE_SHARED_OWNED: &str = "RD_FILES_LEGAL_SOURCE_SHARED_OWNED";
const SQL_RD_FILES_LEGAL_SOURCE_SHARED_OWNED: &str = "SELECT 1 WHERE EXISTS(SELECT 1 FROM attachment_links link JOIN attachment_sets owner ON owner.id=link.set_id WHERE link.attachment_id=$1 AND link.state IN ('draft','bound') AND (owner.target_type<>'legal_item' OR owner.target_id<>$2 OR owner.company_id<>$3)) OR EXISTS(SELECT 1 FROM attachment_publications publication JOIN attachment_links link ON link.id=publication.source_link_id WHERE link.attachment_id=$4 AND publication.state='approved')";
pub const RD_FILES_LEGAL_RETAINED_LEDGER: &str = "RD_FILES_LEGAL_RETAINED_LEDGER";
const SQL_RD_FILES_LEGAL_RETAINED_LEDGER: &str = "SELECT id,object_key,bytes,variant FROM attachment_storage_ledger WHERE attachment_id=$1 AND state IN ('stored','destroyed') ORDER BY id"; // binds=1
pub const RD_FILES_LEGAL_OBJECT_SHARED: &str = "RD_FILES_LEGAL_OBJECT_SHARED";
const SQL_RD_FILES_LEGAL_OBJECT_SHARED: &str = "SELECT 1 FROM attachment_storage_ledger WHERE object_key=$1 AND attachment_id<>$2 AND state='stored'"; // binds=2

const SQL_RD_FILES_SOCIAL_PUBLISH_IMAGES: &str = "SELECT a.id FROM attachments a JOIN upload_intents u ON u.id=a.upload_id JOIN (SELECT id,author_id,company_id,published_post_id,edit_post_id,edit_saved_version,cancelled_at,edit_post_version,comment_parent_post_id,published_comment_id FROM social_post_drafts) d ON d.id=a.owner_id WHERE a.id = ANY(ARRAY(SELECT jsonb_array_elements_text($1::jsonb))) AND a.owner_type='social_draft' AND a.owner_id=$2 AND d.company_id=$3 AND a.revoked_at IS NULL AND a.media_type IN ('image/jpeg','image/png','image/webp') AND u.owner_type='social_draft' AND u.owner_id=d.id AND u.status='ready'"; // binds=3
pub const RD_FILES_SOCIAL_IMAGES: &str = "RD_FILES_SOCIAL_IMAGES";
const SQL_RD_FILES_SOCIAL_IMAGES: &str = "SELECT COALESCE(d.published_post_id,d.edit_post_id) AS post_id,a.id,a.original_name,a.media_type FROM attachments a JOIN (SELECT id,author_id,company_id,published_post_id,edit_post_id,edit_saved_version,cancelled_at,edit_post_version,comment_parent_post_id,published_comment_id FROM social_post_drafts) d ON d.id=a.owner_id WHERE a.owner_type='social_draft' AND (d.published_post_id = ANY(ARRAY(SELECT jsonb_array_elements_text($1::jsonb))) OR (d.edit_post_id = ANY(ARRAY(SELECT jsonb_array_elements_text($2::jsonb))) AND d.edit_saved_version IS NOT NULL)) AND a.revoked_at IS NULL ORDER BY a.created_at,a.id"; // binds=2
pub const RD_FILES_SOCIAL_LEGACY_IMAGES: &str = "RD_FILES_SOCIAL_LEGACY_IMAGES";
const SQL_RD_FILES_SOCIAL_LEGACY_IMAGES: &str = "SELECT a.id FROM attachments a JOIN (SELECT id,author_id,company_id,published_post_id,edit_post_id,edit_saved_version,cancelled_at,edit_post_version,comment_parent_post_id,published_comment_id FROM social_post_drafts) d ON d.id=a.owner_id WHERE d.published_post_id=$1 AND d.company_id=$2 AND a.owner_type='social_draft' AND a.revoked_at IS NULL"; // binds=2
pub const RD_FILES_SOCIAL_RETAINED_IMAGES: &str = "RD_FILES_SOCIAL_RETAINED_IMAGES";
const SQL_RD_FILES_SOCIAL_RETAINED_IMAGES: &str = "SELECT a.id FROM attachments a JOIN (SELECT id,author_id,company_id,published_post_id,edit_post_id,edit_saved_version,cancelled_at,edit_post_version,comment_parent_post_id,published_comment_id FROM social_post_drafts) d ON d.id=a.owner_id WHERE a.id = ANY(ARRAY(SELECT jsonb_array_elements_text($1::jsonb))) AND a.owner_type='social_draft' AND (d.published_post_id=$2 OR (d.edit_post_id=$3 AND d.edit_saved_version IS NOT NULL)) AND d.company_id=$4 AND a.revoked_at IS NULL AND a.media_type IN ('image/jpeg','image/png','image/webp')"; // binds=4
pub const RD_FILES_SOCIAL_UPLOADED_IMAGES: &str = "RD_FILES_SOCIAL_UPLOADED_IMAGES";
const SQL_RD_FILES_SOCIAL_UPLOADED_IMAGES: &str = "SELECT a.id FROM attachments a JOIN upload_intents u ON u.id=a.upload_id JOIN (SELECT id,author_id,company_id,published_post_id,edit_post_id,edit_saved_version,cancelled_at,edit_post_version,comment_parent_post_id,published_comment_id FROM social_post_drafts) d ON d.id=a.owner_id WHERE a.id = ANY(ARRAY(SELECT jsonb_array_elements_text($1::jsonb))) AND a.owner_type='social_draft' AND a.owner_id=$2 AND d.author_id=$3 AND d.company_id=$4 AND d.edit_post_id=$5 AND d.edit_post_version=$6 AND d.edit_saved_version IS NULL AND d.cancelled_at IS NULL AND a.revoked_at IS NULL AND a.media_type IN ('image/jpeg','image/png','image/webp') AND u.owner_type='social_draft' AND u.owner_id=d.id AND u.status='ready'"; // binds=6
pub const RD_FILES_SOCIAL_COMMENT_IMAGES: &str = "RD_FILES_SOCIAL_COMMENT_IMAGES";
const SQL_RD_FILES_SOCIAL_COMMENT_IMAGES: &str = "SELECT a.id FROM attachments a JOIN upload_intents u ON u.id=a.upload_id JOIN (SELECT id,author_id,company_id,published_post_id,edit_post_id,edit_saved_version,cancelled_at,edit_post_version,comment_parent_post_id,published_comment_id FROM social_post_drafts) d ON d.id=a.owner_id WHERE a.id = ANY(ARRAY(SELECT jsonb_array_elements_text($1::jsonb))) AND a.owner_type='social_draft' AND a.owner_id=$2 AND d.company_id=$3 AND a.revoked_at IS NULL AND u.status='ready' AND a.media_type IN ('image/jpeg','image/png','image/webp')"; // binds=3

const SQL_RD_FILES_MIG_LEGACY_SOURCES: &str = "SELECT id,upload_id,owner_type,owner_id,purpose,object_key,original_name,media_type,bytes,checksum_sha256,created_by,created_at FROM attachments WHERE company_id IS NULL AND legacy_sanitized_only=false ORDER BY created_at,id"; // binds=0
pub const RD_FILES_RECONCILE_SOURCES: &str = "RD_FILES_RECONCILE_SOURCES";
const SQL_RD_FILES_RECONCILE_SOURCES: &str = "SELECT id,object_key,preview_object_key,preview_bytes,preview_checksum_sha256,bytes,checksum_sha256,source_state,company_id,legacy_sanitized_only,owner_type,owner_id,purpose,media_type FROM attachments ORDER BY id"; // binds=0
pub const RD_FILES_RECONCILE_SCANS: &str = "RD_FILES_RECONCILE_SCANS";
const SQL_RD_FILES_RECONCILE_SCANS: &str = "SELECT DISTINCT ON (attachment_id) attachment_id,attempt,state,result_code,error_code FROM attachment_scan_attempts ORDER BY attachment_id,attempt DESC"; // binds=0
pub const RD_FILES_RECONCILE_LINKS: &str = "RD_FILES_RECONCILE_LINKS";
const SQL_RD_FILES_RECONCILE_LINKS: &str = "SELECT link.id FROM attachment_links link JOIN attachment_sets set_row ON set_row.id=link.set_id LEFT JOIN attachments source ON source.id=link.attachment_id LEFT JOIN upload_intents intent ON intent.id=link.upload_intent_id WHERE (link.attachment_id IS NOT NULL AND (source.id IS NULL OR source.company_id IS DISTINCT FROM set_row.company_id)) OR (link.upload_intent_id IS NOT NULL AND (intent.id IS NULL OR intent.company_id IS DISTINCT FROM set_row.company_id)) ORDER BY link.id"; // binds=0
pub const RD_FILES_RECONCILE_INTENTS: &str = "RD_FILES_RECONCILE_INTENTS";
const SQL_RD_FILES_RECONCILE_INTENTS: &str = "SELECT intent.id FROM upload_intents intent LEFT JOIN attachment_sets set_row ON set_row.id=intent.attachment_set_id LEFT JOIN attachment_links link ON link.id=intent.attachment_link_id WHERE intent.attachment_set_id IS NOT NULL AND (set_row.id IS NULL OR intent.company_id IS DISTINCT FROM set_row.company_id OR intent.attachment_link_id IS NULL OR link.id IS NULL OR link.set_id IS DISTINCT FROM set_row.id) ORDER BY intent.id"; // binds=0
pub const RD_FILES_RECONCILE_LEDGER: &str = "RD_FILES_RECONCILE_LEDGER";
const SQL_RD_FILES_RECONCILE_LEDGER: &str = "SELECT ledger.id FROM attachment_storage_ledger ledger LEFT JOIN attachments source ON source.id=ledger.attachment_id WHERE source.id IS NULL OR (source.company_id IS NOT NULL AND ledger.company_id IS DISTINCT FROM source.company_id) ORDER BY ledger.id"; // binds=0
pub const RD_FILES_RECONCILE_DERIVATIVES: &str = "RD_FILES_RECONCILE_DERIVATIVES";
const SQL_RD_FILES_RECONCILE_DERIVATIVES: &str = "SELECT derivative.id FROM attachment_derivatives derivative LEFT JOIN attachments source ON source.id=derivative.attachment_id WHERE source.id IS NULL OR (source.company_id IS NOT NULL AND derivative.company_id IS DISTINCT FROM source.company_id) ORDER BY derivative.id"; // binds=0
pub const RD_FILES_RECONCILE_PUBLICATIONS: &str = "RD_FILES_RECONCILE_PUBLICATIONS";
const SQL_RD_FILES_RECONCILE_PUBLICATIONS: &str = "SELECT publication.id FROM attachment_publications publication LEFT JOIN attachment_links link ON link.id=publication.source_link_id LEFT JOIN attachment_sets set_row ON set_row.id=link.set_id WHERE set_row.id IS NULL OR publication.company_id IS DISTINCT FROM set_row.company_id ORDER BY publication.id"; // binds=0
pub const RD_FILES_RECONCILE_STORED_LEDGER: &str = "RD_FILES_RECONCILE_STORED_LEDGER";
const SQL_RD_FILES_RECONCILE_STORED_LEDGER: &str = "SELECT 1 FROM attachment_storage_ledger WHERE company_id=$1 AND attachment_id=$2 AND variant=$3 AND object_key=$4 AND bytes=$5 AND state='stored'"; // binds=5
pub const RD_FILES_ORPHAN_PRESENT: &str = "RD_FILES_ORPHAN_PRESENT";
const SQL_RD_FILES_ORPHAN_PRESENT: &str =
    "SELECT to_regclass('attachment_orphan_preservations')::text present"; // binds=0
pub const RD_FILES_ORPHAN_PRESERVED: &str = "RD_FILES_ORPHAN_PRESERVED";
const SQL_RD_FILES_ORPHAN_PRESERVED: &str = "SELECT p.* FROM attachment_orphan_preservations p WHERE EXISTS(SELECT 1 FROM attachment_orphan_preservation_events e WHERE e.preservation_id=p.id AND e.event_kind='preserved') AND NOT EXISTS(SELECT 1 FROM attachment_orphan_preservation_events e WHERE e.preservation_id=p.id AND e.event_kind='restored')"; // binds=0
pub const RD_FILES_RECONCILE_PUBLICATION_ROWS: &str = "RD_FILES_RECONCILE_PUBLICATION_ROWS";
const SQL_RD_FILES_RECONCILE_PUBLICATION_ROWS: &str = "SELECT publication.id,publication.company_id,publication.derivative_object_key,publication.derivative_bytes,publication.derivative_checksum_sha256,link.attachment_id FROM attachment_publications publication LEFT JOIN attachment_links link ON link.id=publication.source_link_id"; // binds=0
pub const RD_FILES_RECONCILE_DERIVATIVE_ROWS: &str = "RD_FILES_RECONCILE_DERIVATIVE_ROWS";
const SQL_RD_FILES_RECONCILE_DERIVATIVE_ROWS: &str = "SELECT derivative.id,derivative.attachment_id,derivative.company_id,derivative.object_key,derivative.bytes,derivative.checksum_sha256 FROM attachment_derivatives derivative JOIN attachments source ON source.id=derivative.attachment_id WHERE source.source_state<>'destroyed' ORDER BY derivative.id"; // binds=0
pub const RD_FILES_RECONCILE_UPLOAD_INTENTS: &str = "RD_FILES_RECONCILE_UPLOAD_INTENTS";
const SQL_RD_FILES_RECONCILE_UPLOAD_INTENTS: &str = "SELECT staging_key,quarantine_key,final_key FROM upload_intents WHERE status IN ('pending','uploaded')"; // binds=0
pub const RD_FILES_LEDGER_STORED_BYTES: &str = "RD_FILES_LEDGER_STORED_BYTES";
const SQL_RD_FILES_LEDGER_STORED_BYTES: &str =
    "SELECT COALESCE(sum(bytes),0)::bigint FROM attachment_storage_ledger WHERE state='stored'"; // binds=0
pub const RD_FILES_LEDGER_DUPLICATE_KEYS: &str = "RD_FILES_LEDGER_DUPLICATE_KEYS";
const SQL_RD_FILES_LEDGER_DUPLICATE_KEYS: &str = "SELECT count(*) AS count FROM (SELECT object_key FROM attachment_storage_ledger WHERE state='stored' GROUP BY object_key HAVING count(*)>1) duplicates"; // binds=0

const SQL_RD_FILES_SETS_BOUND: &str = "SELECT * FROM attachment_sets WHERE company_id=$1 AND target_type=$2 AND target_id=$3 AND state='bound' AND ($4::text IS NULL OR purpose_key=$4) AND ($5::text IS NULL OR component_kind=$5) AND ($6::int IS NULL OR expected_target_version=$6) ORDER BY created_at DESC,id DESC"; // binds=6
pub const RD_FILES_SETS_OPEN: &str = "RD_FILES_SETS_OPEN";
const SQL_RD_FILES_SETS_OPEN: &str = "SELECT * FROM attachment_sets WHERE company_id=$1 AND target_type=$2 AND target_id=$3 AND state IN ('draft','bound') AND ($4::text IS NULL OR purpose_key=$4) AND ($5::text IS NULL OR component_kind=$5) AND ($6::int IS NULL OR expected_target_version=$6) ORDER BY created_at DESC,id DESC"; // binds=6
pub const RD_FILES_SETS_OWN: &str = "RD_FILES_SETS_OWN";
const SQL_RD_FILES_SETS_OWN: &str = "SELECT * FROM attachment_sets WHERE company_id=$1 AND target_type=$2 AND target_id=$3 AND (state='bound' OR (state='draft' AND created_by=$4)) AND ($5::text IS NULL OR purpose_key=$5) AND ($6::text IS NULL OR component_kind=$6) AND ($7::int IS NULL OR expected_target_version=$7) ORDER BY created_at DESC,id DESC"; // binds=7

const SQL_RD_FILES_SOURCE_STATE: &str = "SELECT source_state FROM attachments WHERE id=$1"; // binds=1
pub const RD_FILES_SOURCE_STATE_HOLD: &str = "RD_FILES_SOURCE_STATE_HOLD";
const SQL_RD_FILES_SOURCE_STATE_HOLD: &str =
    "SELECT source_state,legal_hold FROM attachments WHERE id=$1"; // binds=1
pub const RD_FILES_LINK_RETENTION: &str = "RD_FILES_LINK_RETENTION";
const SQL_RD_FILES_LINK_RETENTION: &str = "SELECT count(*) FILTER(WHERE l.state IN ('draft','bound')) active_links, count(*) FILTER(WHERE l.state IN ('expired','withdrawn') AND l.expires_at<=$1) closed_due_links, count(*) FILTER(WHERE s.retention_policy_key IS NOT NULL AND (s.destruction_mode IS DISTINCT FROM 'automatic' OR s.retain_until IS NULL)) review_obligations, max(s.retain_until) FILTER(WHERE s.retention_policy_key IS NOT NULL) retain_until FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.attachment_id=$2"; // binds=2
pub const RD_FILES_DRAFT_SET_TARGETS: &str = "RD_FILES_DRAFT_SET_TARGETS";
const SQL_RD_FILES_DRAFT_SET_TARGETS: &str = "SELECT DISTINCT set_row.company_id,set_row.target_id FROM attachment_sets set_row WHERE set_row.target_type='leave_request' AND set_row.state='draft' AND (EXISTS(SELECT 1 FROM attachment_links link WHERE link.set_id=set_row.id AND link.state='draft' AND link.expires_at<=$1) OR (NOT EXISTS(SELECT 1 FROM attachment_links link WHERE link.set_id=set_row.id) AND set_row.created_at<=$2)) ORDER BY set_row.company_id,set_row.target_id"; // binds=2
pub const RD_FILES_LEGAL_ADVISORY: &str = "RD_FILES_LEGAL_ADVISORY";
const SQL_RD_FILES_LEGAL_ADVISORY: &str =
    "SELECT pg_advisory_xact_lock(hashtextextended('legal-files',0))"; // binds=0
pub const RD_FILES_ATTACHMENT_AVAILABLE_LOCK: &str = "RD_FILES_ATTACHMENT_AVAILABLE_LOCK";
const SQL_RD_FILES_ATTACHMENT_AVAILABLE_LOCK: &str =
    "SELECT id FROM attachments WHERE id=$1 AND source_state='available' FOR UPDATE"; // binds=1
pub const RD_FILES_ATTACHMENT_OBJECT_KEYS: &str = "RD_FILES_ATTACHMENT_OBJECT_KEYS";
const SQL_RD_FILES_ATTACHMENT_OBJECT_KEYS: &str = "SELECT a.id,a.company_id,a.object_key,a.preview_object_key FROM attachments a WHERE a.source_state='destroyed' AND a.legal_hold=0 AND NOT erpx_files_field_attachment_owned(a.id) AND NOT EXISTS(SELECT 1 FROM attachment_events e WHERE e.attachment_id=a.id AND e.action='source.bytes_deleted') ORDER BY a.destroyed_at,a.id LIMIT 100"; // binds=0
pub const RD_FILES_ATTACHMENT_LOCK: &str = "RD_FILES_ATTACHMENT_LOCK";
const SQL_RD_FILES_ATTACHMENT_LOCK: &str = "SELECT company_id,object_key,preview_object_key,source_state,legal_hold FROM attachments WHERE id=$1 FOR UPDATE"; // binds=1
pub const RD_FILES_SOURCE_BYTES_DELETED: &str = "RD_FILES_SOURCE_BYTES_DELETED";
const SQL_RD_FILES_SOURCE_BYTES_DELETED: &str =
    "SELECT 1 FROM attachment_events WHERE attachment_id=$1 AND action='source.bytes_deleted'"; // binds=1
pub const RD_FILES_LEDGER_OBJECT_KEYS: &str = "RD_FILES_LEDGER_OBJECT_KEYS";
const SQL_RD_FILES_LEDGER_OBJECT_KEYS: &str =
    "SELECT object_key FROM attachment_storage_ledger WHERE attachment_id=$1"; // binds=1

const SQL_RD_FILES_DRAFT_SET_COUNT: &str = "SELECT count(DISTINCT candidate.id) AS count FROM attachment_sets candidate WHERE candidate.company_id=$1 AND candidate.id = ANY(ARRAY(SELECT jsonb_array_elements_text($2::jsonb))) AND EXISTS(SELECT 1 FROM attachment_events event WHERE set_id=candidate.id AND event.company_id=candidate.company_id AND event.action='set.created' AND COALESCE((event.details_json::jsonb->>'compatibilityAdapter')::boolean,false)=true)"; // binds=2
pub const RD_FILES_DRAFT_LINK_ROWS: &str = "RD_FILES_DRAFT_LINK_ROWS";
const SQL_RD_FILES_DRAFT_LINK_ROWS: &str = "SELECT l.id link_id,l.attachment_id,a.checksum_sha256,a.media_type,a.bytes,a.source_state FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id WHERE l.set_id=$1 AND s.company_id=$2 AND l.state='draft' ORDER BY l.created_at,l.id"; // binds=2
pub const RD_FILES_BOUND_LINK_SOURCE: &str = "RD_FILES_BOUND_LINK_SOURCE";
const SQL_RD_FILES_BOUND_LINK_SOURCE: &str = "SELECT l.id link_id,l.attachment_id,s.target_type source_target_type,s.target_id source_target_id,s.component_kind,s.purpose_key,s.company_id, a.preview_object_key,a.preview_media_type,a.preview_checksum_sha256,a.preview_bytes,a.source_state FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id WHERE l.id=$1 AND s.company_id=$2 AND l.state='bound'"; // binds=2
pub const RD_FILES_PUBLICATION_NEXT_REVISION: &str = "RD_FILES_PUBLICATION_NEXT_REVISION";
const SQL_RD_FILES_PUBLICATION_NEXT_REVISION: &str = "SELECT COALESCE(max(revision),0)+1 AS next_revision FROM attachment_publications WHERE company_id=$1 AND target_type=$2 AND target_id=$3"; // binds=3
pub const RD_FILES_PUBLICATION_DERIVATIVE_BY_ID: &str = "RD_FILES_PUBLICATION_DERIVATIVE_BY_ID";
const SQL_RD_FILES_PUBLICATION_DERIVATIVE_BY_ID: &str =
    "SELECT * FROM attachment_publications WHERE id=$1"; // binds=1
pub const RD_FILES_PUBLICATION_LIST_APPROVED: &str = "RD_FILES_PUBLICATION_LIST_APPROVED";
const SQL_RD_FILES_PUBLICATION_LIST_APPROVED: &str = "SELECT id,source_link_id,target_type,target_id,derivative_media_type,derivative_checksum_sha256,derivative_bytes,alt_text,ordinal,revision,state,created_by,created_at,approved_by,approved_at,revoked_by,revoked_at,revocation_reason FROM attachment_publications publication WHERE company_id=$1 AND target_type=$2 AND target_id=$3 AND EXISTS(SELECT 1 FROM attachment_links link JOIN attachment_sets set_row ON set_row.id=link.set_id WHERE link.id=publication.source_link_id AND set_row.company_id=publication.company_id) AND state='approved' ORDER BY ordinal,revision,id"; // binds=3
pub const RD_FILES_PUBLICATION_LIST_MANAGE: &str = "RD_FILES_PUBLICATION_LIST_MANAGE";
const SQL_RD_FILES_PUBLICATION_LIST_MANAGE: &str = "SELECT id,source_link_id,target_type,target_id,derivative_media_type,derivative_checksum_sha256,derivative_bytes,alt_text,ordinal,revision,state,created_by,created_at,approved_by,approved_at,revoked_by,revoked_at,revocation_reason FROM attachment_publications publication WHERE company_id=$1 AND target_type=$2 AND target_id=$3 AND EXISTS(SELECT 1 FROM attachment_links link JOIN attachment_sets set_row ON set_row.id=link.set_id WHERE link.id=publication.source_link_id AND set_row.company_id=publication.company_id) ORDER BY ordinal,revision,id"; // binds=3
pub const RD_FILES_PUBLICATION_REVOCATION_EVENT: &str = "RD_FILES_PUBLICATION_REVOCATION_EVENT";
const SQL_RD_FILES_PUBLICATION_REVOCATION_EVENT: &str = "SELECT event.id FROM attachment_events event JOIN attachment_publications publication ON publication.id=$1 AND publication.company_id=event.company_id AND publication.source_link_id=event.link_id AND publication.state='revoked' AND publication.revoked_by=event.actor_id AND publication.revocation_reason=$2 WHERE event.id=$3 AND event.company_id=$4 AND event.actor_id=$5 AND event.action='publication.revoked' AND event.details_json::jsonb->>'publicationId'=publication.id AND event.details_json::jsonb->>'reason'=publication.revocation_reason"; // binds=5
pub const RD_FILES_PUBLICATION_SETTINGS: &str = "RD_FILES_PUBLICATION_SETTINGS";
const SQL_RD_FILES_PUBLICATION_SETTINGS: &str = "SELECT p.*,s.component_kind,s.purpose_key,s.target_type source_target_type,s.target_id source_target_id FROM attachment_publications p JOIN attachment_links l ON l.id=p.source_link_id JOIN attachment_sets s ON s.id=l.set_id AND s.company_id=p.company_id WHERE p.id=$1 AND p.company_id=$2"; // binds=2
pub const RD_FILES_PUBLICATION_REORDER_EVENT: &str = "RD_FILES_PUBLICATION_REORDER_EVENT";
const SQL_RD_FILES_PUBLICATION_REORDER_EVENT: &str = "SELECT details_json FROM attachment_events WHERE id=$1 AND company_id=$2 AND actor_id=$3 AND action='publication.reordered'"; // binds=3
pub const RD_FILES_PUBLICATION_ORDER_VERSION_FOR_UPDATE: &str =
    "RD_FILES_PUBLICATION_ORDER_VERSION_FOR_UPDATE";
const SQL_RD_FILES_PUBLICATION_ORDER_VERSION_FOR_UPDATE: &str = "SELECT version FROM attachment_publication_orders WHERE company_id=$1 AND target_type=$2 AND target_id=$3 FOR UPDATE"; // binds=3
pub const RD_FILES_PUBLICATION_IDS: &str = "RD_FILES_PUBLICATION_IDS";
const SQL_RD_FILES_PUBLICATION_IDS: &str = "SELECT id FROM attachment_publications WHERE company_id=$1 AND target_type=$2 AND target_id=$3 AND state<>'revoked' ORDER BY id"; // binds=3
pub const RD_FILES_PUBLICATION_DETAIL: &str = "RD_FILES_PUBLICATION_DETAIL";
const SQL_RD_FILES_PUBLICATION_DETAIL: &str = "SELECT p.*,s.target_type source_target_type,s.target_id source_target_id,s.component_kind,s.purpose_key FROM attachment_publications p JOIN attachment_links l ON l.id=p.source_link_id JOIN attachment_sets s ON s.id=l.set_id AND s.company_id=p.company_id WHERE p.id=$1 AND p.company_id=$2"; // binds=2
pub const RD_FILES_PUBLICATION_STATE_LOCK: &str = "RD_FILES_PUBLICATION_STATE_LOCK";
const SQL_RD_FILES_PUBLICATION_STATE_LOCK: &str =
    "SELECT state FROM attachment_publications WHERE id=$1 AND company_id=$2 FOR UPDATE"; // binds=2
pub const RD_FILES_PUBLICATION_APPROVED_DERIVATIVE: &str =
    "RD_FILES_PUBLICATION_APPROVED_DERIVATIVE";
const SQL_RD_FILES_PUBLICATION_APPROVED_DERIVATIVE: &str = "SELECT derivative_object_key,derivative_media_type,derivative_checksum_sha256,alt_text,revision FROM attachment_publications WHERE id=$1 AND state='approved'"; // binds=1
pub const RD_FILES_ATTACHMENT_STAR: &str = "RD_FILES_ATTACHMENT_STAR";
const SQL_RD_FILES_ATTACHMENT_STAR: &str = "SELECT * FROM attachments WHERE id=$1"; // binds=1

const SQL_RD_FILES_SET_ALIAS: &str = "SELECT source.* FROM attachment_events receipt JOIN attachment_sets source ON source.id=receipt.set_id AND source.company_id=receipt.company_id AND source.created_by=receipt.actor_id WHERE receipt.id=$1 AND receipt.company_id=$2 AND receipt.actor_id=$3 AND receipt.action='set.reused' AND receipt.details_json::jsonb->>'requestedSetId'=$4"; // binds=4
pub const RD_FILES_SET_LINK_ROWS: &str = "RD_FILES_SET_LINK_ROWS";
const SQL_RD_FILES_SET_LINK_ROWS: &str = "SELECT l.*,a.original_name,a.media_type,a.bytes,a.source_state,a.preview_object_key, u.original_name AS intent_original_name,u.media_type AS intent_media_type,u.declared_bytes FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id LEFT JOIN upload_intents u ON u.id=l.upload_intent_id AND u.company_id=s.company_id WHERE l.set_id=$1 AND s.company_id=$2 AND (l.attachment_id IS NULL OR a.id IS NOT NULL) AND (l.upload_intent_id IS NULL OR u.id IS NOT NULL) ORDER BY l.created_at,l.id"; // binds=2
pub const RD_FILES_COMPAT_SET_CREATED: &str = "RD_FILES_COMPAT_SET_CREATED";
const SQL_RD_FILES_COMPAT_SET_CREATED: &str = "SELECT 1 FROM attachment_events WHERE set_id=$1 AND company_id=$2 AND action='set.created' AND COALESCE((details_json::jsonb->>'compatibilityAdapter')::boolean,false)=true LIMIT 1"; // binds=2
pub const RD_FILES_DRAFT_SET: &str = "RD_FILES_DRAFT_SET";
const SQL_RD_FILES_DRAFT_SET: &str = "SELECT candidate.* FROM attachment_sets candidate WHERE candidate.company_id=$1 AND candidate.target_type=$2 AND candidate.target_id=$3 AND candidate.component_kind=$4 AND COALESCE(candidate.component_ref,'')=COALESCE($5,'') AND candidate.purpose_key=$6 AND candidate.expected_target_version=$7 AND candidate.created_by=$8 AND candidate.state='draft' AND EXISTS(SELECT 1 FROM attachment_events event WHERE set_id=candidate.id AND event.company_id=candidate.company_id AND event.action='set.created' AND COALESCE((event.details_json::jsonb->>'compatibilityAdapter')::boolean,false)=$9)"; // binds=9
pub const RD_FILES_SUPERSEDES_LINK: &str = "RD_FILES_SUPERSEDES_LINK";
const SQL_RD_FILES_SUPERSEDES_LINK: &str = "SELECT l.id FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.id=$1 AND l.state='bound' AND s.company_id=$2 AND s.target_type=$3 AND s.target_id=$4 AND s.purpose_key=$5"; // binds=5
pub const RD_FILES_UPLOAD_INTENT_LINK: &str = "RD_FILES_UPLOAD_INTENT_LINK";
const SQL_RD_FILES_UPLOAD_INTENT_LINK: &str = "SELECT u.attachment_set_id,u.attachment_link_id,u.original_name,u.media_type,u.declared_bytes,u.expires_at, l.caption,l.supersedes_link_id FROM upload_intents u JOIN attachment_links l ON l.id=u.attachment_link_id WHERE u.id=$1 AND u.company_id=$2 AND u.created_by=$3"; // binds=3
pub const RD_FILES_UPLOAD_INTENT_READY: &str = "RD_FILES_UPLOAD_INTENT_READY";
const SQL_RD_FILES_UPLOAD_INTENT_READY: &str = "SELECT * FROM upload_intents WHERE id=$1 AND attachment_set_id IS NOT NULL AND created_by=$2 AND company_id=$3 AND (status IN ('uploaded','ready') OR (status='pending' AND expires_at>$4))"; // binds=4
pub const RD_FILES_UPLOAD_INTENT_FOR_SET_LOCK: &str = "RD_FILES_UPLOAD_INTENT_FOR_SET_LOCK";
const SQL_RD_FILES_UPLOAD_INTENT_FOR_SET_LOCK: &str = "SELECT * FROM upload_intents WHERE id=$1 AND attachment_set_id IS NOT NULL AND created_by=$2 AND company_id=$3 FOR UPDATE"; // binds=3
pub const RD_FILES_LINK_ATTACHMENT_ID: &str = "RD_FILES_LINK_ATTACHMENT_ID";
const SQL_RD_FILES_LINK_ATTACHMENT_ID: &str = "SELECT l.attachment_id FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.id=$1 AND l.set_id=$2 AND s.company_id=$3"; // binds=3
pub const RD_FILES_LINK_STATE_LOCK: &str = "RD_FILES_LINK_STATE_LOCK";
const SQL_RD_FILES_LINK_STATE_LOCK: &str = "SELECT l.state,l.set_id FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.id=$1 AND l.set_id=$2 AND s.company_id=$3 FOR UPDATE"; // binds=3
pub const RD_FILES_LINK_PROJECTION: &str = "RD_FILES_LINK_PROJECTION";
const SQL_RD_FILES_LINK_PROJECTION: &str = "SELECT l.*,s.target_type,s.target_id,s.component_kind,s.purpose_key,s.expected_target_version, a.source_state,a.id attachment_id,a.preview_object_key FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id WHERE l.id=$1 AND s.company_id=$2 AND (l.attachment_id IS NULL OR a.id IS NOT NULL)"; // binds=2
pub const RD_FILES_LINK_SOURCE: &str = "RD_FILES_LINK_SOURCE";
const SQL_RD_FILES_LINK_SOURCE: &str = "SELECT l.state link_state,l.created_by link_creator,s.target_type,s.target_id,s.component_kind,s.purpose_key, a.id attachment_id,a.object_key,a.preview_object_key,a.preview_media_type,a.original_name,a.media_type,a.source_state FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id WHERE l.id=$1 AND s.company_id=$2"; // binds=2
pub const RD_FILES_SANITIZATION_EVENT: &str = "RD_FILES_SANITIZATION_EVENT";
const SQL_RD_FILES_SANITIZATION_EVENT: &str = "SELECT set_id,details_json FROM attachment_events WHERE id=$1 AND company_id=$2 AND actor_id=$3 AND action='sanitization.attested'"; // binds=3
pub const RD_FILES_DRAFT_LINKS: &str = "RD_FILES_DRAFT_LINKS";
const SQL_RD_FILES_DRAFT_LINKS: &str = "SELECT l.id,a.id source_id,a.original_name,a.checksum_sha256,a.media_type,a.bytes,a.source_state,l.caption FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id WHERE l.set_id=$1 AND s.company_id=$2 AND l.state='draft' ORDER BY l.created_at,l.id"; // binds=2
pub const RD_FILES_LINK_SOURCE_STATE: &str = "RD_FILES_LINK_SOURCE_STATE";
const SQL_RD_FILES_LINK_SOURCE_STATE: &str = "SELECT l.*,s.company_id,s.target_type,s.target_id,s.component_kind,s.purpose_key,s.classification,s.audience_json,a.source_state,a.media_type,a.bytes FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id JOIN attachments a ON a.id=l.attachment_id WHERE l.id=$1 AND s.company_id=$2 AND a.company_id=s.company_id"; // binds=2
pub const RD_FILES_LINK_CAPTION: &str = "RD_FILES_LINK_CAPTION";
const SQL_RD_FILES_LINK_CAPTION: &str = "SELECT l.set_id,l.attachment_id,l.caption FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.id=$1 AND s.company_id=$2"; // binds=2
pub const RD_FILES_LINK_BY_ATTACHMENT: &str = "RD_FILES_LINK_BY_ATTACHMENT";
const SQL_RD_FILES_LINK_BY_ATTACHMENT: &str = "SELECT l.id FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.set_id=$1 AND l.attachment_id=$2 AND s.company_id=$3 AND l.state IN ('draft','bound')"; // binds=3

const SQL_RD_FILES_ADVISORY: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1,0))"; // binds=1
pub const RD_FILES_ASSERT_LEGACY_WRITER: &str = "RD_FILES_ASSERT_LEGACY_WRITER";
const SQL_RD_FILES_ASSERT_LEGACY_WRITER: &str = "SELECT erpx_files_assert_legacy_writer($1,$2)"; // binds=2
pub const RD_FILES_ASSERT_LEGACY_SCAN: &str = "RD_FILES_ASSERT_LEGACY_SCAN";
const SQL_RD_FILES_ASSERT_LEGACY_SCAN: &str = "SELECT erpx_files_assert_legacy_scan($1,$2,$3)"; // binds=3
pub const RD_FILES_SET_LOCK: &str = "RD_FILES_SET_LOCK";
const SQL_RD_FILES_SET_LOCK: &str =
    "SELECT state FROM attachment_sets WHERE id=$1 AND company_id=$2 FOR UPDATE"; // binds=2
pub const RD_FILES_SET_BY_ID_FOR_UPDATE: &str = "RD_FILES_SET_BY_ID_FOR_UPDATE";
const SQL_RD_FILES_SET_BY_ID_FOR_UPDATE: &str =
    "SELECT * FROM attachment_sets WHERE id=$1 AND company_id=$2 FOR UPDATE"; // binds=2
pub const RD_FILES_SANITIZATION_ATTESTED: &str = "RD_FILES_SANITIZATION_ATTESTED";
const SQL_RD_FILES_SANITIZATION_ATTESTED: &str = "SELECT 1 FROM attachment_events attested WHERE attested.set_id=$1 AND attested.company_id=$2 AND attested.action='sanitization.attested' AND attested.created_at>=COALESCE((SELECT max(changed.created_at) FROM attachment_events changed WHERE changed.set_id=attested.set_id AND changed.action IN ('file.reserved','link.reused','link.withdrawn')),0) ORDER BY attested.created_at DESC LIMIT 1"; // binds=2
pub const RD_FILES_PUBLICATION_BY_ID: &str = "RD_FILES_PUBLICATION_BY_ID";
const SQL_RD_FILES_PUBLICATION_BY_ID: &str =
    "SELECT * FROM attachment_publications WHERE id=$1 AND company_id=$2"; // binds=2
pub const RD_FILES_PUBLICATION_BY_ID_FOR_UPDATE: &str = "RD_FILES_PUBLICATION_BY_ID_FOR_UPDATE";
const SQL_RD_FILES_PUBLICATION_BY_ID_FOR_UPDATE: &str =
    "SELECT * FROM attachment_publications WHERE id=$1 AND company_id=$2 FOR UPDATE"; // binds=2
pub const RD_FILES_ATTACHMENT_CHECKSUM: &str = "RD_FILES_ATTACHMENT_CHECKSUM";
const SQL_RD_FILES_ATTACHMENT_CHECKSUM: &str =
    "SELECT checksum_sha256,source_state FROM attachments WHERE id=$1 AND company_id=$2"; // binds=2
pub const RD_FILES_DRAFT_LINK_COUNT: &str = "RD_FILES_DRAFT_LINK_COUNT";
const SQL_RD_FILES_DRAFT_LINK_COUNT: &str = "SELECT count(*) AS count FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id WHERE l.set_id=$1 AND s.company_id=$2 AND l.state IN ('draft','bound')"; // binds=2

const SQL_RD_FILES_PUBLICATION_ORDER_VERSION: &str = "SELECT version FROM attachment_publication_orders WHERE company_id=$1 AND target_type=$2 AND target_id=$3"; // binds=3

const SQL_RD_FILES_PENDING_STORAGE: &str = "SELECT COALESCE(sum(declared_bytes),0)::bigint FROM upload_intents WHERE company_id=$1 AND status='pending' AND expires_at>$2"; // binds=2

const SQL_RD_RECORDS_EVIDENCE_SETS: &str = "SELECT target_type FROM attachment_sets WHERE company_id=$1 AND id = ANY(ARRAY(SELECT jsonb_array_elements_text($2::jsonb)))"; // binds=2

/// Owner-owned read: the Legal law-corpus clean-source link fact. Native
/// successor of the retired TypeScript `legalCorpusSourceFacts.cleanSourceLink`
/// SELECT. It carries no write ledger: the caller's unit already holds the
/// read scope. The statement is byte-identical to the retired SQL with three
/// static binds; a null link id is bound as SQL NULL and finds no row, as the
/// retired prepared statement did.
pub const RD_LEGAL_CORPUS_SOURCE_LINK: &str = "RD_LEGAL_CORPUS_SOURCE_LINK";
const SQL_RD_LEGAL_CORPUS_SOURCE_LINK: &str = "SELECT 1 FROM attachment_links l JOIN attachments f ON f.id=l.attachment_id WHERE l.id=$1 AND l.state='bound' AND f.company_id=$2 AND f.source_state='available' AND f.revoked_at IS NULL AND f.checksum_sha256=$3"; // binds=3

pub struct NativeGuard {
    pub kind: &'static str,
    pub condition: &'static str,
    pub bind_count: usize,
}
pub const FILES_GUARD_SOCIAL_PUBLISH_IMAGE: &str = "files_guard_social_publish_image";
const GUARD_FILES_GUARD_SOCIAL_PUBLISH_IMAGE: NativeGuard = NativeGuard {
    kind: FILES_GUARD_SOCIAL_PUBLISH_IMAGE,
    condition: "EXISTS(SELECT 1 FROM attachments a JOIN upload_intents u ON u.id=a.upload_id JOIN (SELECT id,author_id,company_id,published_post_id,edit_post_id,edit_saved_version,cancelled_at,edit_post_version,comment_parent_post_id,published_comment_id FROM social_post_drafts) d ON d.id=a.owner_id WHERE a.id=? AND a.owner_type='social_draft' AND a.owner_id=? AND d.company_id=? AND a.revoked_at IS NULL AND a.media_type IN ('image/jpeg','image/png','image/webp') AND u.owner_type='social_draft' AND u.owner_id=d.id AND u.status='ready')",
    bind_count: 3,
};
pub const FILES_GUARD_SOCIAL_NO_PENDING_UPLOADS: &str = "files_guard_social_no_pending_uploads";
const GUARD_FILES_GUARD_SOCIAL_NO_PENDING_UPLOADS: NativeGuard = NativeGuard {
    kind: FILES_GUARD_SOCIAL_NO_PENDING_UPLOADS,
    condition: "NOT EXISTS(SELECT 1 FROM upload_intents WHERE owner_type='social_draft' AND owner_id=? AND status IN ('pending','uploaded') AND expires_at>?)",
    bind_count: 2,
};
pub const FILES_GUARD_SOCIAL_RETAINED_IMAGE: &str = "files_guard_social_retained_image";
const GUARD_FILES_GUARD_SOCIAL_RETAINED_IMAGE: NativeGuard = NativeGuard {
    kind: FILES_GUARD_SOCIAL_RETAINED_IMAGE,
    condition: "EXISTS(SELECT 1 FROM attachments a JOIN (SELECT id,author_id,company_id,published_post_id,edit_post_id,edit_saved_version,cancelled_at,edit_post_version,comment_parent_post_id,published_comment_id FROM social_post_drafts) d ON d.id=a.owner_id WHERE a.id=? AND a.owner_type='social_draft' AND (d.published_post_id=? OR (d.edit_post_id=? AND d.edit_saved_version IS NOT NULL)) AND d.company_id=? AND a.revoked_at IS NULL)",
    bind_count: 4,
};
pub const FILES_GUARD_SOCIAL_UPLOADED_IMAGE: &str = "files_guard_social_uploaded_image";
const GUARD_FILES_GUARD_SOCIAL_UPLOADED_IMAGE: NativeGuard = NativeGuard {
    kind: FILES_GUARD_SOCIAL_UPLOADED_IMAGE,
    condition: "EXISTS(SELECT 1 FROM attachments a JOIN upload_intents u ON u.id=a.upload_id JOIN (SELECT id,author_id,company_id,published_post_id,edit_post_id,edit_saved_version,cancelled_at,edit_post_version,comment_parent_post_id,published_comment_id FROM social_post_drafts) d ON d.id=a.owner_id WHERE a.id=? AND a.owner_type='social_draft' AND a.owner_id=? AND d.author_id=? AND d.company_id=? AND d.edit_post_id=? AND d.edit_post_version=? AND d.edit_saved_version IS NULL AND d.cancelled_at IS NULL AND a.revoked_at IS NULL AND u.owner_type='social_draft' AND u.owner_id=d.id AND u.status='ready')",
    bind_count: 6,
};
pub const FILES_GUARD_SOCIAL_COMMENT_IMAGE: &str = "files_guard_social_comment_image";
const GUARD_FILES_GUARD_SOCIAL_COMMENT_IMAGE: NativeGuard = NativeGuard {
    kind: FILES_GUARD_SOCIAL_COMMENT_IMAGE,
    condition: "EXISTS(SELECT 1 FROM attachments a JOIN (SELECT id,author_id,company_id,published_post_id,edit_post_id,edit_saved_version,cancelled_at,edit_post_version,comment_parent_post_id,published_comment_id FROM social_post_drafts) d ON d.id=a.owner_id WHERE a.id=? AND a.owner_type='social_draft' AND a.owner_id=? AND d.company_id=? AND a.revoked_at IS NULL)",
    bind_count: 3,
};
pub const FILES_GUARD_LEAVE_CANONICAL_COUNT: &str = "files_guard_leave_canonical_count";
const GUARD_FILES_GUARD_LEAVE_CANONICAL_COUNT: NativeGuard = NativeGuard {
    kind: FILES_GUARD_LEAVE_CANONICAL_COUNT,
    condition: "(SELECT count(*) FROM attachment_sets set_row JOIN attachment_links link ON link.set_id=set_row.id JOIN attachments source ON source.id=link.attachment_id WHERE set_row.target_type='leave_request' AND set_row.target_id=? AND set_row.company_id=? AND source.company_id=set_row.company_id AND set_row.state IN ('draft','bound') AND link.state IN ('draft','bound') AND source.source_state='available')=?",
    bind_count: 3,
};
pub const FILES_GUARD_LEAVE_CANONICAL_EVIDENCE: &str = "files_guard_leave_canonical_evidence";
const GUARD_FILES_GUARD_LEAVE_CANONICAL_EVIDENCE: NativeGuard = NativeGuard {
    kind: FILES_GUARD_LEAVE_CANONICAL_EVIDENCE,
    condition: "EXISTS(SELECT 1 FROM attachment_sets set_row JOIN attachment_links link ON link.set_id=set_row.id JOIN attachments source ON source.id=link.attachment_id WHERE set_row.target_type='leave_request' AND set_row.target_id=? AND set_row.company_id=? AND source.company_id=set_row.company_id AND set_row.state IN ('draft','bound') AND link.state IN ('draft','bound') AND source.source_state='available' AND link.id=? AND source.id=? AND set_row.purpose_key=? AND source.checksum_sha256=? AND COALESCE(source.detected_media_type,source.media_type)=? AND source.bytes=?)",
    bind_count: 8,
};
pub const FILES_GUARD_LEAVE_LEGACY_COUNT: &str = "files_guard_leave_legacy_count";
const GUARD_FILES_GUARD_LEAVE_LEGACY_COUNT: NativeGuard = NativeGuard {
    kind: FILES_GUARD_LEAVE_LEGACY_COUNT,
    condition: "(SELECT count(*) FROM attachments source WHERE source.owner_type='leave_request' AND source.owner_id=? AND source.company_id=? AND source.revoked_at IS NULL AND source.source_state='available' AND NOT EXISTS(SELECT 1 FROM attachment_links link WHERE link.attachment_id=source.id))=?",
    bind_count: 3,
};
pub const FILES_GUARD_LEAVE_LEGACY_EVIDENCE: &str = "files_guard_leave_legacy_evidence";
const GUARD_FILES_GUARD_LEAVE_LEGACY_EVIDENCE: NativeGuard = NativeGuard {
    kind: FILES_GUARD_LEAVE_LEGACY_EVIDENCE,
    condition: "EXISTS(SELECT 1 FROM attachments source WHERE source.id=? AND source.owner_type='leave_request' AND source.owner_id=? AND source.company_id=? AND source.revoked_at IS NULL AND source.source_state='available' AND CASE WHEN source.purpose IN ('medical_certificate','leave_supporting_photo') THEN source.purpose ELSE 'leave_supporting_photo' END=? AND source.checksum_sha256=? AND COALESCE(source.detected_media_type,source.media_type)=? AND source.bytes=? AND NOT EXISTS(SELECT 1 FROM attachment_links link WHERE link.attachment_id=source.id))",
    bind_count: 7,
};
pub const FILES_GUARD_LEAVE_NO_PENDING: &str = "files_guard_leave_no_pending";
const GUARD_FILES_GUARD_LEAVE_NO_PENDING: NativeGuard = NativeGuard {
    kind: FILES_GUARD_LEAVE_NO_PENDING,
    condition: "NOT EXISTS(SELECT 1 FROM attachment_sets set_row JOIN attachment_links link ON link.set_id=set_row.id LEFT JOIN attachments source ON source.id=link.attachment_id AND source.company_id=set_row.company_id LEFT JOIN upload_intents intent ON intent.id=link.upload_intent_id AND intent.company_id=set_row.company_id WHERE set_row.target_type='leave_request' AND set_row.target_id=? AND set_row.company_id=? AND set_row.state='draft' AND link.state='draft' AND ((link.attachment_id IS NULL AND intent.id IS NOT NULL) OR (source.id IS NOT NULL AND source.source_state<>'available')))",
    bind_count: 2,
};
pub const FILES_GUARD_BINDING_SANITIZATION: &str = "files_guard_binding_sanitization";
const GUARD_FILES_GUARD_BINDING_SANITIZATION: NativeGuard = NativeGuard {
    kind: FILES_GUARD_BINDING_SANITIZATION,
    condition: "EXISTS(SELECT 1 FROM attachment_events attested WHERE attested.set_id=? AND attested.company_id=? AND attested.action='sanitization.attested' AND attested.created_at>=COALESCE((SELECT max(changed.created_at) FROM attachment_events changed WHERE changed.set_id=attested.set_id AND changed.action IN ('file.reserved','link.reused','link.withdrawn')),0) ORDER BY attested.created_at DESC LIMIT 1)",
    bind_count: 2,
};
pub const FILES_GUARD_BINDING_SET_VERSION: &str = "files_guard_binding_set_version";
const GUARD_FILES_GUARD_BINDING_SET_VERSION: NativeGuard = NativeGuard {
    kind: FILES_GUARD_BINDING_SET_VERSION,
    condition: "EXISTS(SELECT 1 FROM attachment_sets WHERE id=? AND company_id=? AND target_type=? AND target_id=? AND state='draft' AND expected_target_version=? AND policy_version=? AND purpose_key=? AND component_kind=? AND component_ref IS NOT DISTINCT FROM ?)",
    bind_count: 9,
};
pub const FILES_GUARD_BINDING_SET_VERSION_LE: &str = "files_guard_binding_set_version_le";
const GUARD_FILES_GUARD_BINDING_SET_VERSION_LE: NativeGuard = NativeGuard {
    kind: FILES_GUARD_BINDING_SET_VERSION_LE,
    condition: "EXISTS(SELECT 1 FROM attachment_sets WHERE id=? AND company_id=? AND target_type=? AND target_id=? AND state='draft' AND expected_target_version<=? AND policy_version=? AND purpose_key=? AND component_kind=? AND component_ref IS NOT DISTINCT FROM ?)",
    bind_count: 9,
};
pub const FILES_GUARD_BINDING_LINK_ATTACHMENT: &str = "files_guard_binding_link_attachment";
const GUARD_FILES_GUARD_BINDING_LINK_ATTACHMENT: NativeGuard = NativeGuard {
    kind: FILES_GUARD_BINDING_LINK_ATTACHMENT,
    condition: "EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id WHERE l.id=? AND l.set_id=? AND s.company_id=? AND l.state='draft' AND a.source_state='available' AND a.checksum_sha256=?)",
    bind_count: 4,
};
pub const FILES_GUARD_DOCUMENT_PAGE_COUNT: &str = "files_guard_document_page_count";
const GUARD_FILES_GUARD_DOCUMENT_PAGE_COUNT: NativeGuard = NativeGuard {
    kind: FILES_GUARD_DOCUMENT_PAGE_COUNT,
    condition: "NOT EXISTS(SELECT 1 FROM attachment_documents WHERE attachment_id=? AND company_id=? AND (original_checksum!=? OR page_count!=?))",
    bind_count: 4,
};
pub const FILES_GUARD_DOCUMENT_STORAGE: &str = "files_guard_document_storage";
const GUARD_FILES_GUARD_DOCUMENT_STORAGE: NativeGuard = NativeGuard {
    kind: FILES_GUARD_DOCUMENT_STORAGE,
    condition: "COALESCE((SELECT COALESCE(sum(bytes),0) FROM attachment_storage_ledger WHERE company_id=? AND state IN ('reserved','stored')),0)+COALESCE((SELECT SUM(declared_bytes) FROM upload_intents WHERE company_id=? AND status='pending' AND expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint),0)+?<=COALESCE((SELECT storage_bytes FROM beta_policy WHERE company_id=?),9007199254740991)",
    bind_count: 4,
};
pub const FILES_GUARD_MARKETING_MEDIA: &str = "files_guard_marketing_media";
const GUARD_FILES_GUARD_MARKETING_MEDIA: NativeGuard = NativeGuard {
    kind: FILES_GUARD_MARKETING_MEDIA,
    condition: "EXISTS(SELECT 1 FROM attachment_publications p JOIN attachment_links l ON l.id=p.source_link_id AND l.state='bound' JOIN attachment_sets s ON s.id=l.set_id AND s.company_id=p.company_id AND s.state='bound' JOIN attachments a ON a.id=l.attachment_id AND a.company_id=p.company_id AND a.source_state='available' WHERE p.id=? AND p.company_id=? AND p.state='approved' AND p.target_type='marketing_asset' AND p.target_id=? AND s.target_type=p.target_type AND s.target_id=p.target_id AND s.purpose_key='creative')",
    bind_count: 3,
};
pub const FILES_GUARD_COMMERCE_DELIVERY: &str = "files_guard_commerce_delivery";
const GUARD_FILES_GUARD_COMMERCE_DELIVERY: NativeGuard = NativeGuard {
    kind: FILES_GUARD_COMMERCE_DELIVERY,
    condition: "EXISTS(SELECT 1 FROM attachments a WHERE a.id=? AND a.owner_type='commerce_order_delivery' AND a.owner_id=? AND a.purpose='proof_of_delivery' AND a.revoked_at IS NULL AND NOT EXISTS(SELECT 1 FROM attachment_links canonical WHERE canonical.attachment_id=a.id) AND NOT EXISTS(SELECT 1 FROM (SELECT \"fulfillment_id\",\"attachment_id\",\"linked_by\",\"linked_at\" FROM commerce_fulfillment_evidence) e WHERE e.attachment_id=a.id))",
    bind_count: 2,
};
pub const FILES_GUARD_COMMERCE_INVOICE_PAYMENT: &str = "files_guard_commerce_invoice_payment";
const GUARD_FILES_GUARD_COMMERCE_INVOICE_PAYMENT: NativeGuard = NativeGuard {
    kind: FILES_GUARD_COMMERCE_INVOICE_PAYMENT,
    condition: "EXISTS(SELECT 1 FROM attachments WHERE id=? AND owner_type='invoice_payment' AND owner_id=? AND revoked_at IS NULL AND media_type IN ('image/jpeg','image/png','image/webp','application/pdf'))",
    bind_count: 2,
};
pub const FILES_GUARD_FINANCE_REVIEW_COUNT: &str = "files_guard_finance_review_count";
const GUARD_FILES_GUARD_FINANCE_REVIEW_COUNT: NativeGuard = NativeGuard {
    kind: FILES_GUARD_FINANCE_REVIEW_COUNT,
    condition: "(SELECT count(*) FROM attachment_sets s JOIN attachment_links l ON l.set_id=s.id WHERE s.company_id=? AND s.target_type=? AND s.target_id=? AND l.state IN ('draft','bound'))=?",
    bind_count: 4,
};
pub const FILES_GUARD_FINANCE_REVIEW_LINK: &str = "files_guard_finance_review_link";
const GUARD_FILES_GUARD_FINANCE_REVIEW_LINK: NativeGuard = NativeGuard {
    kind: FILES_GUARD_FINANCE_REVIEW_LINK,
    condition: "EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id WHERE l.id=? AND s.company_id=? AND s.target_type=? AND s.target_id=? AND s.state='bound' AND l.state='bound' AND a.source_state='available' AND a.checksum_sha256=?)",
    bind_count: 5,
};
pub const FILES_GUARD_TAX_SIGNATURE: &str = "files_guard_tax_signature";
const GUARD_FILES_GUARD_TAX_SIGNATURE: NativeGuard = NativeGuard {
    kind: FILES_GUARD_TAX_SIGNATURE,
    condition: "EXISTS(SELECT 1 FROM attachment_links l JOIN attachment_sets s ON s.id=l.set_id JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id WHERE l.id=? AND s.company_id=? AND s.target_id=? AND s.target_type='finance_tax_identity' AND l.state='bound' AND s.state='bound' AND a.source_state='available' AND a.checksum_sha256=?)",
    bind_count: 4,
};

pub const FILES_GUARD_LEAVE_REQUIRED_COUNT: &str = "files_guard_leave_required_count";
const GUARD_FILES_GUARD_LEAVE_REQUIRED_COUNT: NativeGuard = NativeGuard {
    kind: FILES_GUARD_LEAVE_REQUIRED_COUNT,
    condition: "(SELECT count(DISTINCT evidence.source_id) FROM (SELECT source.id source_id FROM attachment_sets set_row JOIN attachment_links link ON link.set_id=set_row.id JOIN attachments source ON source.id=link.attachment_id AND source.company_id=set_row.company_id WHERE set_row.target_type='leave_request' AND set_row.target_id=? AND set_row.company_id=? AND set_row.purpose_key=? AND set_row.state IN ('draft','bound') AND link.state IN ('draft','bound') AND source.source_state='available') evidence)>=?",
    bind_count: 4,
};
pub const FILES_GUARD_LEAVE_REQUIRED_COUNT_LEGACY: &str = "files_guard_leave_required_count_legacy";
const GUARD_FILES_GUARD_LEAVE_REQUIRED_COUNT_LEGACY: NativeGuard = NativeGuard {
    kind: FILES_GUARD_LEAVE_REQUIRED_COUNT_LEGACY,
    condition: "(SELECT count(DISTINCT evidence.source_id) FROM (SELECT source.id source_id FROM attachment_sets set_row JOIN attachment_links link ON link.set_id=set_row.id JOIN attachments source ON source.id=link.attachment_id AND source.company_id=set_row.company_id WHERE set_row.target_type='leave_request' AND set_row.target_id=? AND set_row.company_id=? AND set_row.purpose_key=? AND set_row.state IN ('draft','bound') AND link.state IN ('draft','bound') AND source.source_state='available' UNION ALL SELECT source.id source_id FROM attachments source WHERE source.owner_type='leave_request' AND source.owner_id=? AND source.company_id=? AND source.purpose=? AND source.revoked_at IS NULL AND source.source_state='available' AND NOT EXISTS(SELECT 1 FROM attachment_links link WHERE link.attachment_id=source.id)) evidence)>=?",
    bind_count: 7,
};

pub const GUARDS: &[NativeGuard] = &[
    GUARD_FILES_GUARD_SOCIAL_PUBLISH_IMAGE,
    GUARD_FILES_GUARD_SOCIAL_NO_PENDING_UPLOADS,
    GUARD_FILES_GUARD_SOCIAL_RETAINED_IMAGE,
    GUARD_FILES_GUARD_SOCIAL_UPLOADED_IMAGE,
    GUARD_FILES_GUARD_SOCIAL_COMMENT_IMAGE,
    GUARD_FILES_GUARD_LEAVE_CANONICAL_COUNT,
    GUARD_FILES_GUARD_LEAVE_CANONICAL_EVIDENCE,
    GUARD_FILES_GUARD_LEAVE_LEGACY_COUNT,
    GUARD_FILES_GUARD_LEAVE_LEGACY_EVIDENCE,
    GUARD_FILES_GUARD_LEAVE_NO_PENDING,
    GUARD_FILES_GUARD_BINDING_SANITIZATION,
    GUARD_FILES_GUARD_BINDING_SET_VERSION,
    GUARD_FILES_GUARD_BINDING_SET_VERSION_LE,
    GUARD_FILES_GUARD_BINDING_LINK_ATTACHMENT,
    GUARD_FILES_GUARD_DOCUMENT_PAGE_COUNT,
    GUARD_FILES_GUARD_DOCUMENT_STORAGE,
    GUARD_FILES_GUARD_MARKETING_MEDIA,
    GUARD_FILES_GUARD_COMMERCE_DELIVERY,
    GUARD_FILES_GUARD_COMMERCE_INVOICE_PAYMENT,
    GUARD_FILES_GUARD_FINANCE_REVIEW_COUNT,
    GUARD_FILES_GUARD_FINANCE_REVIEW_LINK,
    GUARD_FILES_GUARD_TAX_SIGNATURE,
    GUARD_FILES_GUARD_LEAVE_REQUIRED_COUNT,
    GUARD_FILES_GUARD_LEAVE_REQUIRED_COUNT_LEGACY,
]; // 21 guards

pub fn is_guard(kind: &str) -> bool {
    GUARDS.iter().any(|guard| guard.kind == kind)
}
pub fn guard_statement(kind: &str) -> Option<&'static NativeGuard> {
    GUARDS.iter().find(|guard| guard.kind == kind)
}

/// Read kinds plan the owner SQL only; no receipt/audit/outbox write ledger.
pub const READS: &[(&str, &str)] = &[
    (
        RD_PROJECT_ATTACHMENT_TARGET,
        SQL_RD_PROJECT_ATTACHMENT_TARGET,
    ),
    (
        RD_SUPPORT_ATTACHMENT_TARGET,
        SQL_RD_SUPPORT_ATTACHMENT_TARGET,
    ),
    (RD_PMS_ATTACHMENT_LINK_SET, SQL_RD_PMS_ATTACHMENT_LINK_SET),
    (RD_PMS_UPLOAD_FACT, SQL_RD_PMS_UPLOAD_FACT),
    (RD_OVERTIME_EVIDENCE_SETS, SQL_RD_OVERTIME_EVIDENCE_SETS),
    (
        RD_FINANCE_REFUND_PROOF_SETS,
        SQL_RD_FINANCE_REFUND_PROOF_SETS,
    ),
    (
        RD_LEGAL_DOCUMENT_CLEAN_SOURCE,
        SQL_RD_LEGAL_DOCUMENT_CLEAN_SOURCE,
    ),
    (RD_POS_IMAGE_SOURCE, SQL_RD_POS_IMAGE_SOURCE),
    (
        RD_WORKFLOW_APPROVAL_EVIDENCE,
        SQL_RD_WORKFLOW_APPROVAL_EVIDENCE,
    ),
    (RD_FRONT_LOGO_PUBLICATION, SQL_RD_FRONT_LOGO_PUBLICATION),
    (RD_PMS_BOOKING_PUBLICATIONS, SQL_RD_PMS_BOOKING_PUBLICATIONS),
    (RD_RECORDS_EVIDENCE_SETS, SQL_RD_RECORDS_EVIDENCE_SETS),
    (RD_FILES_USED_STORAGE, SQL_RD_FILES_USED_STORAGE),
    (RD_FILES_PENDING_STORAGE, SQL_RD_FILES_PENDING_STORAGE),
    (RD_FILES_SET_BY_ID, SQL_RD_FILES_SET_BY_ID),
    (
        RD_FILES_PUBLICATION_ORDER_VERSION,
        SQL_RD_FILES_PUBLICATION_ORDER_VERSION,
    ),
    (RD_FILES_SCAN_ATTEMPT, SQL_RD_FILES_SCAN_ATTEMPT),
    (RD_LEGAL_CORPUS_SOURCE_LINK, SQL_RD_LEGAL_CORPUS_SOURCE_LINK),
    (RD_FILES_ADVISORY, SQL_RD_FILES_ADVISORY),
    (
        RD_FILES_ASSERT_LEGACY_WRITER,
        SQL_RD_FILES_ASSERT_LEGACY_WRITER,
    ),
    (RD_FILES_ASSERT_LEGACY_SCAN, SQL_RD_FILES_ASSERT_LEGACY_SCAN),
    (RD_FILES_SET_LOCK, SQL_RD_FILES_SET_LOCK),
    (
        RD_FILES_SET_BY_ID_FOR_UPDATE,
        SQL_RD_FILES_SET_BY_ID_FOR_UPDATE,
    ),
    (
        RD_FILES_SANITIZATION_ATTESTED,
        SQL_RD_FILES_SANITIZATION_ATTESTED,
    ),
    (RD_FILES_PUBLICATION_BY_ID, SQL_RD_FILES_PUBLICATION_BY_ID),
    (
        RD_FILES_PUBLICATION_BY_ID_FOR_UPDATE,
        SQL_RD_FILES_PUBLICATION_BY_ID_FOR_UPDATE,
    ),
    (
        RD_FILES_ATTACHMENT_CHECKSUM,
        SQL_RD_FILES_ATTACHMENT_CHECKSUM,
    ),
    (RD_FILES_DRAFT_LINK_COUNT, SQL_RD_FILES_DRAFT_LINK_COUNT),
    (RD_FILES_SET_ALIAS, SQL_RD_FILES_SET_ALIAS),
    (RD_FILES_SET_LINK_ROWS, SQL_RD_FILES_SET_LINK_ROWS),
    (RD_FILES_COMPAT_SET_CREATED, SQL_RD_FILES_COMPAT_SET_CREATED),
    (RD_FILES_DRAFT_SET, SQL_RD_FILES_DRAFT_SET),
    (RD_FILES_SUPERSEDES_LINK, SQL_RD_FILES_SUPERSEDES_LINK),
    (RD_FILES_UPLOAD_INTENT_LINK, SQL_RD_FILES_UPLOAD_INTENT_LINK),
    (
        RD_FILES_UPLOAD_INTENT_READY,
        SQL_RD_FILES_UPLOAD_INTENT_READY,
    ),
    (
        RD_FILES_UPLOAD_INTENT_FOR_SET_LOCK,
        SQL_RD_FILES_UPLOAD_INTENT_FOR_SET_LOCK,
    ),
    (RD_FILES_LINK_ATTACHMENT_ID, SQL_RD_FILES_LINK_ATTACHMENT_ID),
    (RD_FILES_LINK_STATE_LOCK, SQL_RD_FILES_LINK_STATE_LOCK),
    (RD_FILES_LINK_PROJECTION, SQL_RD_FILES_LINK_PROJECTION),
    (RD_FILES_LINK_SOURCE, SQL_RD_FILES_LINK_SOURCE),
    (RD_FILES_SANITIZATION_EVENT, SQL_RD_FILES_SANITIZATION_EVENT),
    (RD_FILES_DRAFT_LINKS, SQL_RD_FILES_DRAFT_LINKS),
    (RD_FILES_LINK_SOURCE_STATE, SQL_RD_FILES_LINK_SOURCE_STATE),
    (RD_FILES_LINK_CAPTION, SQL_RD_FILES_LINK_CAPTION),
    (RD_FILES_LINK_BY_ATTACHMENT, SQL_RD_FILES_LINK_BY_ATTACHMENT),
    (RD_FILES_DRAFT_SET_COUNT, SQL_RD_FILES_DRAFT_SET_COUNT),
    (RD_FILES_DRAFT_LINK_ROWS, SQL_RD_FILES_DRAFT_LINK_ROWS),
    (RD_FILES_BOUND_LINK_SOURCE, SQL_RD_FILES_BOUND_LINK_SOURCE),
    (
        RD_FILES_PUBLICATION_NEXT_REVISION,
        SQL_RD_FILES_PUBLICATION_NEXT_REVISION,
    ),
    (
        RD_FILES_PUBLICATION_DERIVATIVE_BY_ID,
        SQL_RD_FILES_PUBLICATION_DERIVATIVE_BY_ID,
    ),
    (
        RD_FILES_PUBLICATION_LIST_APPROVED,
        SQL_RD_FILES_PUBLICATION_LIST_APPROVED,
    ),
    (
        RD_FILES_PUBLICATION_LIST_MANAGE,
        SQL_RD_FILES_PUBLICATION_LIST_MANAGE,
    ),
    (
        RD_FILES_PUBLICATION_REVOCATION_EVENT,
        SQL_RD_FILES_PUBLICATION_REVOCATION_EVENT,
    ),
    (
        RD_FILES_PUBLICATION_SETTINGS,
        SQL_RD_FILES_PUBLICATION_SETTINGS,
    ),
    (
        RD_FILES_PUBLICATION_REORDER_EVENT,
        SQL_RD_FILES_PUBLICATION_REORDER_EVENT,
    ),
    (
        RD_FILES_PUBLICATION_ORDER_VERSION_FOR_UPDATE,
        SQL_RD_FILES_PUBLICATION_ORDER_VERSION_FOR_UPDATE,
    ),
    (RD_FILES_PUBLICATION_IDS, SQL_RD_FILES_PUBLICATION_IDS),
    (RD_FILES_PUBLICATION_DETAIL, SQL_RD_FILES_PUBLICATION_DETAIL),
    (
        RD_FILES_PUBLICATION_STATE_LOCK,
        SQL_RD_FILES_PUBLICATION_STATE_LOCK,
    ),
    (
        RD_FILES_PUBLICATION_APPROVED_DERIVATIVE,
        SQL_RD_FILES_PUBLICATION_APPROVED_DERIVATIVE,
    ),
    (RD_FILES_ATTACHMENT_STAR, SQL_RD_FILES_ATTACHMENT_STAR),
    (RD_FILES_SOURCE_STATE, SQL_RD_FILES_SOURCE_STATE),
    (RD_FILES_SOURCE_STATE_HOLD, SQL_RD_FILES_SOURCE_STATE_HOLD),
    (RD_FILES_LINK_RETENTION, SQL_RD_FILES_LINK_RETENTION),
    (RD_FILES_DRAFT_SET_TARGETS, SQL_RD_FILES_DRAFT_SET_TARGETS),
    (RD_FILES_LEGAL_ADVISORY, SQL_RD_FILES_LEGAL_ADVISORY),
    (
        RD_FILES_ATTACHMENT_AVAILABLE_LOCK,
        SQL_RD_FILES_ATTACHMENT_AVAILABLE_LOCK,
    ),
    (
        RD_FILES_ATTACHMENT_OBJECT_KEYS,
        SQL_RD_FILES_ATTACHMENT_OBJECT_KEYS,
    ),
    (RD_FILES_ATTACHMENT_LOCK, SQL_RD_FILES_ATTACHMENT_LOCK),
    (
        RD_FILES_SOURCE_BYTES_DELETED,
        SQL_RD_FILES_SOURCE_BYTES_DELETED,
    ),
    (RD_FILES_LEDGER_OBJECT_KEYS, SQL_RD_FILES_LEDGER_OBJECT_KEYS),
    (RD_FILES_SETS_BOUND, SQL_RD_FILES_SETS_BOUND),
    (RD_FILES_SETS_OPEN, SQL_RD_FILES_SETS_OPEN),
    (RD_FILES_SETS_OWN, SQL_RD_FILES_SETS_OWN),
    (RD_FILES_MIG_LEGACY_SOURCES, SQL_RD_FILES_MIG_LEGACY_SOURCES),
    (RD_FILES_RECONCILE_SOURCES, SQL_RD_FILES_RECONCILE_SOURCES),
    (RD_FILES_RECONCILE_SCANS, SQL_RD_FILES_RECONCILE_SCANS),
    (RD_FILES_RECONCILE_LINKS, SQL_RD_FILES_RECONCILE_LINKS),
    (RD_FILES_RECONCILE_INTENTS, SQL_RD_FILES_RECONCILE_INTENTS),
    (RD_FILES_RECONCILE_LEDGER, SQL_RD_FILES_RECONCILE_LEDGER),
    (
        RD_FILES_RECONCILE_DERIVATIVES,
        SQL_RD_FILES_RECONCILE_DERIVATIVES,
    ),
    (
        RD_FILES_RECONCILE_PUBLICATIONS,
        SQL_RD_FILES_RECONCILE_PUBLICATIONS,
    ),
    (
        RD_FILES_RECONCILE_STORED_LEDGER,
        SQL_RD_FILES_RECONCILE_STORED_LEDGER,
    ),
    (RD_FILES_ORPHAN_PRESENT, SQL_RD_FILES_ORPHAN_PRESENT),
    (RD_FILES_ORPHAN_PRESERVED, SQL_RD_FILES_ORPHAN_PRESERVED),
    (
        RD_FILES_RECONCILE_PUBLICATION_ROWS,
        SQL_RD_FILES_RECONCILE_PUBLICATION_ROWS,
    ),
    (
        RD_FILES_RECONCILE_DERIVATIVE_ROWS,
        SQL_RD_FILES_RECONCILE_DERIVATIVE_ROWS,
    ),
    (
        RD_FILES_RECONCILE_UPLOAD_INTENTS,
        SQL_RD_FILES_RECONCILE_UPLOAD_INTENTS,
    ),
    (
        RD_FILES_LEDGER_STORED_BYTES,
        SQL_RD_FILES_LEDGER_STORED_BYTES,
    ),
    (
        RD_FILES_LEDGER_DUPLICATE_KEYS,
        SQL_RD_FILES_LEDGER_DUPLICATE_KEYS,
    ),
    (
        RD_FILES_SOCIAL_PUBLISH_IMAGES,
        SQL_RD_FILES_SOCIAL_PUBLISH_IMAGES,
    ),
    (RD_FILES_SOCIAL_IMAGES, SQL_RD_FILES_SOCIAL_IMAGES),
    (
        RD_FILES_SOCIAL_LEGACY_IMAGES,
        SQL_RD_FILES_SOCIAL_LEGACY_IMAGES,
    ),
    (
        RD_FILES_SOCIAL_RETAINED_IMAGES,
        SQL_RD_FILES_SOCIAL_RETAINED_IMAGES,
    ),
    (
        RD_FILES_SOCIAL_UPLOADED_IMAGES,
        SQL_RD_FILES_SOCIAL_UPLOADED_IMAGES,
    ),
    (
        RD_FILES_SOCIAL_COMMENT_IMAGES,
        SQL_RD_FILES_SOCIAL_COMMENT_IMAGES,
    ),
    (
        RD_FILES_LEGAL_CANONICAL_SOURCE,
        SQL_RD_FILES_LEGAL_CANONICAL_SOURCE,
    ),
    (
        RD_FILES_LEGAL_PRESERVATION_SOURCE,
        SQL_RD_FILES_LEGAL_PRESERVATION_SOURCE,
    ),
    (
        RD_FILES_LEGAL_STORED_LEDGER,
        SQL_RD_FILES_LEGAL_STORED_LEDGER,
    ),
    (
        RD_FILES_LEGAL_LOCKED_SOURCE,
        SQL_RD_FILES_LEGAL_LOCKED_SOURCE,
    ),
    (RD_FILES_LEGAL_LINK_CURRENT, SQL_RD_FILES_LEGAL_LINK_CURRENT),
    (
        RD_FILES_LEGAL_SOURCE_SHARED,
        SQL_RD_FILES_LEGAL_SOURCE_SHARED,
    ),
    (
        RD_FILES_LEGAL_SOURCE_SHARED_OWNED,
        SQL_RD_FILES_LEGAL_SOURCE_SHARED_OWNED,
    ),
    (
        RD_FILES_LEGAL_RETAINED_LEDGER,
        SQL_RD_FILES_LEGAL_RETAINED_LEDGER,
    ),
    (
        RD_FILES_LEGAL_OBJECT_SHARED,
        SQL_RD_FILES_LEGAL_OBJECT_SHARED,
    ),
    (
        RD_FILES_LEAVE_AVAILABLE_CANONICAL,
        SQL_RD_FILES_LEAVE_AVAILABLE_CANONICAL,
    ),
    (
        RD_FILES_LEAVE_AVAILABLE_LEGACY,
        SQL_RD_FILES_LEAVE_AVAILABLE_LEGACY,
    ),
    (
        RD_FILES_LEAVE_CANONICAL_MANIFEST,
        SQL_RD_FILES_LEAVE_CANONICAL_MANIFEST,
    ),
    (
        RD_FILES_LEAVE_LEGACY_MANIFEST,
        SQL_RD_FILES_LEAVE_LEGACY_MANIFEST,
    ),
    (RD_FILES_LEAVE_PENDING, SQL_RD_FILES_LEAVE_PENDING),
    (RD_FILES_ORPHAN_COLUMNS, SQL_RD_FILES_ORPHAN_COLUMNS),
    (
        RD_FILES_BETA_MANAGEMENT_STORAGE,
        SQL_RD_FILES_BETA_MANAGEMENT_STORAGE,
    ),
    (RD_FILES_ORPHAN_SEALED, SQL_RD_FILES_ORPHAN_SEALED),
    (RD_FILES_ORPHAN_PRIOR, SQL_RD_FILES_ORPHAN_PRIOR),
    (RD_FILES_ORPHAN_RESTORED, SQL_RD_FILES_ORPHAN_RESTORED),
    (RD_FILES_DOCUMENT_SOURCE, SQL_RD_FILES_DOCUMENT_SOURCE),
    (
        RD_FILES_DOCUMENT_DERIVATIVE,
        SQL_RD_FILES_DOCUMENT_DERIVATIVE,
    ),
    (RD_FILES_SUPPORT_SHARED, SQL_RD_FILES_SUPPORT_SHARED),
    (
        RD_FILES_QUALITY_EVIDENCE_DESCRIPTORS,
        SQL_RD_FILES_QUALITY_EVIDENCE_DESCRIPTORS,
    ),
    (RD_FILES_MARKETING_CREATIVE, SQL_RD_FILES_MARKETING_CREATIVE),
    (RD_FILES_MARKETING_IMAGE, SQL_RD_FILES_MARKETING_IMAGE),
    (
        RD_FILES_APP_PORTAL_RESERVATION,
        SQL_RD_FILES_APP_PORTAL_RESERVATION,
    ),
    (
        RD_FILES_APP_PREVIOUS_OBJECT,
        SQL_RD_FILES_APP_PREVIOUS_OBJECT,
    ),
    (
        RD_FILES_APP_RECONCILIATION_READY,
        SQL_RD_FILES_APP_RECONCILIATION_READY,
    ),
    (
        RD_FILES_APP_CANONICAL_LINKS,
        SQL_RD_FILES_APP_CANONICAL_LINKS,
    ),
    (
        RD_FILES_APP_UNIVERSAL_RESERVATION,
        SQL_RD_FILES_APP_UNIVERSAL_RESERVATION,
    ),
    (
        RD_FILES_COMMERCE_DELIVERY_ROWS,
        SQL_RD_FILES_COMMERCE_DELIVERY_ROWS,
    ),
    (
        RD_FILES_COMMERCE_DELIVERY_EXISTS,
        SQL_RD_FILES_COMMERCE_DELIVERY_EXISTS,
    ),
    (RD_FILES_COMMERCE_DRAFT_SET, SQL_RD_FILES_COMMERCE_DRAFT_SET),
    (RD_FILES_PRIVATE_READ_ROUTE, SQL_RD_FILES_PRIVATE_READ_ROUTE),
    (
        RD_FILES_PRIVATE_READ_SOURCE,
        SQL_RD_FILES_PRIVATE_READ_SOURCE,
    ),
    (
        RD_FILES_FINANCE_REVIEW_SOURCES,
        SQL_RD_FILES_FINANCE_REVIEW_SOURCES,
    ),
    (RD_FILES_OBJECT_REFERENCED, SQL_RD_FILES_OBJECT_REFERENCED),
    (RD_FILES_ORPHAN_PENDING, SQL_RD_FILES_ORPHAN_PENDING),
    (
        RD_FILES_TASK_PRIVATE_SOURCE,
        SQL_RD_FILES_TASK_PRIVATE_SOURCE,
    ),
    (RD_FILES_SOCIAL_AGENT_IMAGE, SQL_RD_FILES_SOCIAL_AGENT_IMAGE),
    (
        RD_FILES_LEGACY_SOURCE_ALLOWED,
        SQL_RD_FILES_LEGACY_SOURCE_ALLOWED,
    ),
    (
        RD_FILES_LEGACY_OBJECT_ALLOWED,
        SQL_RD_FILES_LEGACY_OBJECT_ALLOWED,
    ),
    (
        RD_FILES_UPLOAD_OBJECT_REFERENCED,
        SQL_RD_FILES_UPLOAD_OBJECT_REFERENCED,
    ),
    (
        RD_FILES_FIELD_ATTACHMENT_OWNED,
        SQL_RD_FILES_FIELD_ATTACHMENT_OWNED,
    ),
    (RD_FILES_PORTAL_TARGET_SET, SQL_RD_FILES_PORTAL_TARGET_SET),
    (RD_FILES_PORTAL_TARGET_LINK, SQL_RD_FILES_PORTAL_TARGET_LINK),
    (
        RD_FILES_PORTAL_TARGET_UPLOAD,
        SQL_RD_FILES_PORTAL_TARGET_UPLOAD,
    ),
    (
        RD_FILES_PORTAL_PREVIEW_AUDITS,
        SQL_RD_FILES_PORTAL_PREVIEW_AUDITS,
    ),
    (
        RD_FILES_FINANCE_FIELD_JOURNAL_OWNED,
        SQL_RD_FILES_FINANCE_FIELD_JOURNAL_OWNED,
    ),
    (
        RD_FILES_FINANCE_FIELD_PAYMENT_OWNED,
        SQL_RD_FILES_FINANCE_FIELD_PAYMENT_OWNED,
    ),
    (RD_FILES_PUBLICATION_IMAGE, SQL_RD_FILES_PUBLICATION_IMAGE),
    (
        RD_FILES_PMS_APPROVED_PUBLICATION,
        SQL_RD_FILES_PMS_APPROVED_PUBLICATION,
    ),
    (
        RD_FILES_AGENT_LEGACY_POST_IMAGES,
        SQL_RD_FILES_AGENT_LEGACY_POST_IMAGES,
    ),
    (RD_FILES_AGENT_IMAGE_SOURCE, SQL_RD_FILES_AGENT_IMAGE_SOURCE),
    (RD_FILES_FIELD_PAYMENT_SET, SQL_RD_FILES_FIELD_PAYMENT_SET),
    (
        RD_FILES_FIELD_PAYMENT_UPLOAD,
        SQL_RD_FILES_FIELD_PAYMENT_UPLOAD,
    ),
    (RD_FILES_FIELD_PAYMENT_LINK, SQL_RD_FILES_FIELD_PAYMENT_LINK),
    (
        RD_FILES_FIELD_PAYMENT_ATTACHMENT,
        SQL_RD_FILES_FIELD_PAYMENT_ATTACHMENT,
    ),
    (RD_FILES_FIELD_JOURNAL_SET, SQL_RD_FILES_FIELD_JOURNAL_SET),
    (
        RD_FILES_FIELD_JOURNAL_UPLOAD,
        SQL_RD_FILES_FIELD_JOURNAL_UPLOAD,
    ),
    (RD_FILES_FIELD_JOURNAL_LINK, SQL_RD_FILES_FIELD_JOURNAL_LINK),
    (
        RD_FILES_FIELD_JOURNAL_ATTACHMENT,
        SQL_RD_FILES_FIELD_JOURNAL_ATTACHMENT,
    ),
    (RD_FILES_FIELD_WRITER_SET, SQL_RD_FILES_FIELD_WRITER_SET),
    (
        RD_FILES_FIELD_WRITER_UPLOAD,
        SQL_RD_FILES_FIELD_WRITER_UPLOAD,
    ),
    (RD_FILES_FIELD_WRITER_LINK, SQL_RD_FILES_FIELD_WRITER_LINK),
    (
        RD_FILES_FIELD_WRITER_ATTACHMENT,
        SQL_RD_FILES_FIELD_WRITER_ATTACHMENT,
    ),
    (
        RD_FILES_FIELD_TARGET_MARKER,
        SQL_RD_FILES_FIELD_TARGET_MARKER,
    ),
    (RD_FILES_SET_PURPOSES, SQL_RD_FILES_SET_PURPOSES),
    (RD_FILES_SET_TARGET_TYPE, SQL_RD_FILES_SET_TARGET_TYPE),
    (
        RD_FILES_PORTAL_SHARED_PREVIEW_SOURCE,
        SQL_RD_FILES_PORTAL_SHARED_PREVIEW_SOURCE,
    ),
    (
        RD_FILES_ORPHAN_CLEANUP_CANDIDATES,
        SQL_RD_FILES_ORPHAN_CLEANUP_CANDIDATES,
    ),
    (RD_FILES_CLAIM_LEGACY_SCAN, SQL_RD_FILES_CLAIM_LEGACY_SCAN),
    (
        RD_FILES_MESSAGING_UPLOAD_ROLLBACK_LOCK,
        SQL_RD_FILES_MESSAGING_UPLOAD_ROLLBACK_LOCK,
    ),
    (
        RD_FILES_LEGAL_PORTAL_STAGED,
        SQL_RD_FILES_LEGAL_PORTAL_STAGED,
    ),
    (
        RD_FILES_LEGAL_PORTAL_READABLE,
        SQL_RD_FILES_LEGAL_PORTAL_READABLE,
    ),
    (
        RD_FILES_PORTAL_DENIED_READ_AUDITS,
        SQL_RD_FILES_PORTAL_DENIED_READ_AUDITS,
    ),
    (
        RD_FILES_COLLABORATION_MESSAGE_SOURCE,
        SQL_RD_FILES_COLLABORATION_MESSAGE_SOURCE,
    ),
    (
        RD_FILES_PORTAL_SHARED_FILE_ROWS,
        SQL_RD_FILES_PORTAL_SHARED_FILE_ROWS,
    ),
    (RD_FILES_PORTAL_PREVIEW_ROW, SQL_RD_FILES_PORTAL_PREVIEW_ROW),
    (
        RD_FILES_PUBLICATION_CONTENT_LOCK,
        SQL_RD_FILES_PUBLICATION_CONTENT_LOCK,
    ),
    (
        RD_FILES_PORTAL_OBLIGATION_LOCK,
        SQL_RD_FILES_PORTAL_OBLIGATION_LOCK,
    ),
    (
        RD_FILES_PORTAL_OBLIGATION_FACTS,
        SQL_RD_FILES_PORTAL_OBLIGATION_FACTS,
    ),
    (
        RD_FILES_PERFORMANCE_OBLIGATION_LOCK,
        SQL_RD_FILES_PERFORMANCE_OBLIGATION_LOCK,
    ),
    (
        RD_FILES_PERFORMANCE_OBLIGATION_FACTS,
        SQL_RD_FILES_PERFORMANCE_OBLIGATION_FACTS,
    ),
    (
        RD_FILES_MARKETING_OBLIGATION_LOCK,
        SQL_RD_FILES_MARKETING_OBLIGATION_LOCK,
    ),
    (
        RD_FILES_MARKETING_OBLIGATION_FACTS,
        SQL_RD_FILES_MARKETING_OBLIGATION_FACTS,
    ),
    (
        RD_FILES_ECOMMERCE_OBLIGATION_LOCK,
        SQL_RD_FILES_ECOMMERCE_OBLIGATION_LOCK,
    ),
    (
        RD_FILES_ECOMMERCE_OBLIGATION_FACTS,
        SQL_RD_FILES_ECOMMERCE_OBLIGATION_FACTS,
    ),
];

pub const ORPHAN_REFERENCE_PAIRS: &[(&str, &[&str])] = &[
    ("attachments", &["object_key", "preview_object_key"]),
    ("attachment_derivatives", &["object_key"]),
    ("attachment_storage_ledger", &["object_key"]),
    ("attachment_publications", &["derivative_object_key"]),
    (
        "upload_intents",
        &["staging_key", "final_key", "quarantine_key"],
    ),
];

pub fn orphan_reference_pair_allowed(table: &str, column: &str) -> bool {
    ORPHAN_REFERENCE_PAIRS
        .iter()
        .any(|(allowed_table, columns)| {
            *allowed_table == table && columns.contains(&column)
        })
}

pub fn orphan_reference_sql(table: &str, column: &str, company: &str) -> Option<String> {
    if !orphan_reference_pair_allowed(table, column)
        || company.is_empty()
        || company.chars().count() > 200
        || company.bytes().any(|byte| byte.is_ascii_control())
    {
        return None;
    }
    Some(format!(
        "SELECT candidate.key,COUNT(*)::int rows FROM \"{table}\" source JOIN jsonb_array_elements_text($1::jsonb) candidate(key) ON strpos(source.\"{column}\"::text,candidate.key)>0 WHERE source.company_id=$2 GROUP BY candidate.key"
    ))
}

fn company_bind_at(lower: &[u8], mut position: usize) -> Option<usize> {
    while position < lower.len() && lower[position] == b' ' {
        position += 1;
    }
    if position >= lower.len() {
        return None;
    }
    match lower[position] {
        b'=' => position += 1,
        b'<' if lower.get(position + 1) == Some(&b'>') => position += 2,
        b'!' if lower.get(position + 1) == Some(&b'=') => position += 2,
        _ => return None,
    }
    while position < lower.len() && lower[position] == b' ' {
        position += 1;
    }
    if position < lower.len() && lower[position] == b'$' {
        let start = position + 1;
        let mut end = start;
        while end < lower.len() && lower[end].is_ascii_digit() {
            end += 1;
        }
        if end == start {
            return None;
        }
        return std::str::from_utf8(&lower[start..end]).ok().and_then(|s| s.parse().ok());
    }
    if position < lower.len() && lower[position] == b'?' {
        return Some(
            lower[..position]
                .iter()
                .filter(|byte| **byte == b'?')
                .count()
                + 1,
        );
    }
    None
}

fn split_top_level(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut depth = 0_i32;
    let mut quoted = false;
    let mut current = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            current.push(ch);
            if ch == '\'' {
                if chars.peek() == Some(&'\'') {
                    current.push(chars.next().unwrap());
                } else {
                    quoted = false;
                }
            }
            continue;
        }
        match ch {
            '\'' => {
                quoted = true;
                current.push(ch);
            }
            '(' => {
                depth += 1;
                current.push(ch);
            }
            ')' => {
                depth -= 1;
                current.push(ch);
            }
            ',' if depth == 0 => {
                parts.push(current.trim().to_owned());
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    if !current.trim().is_empty() {
        parts.push(current.trim().to_owned());
    }
    parts
}

fn paren_group(text: &str, from: usize) -> Option<(String, usize)> {
    let bytes = text.as_bytes();
    let mut position = from;
    while position < bytes.len() && bytes[position] != b'(' {
        position += 1;
    }
    if position >= bytes.len() {
        return None;
    }
    let start = position + 1;
    let mut depth = 1_i32;
    let mut quoted = false;
    position = start;
    while position < bytes.len() {
        let byte = bytes[position];
        if quoted {
            if byte == b'\'' {
                quoted = false;
            }
        } else if byte == b'\'' {
            quoted = true;
        } else if byte == b'(' {
            depth += 1;
        } else if byte == b')' {
            depth -= 1;
            if depth == 0 {
                return Some((text[start..position].to_owned(), position));
            }
        }
        position += 1;
    }
    None
}

fn insert_company_bind(statement: &str) -> Option<usize> {
    let lower = statement.to_ascii_lowercase();
    let insert = lower.find("insert into")?;
    let (columns, after_columns) = paren_group(statement, insert)?;
    let values_at = lower[after_columns..].find("values")? + after_columns;
    let (values, _) = paren_group(statement, values_at)?;
    let column_parts = split_top_level(&columns);
    let value_parts = split_top_level(&values);
    let position = column_parts
        .iter()
        .position(|column| column.trim().eq_ignore_ascii_case("company_id"))?;
    let token = value_parts.get(position)?.trim();
    let token = token.strip_prefix('$')?;
    let digits: String = token.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

pub fn company_bind_indexes(statement: &str) -> Vec<usize> {
    let lower = statement.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut indexes = Vec::new();
    let mut from = 0_usize;
    while let Some(found) = lower[from..].find("company_id") {
        let at = from + found;
        if let Some(index) = company_bind_at(bytes, at + "company_id".len()) {
            indexes.push(index);
        }
        from = at + "company_id".len();
    }
    let mut from = 0_usize;
    while let Some(found) = lower[from..].find("as company_id") {
        let at = from + found;
        let prefix = lower[..at].trim_end();
        if let Some(dollar) = prefix.rfind('$') {
            let digits: String = prefix[dollar + 1..]
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            if let Ok(index) = digits.parse::<usize>() {
                if !indexes.contains(&index) {
                    indexes.push(index);
                }
            }
        }
        from = at + "as company_id".len();
    }
    if let Some(index) = insert_company_bind(statement)
        && !indexes.contains(&index)
    {
        indexes.push(index);
    }
    indexes.sort_unstable();
    indexes.dedup();
    indexes
}

pub fn is_read(kind: &str) -> bool {
    kind == RD_FILES_ORPHAN_REFERENCE || READS.iter().any(|(read, _)| *read == kind)
}

/// Every kind this owner module accepts. Anything else is fail-closed.
const KINDS: &[&str] = &[
    SR_001,
    SR_002,
    SR_003,
    SR_004,
    SR_005,
    SR_006,
    SR_007,
    SR_008,
    SR_009,
    SR_010,
    SR_011,
    SR_012,
    SR_013,
    SR_014,
    SR_015,
    SR_016,
    SR_017,
    SR_018,
    SR_019,
    SR_020,
    SR_021,
    SR_022,
    SR_023,
    SR_024,
    SR_025,
    SR_026,
    SR_027,
    SR_028,
    SR_029,
    SR_030,
    SR_031,
    SR_032,
    SR_033,
    SR_034,
    SR_035,
    SR_036,
    SR_037,
    SR_038,
    SR_039,
    SR_040,
    SR_041,
    SR_042,
    SR_043,
    SR_044,
    SR_045,
    SR_046,
    SR_047,
    SR_048,
    SR_049,
    SR_050,
    SR_051,
    SR_052,
    SR_053,
    SR_054,
    SR_055,
    SF_REVOKE_DRAFT,
    SF_REVOKE_POST,
    SF_REVOKE_COMMENT,
    SF_EXPIRE_DRAFT_UPLOADS,
    SF_EXPIRE_POST_UPLOADS,
    SR_056,
    SR_057,
    SR_058,
    SR_059,
    SR_060,
    SR_061,
    SR_062,
    SR_063,
    SR_064,
    SR_065,
    SR_067,
    SR_068,
    BRAND_PUB_71P,
    BRAND_PUB_71I,
    BRAND_PUB_72,
    BRAND_PUB_73P,
    BRAND_PUB_73I,
    BRAND_PUB_74,
    MIG_001,
    MIG_002,
    MIG_003,
    MIG_004,
    MIG_005,
    MIG_006,
    MIG_007,
    MIG_008,
    MIG_009,
    MIG_010,
    MIG_011,
    MIG_012,
    MIG_013,
    MIG_014,
    MIG_015,
    MIG_016,
    MIG_017,
    MIG_018,
    MIG_019,
    MIG_020,
    MIG_021,
    MIG_022,
    ORPH_001,
    ORPH_002,
    ORPH_003,
    MIG_023,
    MIG_024,
    RD_PROJECT_ATTACHMENT_TARGET,
    RD_SUPPORT_ATTACHMENT_TARGET,
    RD_PMS_ATTACHMENT_LINK_SET,
    RD_PMS_UPLOAD_FACT,
    RD_OVERTIME_EVIDENCE_SETS,
    RD_FINANCE_REFUND_PROOF_SETS,
    RD_LEGAL_DOCUMENT_CLEAN_SOURCE,
    RD_POS_IMAGE_SOURCE,
    RD_WORKFLOW_APPROVAL_EVIDENCE,
    RD_FRONT_LOGO_PUBLICATION,
    RD_PMS_BOOKING_PUBLICATIONS,
    RD_RECORDS_EVIDENCE_SETS,
    RD_FILES_USED_STORAGE,
    RD_FILES_PENDING_STORAGE,
    RD_FILES_SET_BY_ID,
    RD_FILES_PUBLICATION_ORDER_VERSION,
    RD_FILES_SCAN_ATTEMPT,
    RD_LEGAL_CORPUS_SOURCE_LINK,
    COMMAND_RECEIPT_KIND,
];
pub fn supported(kind: &str) -> bool {
    sql(kind).is_some()
}
pub fn sql(kind: &str) -> Option<&'static str> {
    if let Some((_, sql)) = READS.iter().find(|(read, _)| *read == kind) {
        return Some(sql);
    }
    Some(match kind {
        SR_001 => SQL_SR_001,
        SR_002 => SQL_SR_002,
        SR_003 => SQL_SR_003,
        SR_004 => SQL_SR_004,
        SR_005 => SQL_SR_005,
        SR_006 => SQL_SR_006,
        SR_007 => SQL_SR_007,
        SR_008 => SQL_SR_008,
        SR_009 => SQL_SR_009,
        SR_010 => SQL_SR_010,
        SR_011 => SQL_SR_011,
        SR_012 => SQL_SR_012,
        SR_013 => SQL_SR_013,
        SR_014 => SQL_SR_014,
        SR_015 => SQL_SR_015,
        SR_016 => SQL_SR_016,
        SR_017 => SQL_SR_017,
        SR_018 => SQL_SR_018,
        SR_019 => SQL_SR_019,
        SR_020 => SQL_SR_020,
        SR_021 => SQL_SR_021,
        SR_022 => SQL_SR_022,
        SR_023 => SQL_SR_023,
        SR_024 => SQL_SR_024,
        SR_025 => SQL_SR_025,
        SR_026 => SQL_SR_026,
        SR_027 => SQL_SR_027,
        SR_028 => SQL_SR_028,
        SR_029 => SQL_SR_029,
        SR_030 => SQL_SR_030,
        SR_031 => SQL_SR_031,
        SR_032 => SQL_SR_032,
        SR_033 => SQL_SR_033,
        SR_034 => SQL_SR_034,
        SR_035 => SQL_SR_035,
        SR_036 => SQL_SR_036,
        SR_037 => SQL_SR_037,
        SR_038 => SQL_SR_038,
        SR_039 => SQL_SR_039,
        SR_040 => SQL_SR_040,
        SR_041 => SQL_SR_041,
        SR_042 => SQL_SR_042,
        SR_043 => SQL_SR_043,
        SR_044 => SQL_SR_044,
        SR_045 => SQL_SR_045,
        SR_046 => SQL_SR_046,
        SR_047 => SQL_SR_047,
        SR_048 => SQL_SR_048,
        SR_049 => SQL_SR_049,
        SR_050 => SQL_SR_050,
        SR_051 => SQL_SR_051,
        SR_052 => SQL_SR_052,
        SR_053 => SQL_SR_053,
        SR_054 => SQL_SR_054,
        SR_055 => SQL_SR_055,
        SR_056 => SQL_SR_056,
        SR_057 => SQL_SR_057,
        SR_058 => SQL_SR_058,
        SR_059 => SQL_SR_059,
        SR_060 => SQL_SR_060,
        SR_061 => SQL_SR_061,
        SR_062 => SQL_SR_062,
        SR_063 => SQL_SR_063,
        SR_064 => SQL_SR_064,
        SR_065 => SQL_SR_065,
        SR_067 => SQL_SR_067,
        SR_068 => SQL_SR_068,
        MIG_001 => SQL_MIG_001,
        MIG_002 => SQL_MIG_002,
        MIG_003 => SQL_MIG_003,
        MIG_004 => SQL_MIG_004,
        MIG_005 => SQL_MIG_005,
        MIG_006 => SQL_MIG_006,
        MIG_007 => SQL_MIG_007,
        MIG_008 => SQL_MIG_008,
        MIG_009 => SQL_MIG_009,
        MIG_010 => SQL_MIG_010,
        MIG_011 => SQL_MIG_011,
        MIG_012 => SQL_MIG_012,
        MIG_013 => SQL_MIG_013,
        MIG_014 => SQL_MIG_014,
        MIG_015 => SQL_MIG_015,
        MIG_016 => SQL_MIG_016,
        MIG_017 => SQL_MIG_017,
        MIG_018 => SQL_MIG_018,
        MIG_019 => SQL_MIG_019,
        MIG_020 => SQL_MIG_020,
        MIG_021 => SQL_MIG_021,
        MIG_022 => SQL_MIG_022,
        ORPH_001 => SQL_ORPH_001,
        ORPH_002 => SQL_ORPH_002,
        ORPH_003 => SQL_ORPH_003,
        SF_REVOKE_DRAFT => SQL_SF_REVOKE_DRAFT,
        SF_EXPIRE_DRAFT_UPLOADS => SQL_SF_EXPIRE_DRAFT_UPLOADS,
        SF_EXPIRE_POST_UPLOADS => SQL_SF_EXPIRE_POST_UPLOADS,
        SF_REVOKE_POST => SQL_SF_REVOKE_POST,
        SF_REVOKE_COMMENT => SQL_SF_REVOKE_COMMENT,
        BRAND_PUB_71P => SQL_BRAND_PUB_71P,
        BRAND_PUB_71I => SQL_BRAND_PUB_71I,
        BRAND_PUB_72 => SQL_BRAND_PUB_72,
        BRAND_PUB_73P => SQL_BRAND_PUB_73P,
        BRAND_PUB_73I => SQL_BRAND_PUB_73I,
        BRAND_PUB_74 => SQL_BRAND_PUB_74,
        MIG_023 => SQL_MIG_023,
        MIG_024 => SQL_MIG_024,
        RD_PROJECT_ATTACHMENT_TARGET => SQL_RD_PROJECT_ATTACHMENT_TARGET,
        RD_SUPPORT_ATTACHMENT_TARGET => SQL_RD_SUPPORT_ATTACHMENT_TARGET,
        RD_PMS_ATTACHMENT_LINK_SET => SQL_RD_PMS_ATTACHMENT_LINK_SET,
        RD_PMS_UPLOAD_FACT => SQL_RD_PMS_UPLOAD_FACT,
        RD_OVERTIME_EVIDENCE_SETS => SQL_RD_OVERTIME_EVIDENCE_SETS,
        RD_FINANCE_REFUND_PROOF_SETS => SQL_RD_FINANCE_REFUND_PROOF_SETS,
        RD_LEGAL_DOCUMENT_CLEAN_SOURCE => SQL_RD_LEGAL_DOCUMENT_CLEAN_SOURCE,
        RD_POS_IMAGE_SOURCE => SQL_RD_POS_IMAGE_SOURCE,
        RD_WORKFLOW_APPROVAL_EVIDENCE => SQL_RD_WORKFLOW_APPROVAL_EVIDENCE,
        RD_FRONT_LOGO_PUBLICATION => SQL_RD_FRONT_LOGO_PUBLICATION,
        RD_PMS_BOOKING_PUBLICATIONS => SQL_RD_PMS_BOOKING_PUBLICATIONS,
        RD_RECORDS_EVIDENCE_SETS => SQL_RD_RECORDS_EVIDENCE_SETS,
        RD_FILES_USED_STORAGE => SQL_RD_FILES_USED_STORAGE,
        RD_FILES_PENDING_STORAGE => SQL_RD_FILES_PENDING_STORAGE,
        RD_FILES_SET_BY_ID => SQL_RD_FILES_SET_BY_ID,
        RD_FILES_PUBLICATION_ORDER_VERSION => SQL_RD_FILES_PUBLICATION_ORDER_VERSION,
        RD_FILES_SCAN_ATTEMPT => SQL_RD_FILES_SCAN_ATTEMPT,
        RD_LEGAL_CORPUS_SOURCE_LINK => SQL_RD_LEGAL_CORPUS_SOURCE_LINK,
        COMMAND_RECEIPT_KIND => SQL_COMMAND_RECEIPT,
        _ => return None,
    })
}
pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "FILES_COMMAND_INVALID",
        "Use one bounded Files command.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receipt_kind_is_an_admitted_harmless_eight_bind_select() {
        assert!(supported(COMMAND_RECEIPT_KIND));
        let statement = sql(COMMAND_RECEIPT_KIND).expect("ledger-only statement");
        assert!(statement.starts_with("SELECT "));
        assert!(
            !statement.contains("INSERT")
                && !statement.contains("UPDATE")
                && !statement.contains("DELETE")
        );
        let binds: Vec<_> = statement
            .split('$')
            .skip(1)
            .filter_map(|fragment| {
                let digits: String = fragment.chars().take_while(char::is_ascii_digit).collect();
                digits.parse::<usize>().ok()
            })
            .collect();
        assert_eq!(binds, (1..=8).collect::<Vec<_>>());
    }

    #[test]
    fn orphan_reference_probe_is_exact_and_rejects_unlisted_or_unsafe_pairs() {
        let statement =
            orphan_reference_sql("attachments", "object_key", "company").expect("owner pair");
        assert_eq!(
            statement,
            "SELECT candidate.key,COUNT(*)::int rows FROM \"attachments\" source JOIN jsonb_array_elements_text($1::jsonb) candidate(key) ON strpos(source.\"object_key\"::text,candidate.key)>0 WHERE source.company_id=$2 GROUP BY candidate.key"
        );
        assert_eq!(statement.matches('$').count(), 2);
        assert!(!statement.contains(';'));
        for (table, column) in [
            ("pg_catalog", "object_key"),
            ("attachments;drop", "object_key"),
            ("attachments", "object-key"),
            ("", "object_key"),
            ("attachment_orphan_preservations", "object_key"),
            ("attachment_reconciliation_runs", "report_json"),
            ("attachments", "owner_id"),
            ("legal_file_preservations", "object_key"),
            ("companies", "object_key"),
        ] {
            assert!(
                orphan_reference_sql(table, column, "company").is_none(),
                "{table}.{column}"
            );
        }
        assert!(orphan_reference_sql("attachments", "object_key", "").is_none());
        assert!(is_read(RD_FILES_ORPHAN_REFERENCE));
        assert!(orphan_reference_pair_allowed("upload_intents", "final_key"));
        assert!(!orphan_reference_pair_allowed("upload_intents", "owner_id"));
    }

    #[test]
    fn company_bind_indexes_cover_comparisons_inserts_and_aliases() {
        assert_eq!(
            company_bind_indexes("SELECT * FROM attachment_sets WHERE id=$1 AND company_id=$2"),
            vec![2]
        );
        assert_eq!(
            company_bind_indexes(
                "INSERT INTO attachment_sets(id,company_id,state) VALUES($1,$2,'draft')"
            ),
            vec![2]
        );
        assert_eq!(
            company_bind_indexes("WITH tgt AS (SELECT $2::text AS company_id) SELECT $1"),
            vec![2]
        );
        assert_eq!(
            company_bind_indexes("SELECT 1 FROM t WHERE company_id=? AND id=? AND x.company_id=?"),
            vec![1, 3]
        );
        assert_eq!(
            company_bind_indexes("SELECT company_id FROM attachment_sets WHERE id=$1"),
            Vec::<usize>::new()
        );
        assert_eq!(
            company_bind_indexes(
                "EXISTS(SELECT 1 FROM attachment_documents WHERE attachment_id=? AND company_id=? AND (original_checksum!=? OR page_count!=?))"
            ),
            vec![2]
        );
        assert_eq!(
            company_bind_indexes("SELECT 1 FROM t WHERE owner.company_id<>$3 AND id=$1"),
            vec![3]
        );
        assert_eq!(
            company_bind_indexes("SELECT 1 FROM t WHERE company_id != ? AND id=?"),
            vec![1]
        );
        assert_eq!(
            company_bind_indexes("SELECT 1 FROM t WHERE company_id<>$2 OR company_id=$1"),
            vec![1, 2]
        );
        for kind in [
            RD_FILES_LEGAL_SOURCE_SHARED,
            RD_FILES_LEGAL_SOURCE_SHARED_OWNED,
        ] {
            assert!(
                company_bind_indexes(sql(kind).expect("owner statement")).contains(&3),
                "{kind}"
            );
        }
    }

    #[test]
    fn supported_matches_sql_and_excludes_plan_only_kinds() {
        assert!(supported(SR_001));
        assert!(supported(RD_FILES_SET_BY_ID));
        assert!(!supported(RD_FILES_ORPHAN_REFERENCE));
        assert!(sql(RD_FILES_ORPHAN_REFERENCE).is_none());
        for guard in GUARDS {
            assert!(!supported(guard.kind), "{}", guard.kind);
            assert!(sql(guard.kind).is_none(), "{}", guard.kind);
        }
        for kind in KINDS {
            assert!(supported(kind), "{kind}");
            assert!(sql(kind).is_some(), "{kind}");
        }
        for (kind, _) in READS {
            assert!(supported(kind), "{kind}");
            assert!(sql(kind).is_some(), "{kind}");
        }
    }

    #[test]
    fn beta_management_storage_is_a_closed_six_bind_select() {
        use sha2::{Digest, Sha256};
        assert!(is_read(RD_FILES_BETA_MANAGEMENT_STORAGE));
        let statement = sql(RD_FILES_BETA_MANAGEMENT_STORAGE).expect("owner statement");
        assert!(statement.starts_with("SELECT (COALESCE(SUM(a.bytes),0)"));
        assert!(statement.contains(")::bigint bytes"));
        for table in [
            "attachment_derivatives",
            "social_post_drafts",
            "staff_tasks",
            "finance_expenses",
            "expense_payment_drafts",
            "leave_requests",
        ] {
            assert!(statement.contains(table), "{table}");
        }
        assert_eq!(
            format!("{:x}", Sha256::digest(statement.as_bytes())),
            "7634e577397d0a31b378478dc38750b1edf19a981a49e12f47bdf45f1a8cb097"
        );
        assert_eq!(statement.matches('$').count(), 6);
        assert!(
            !statement.contains("INSERT")
                && !statement.contains("UPDATE")
                && !statement.contains("DELETE")
        );
    }

    #[test]
    fn legal_source_shared_owned_is_files_only_and_shared_keeps_legal_reads() {
        fn placeholders(statement: &str) -> Vec<usize> {
            statement
                .split('$')
                .skip(1)
                .filter_map(|fragment| {
                    let digits: String =
                        fragment.chars().take_while(char::is_ascii_digit).collect();
                    digits.parse::<usize>().ok()
                })
                .collect()
        }
        assert!(is_read(RD_FILES_LEGAL_SOURCE_SHARED_OWNED));
        let owned = sql(RD_FILES_LEGAL_SOURCE_SHARED_OWNED).expect("owner statement");
        assert!(!owned.contains("legal_documents"));
        assert!(!owned.contains("legal_file_preservations"));
        assert!(owned.contains("attachment_links"));
        assert!(owned.contains("attachment_sets"));
        assert!(owned.contains("attachment_publications"));
        assert!(owned.contains("link.state IN ('draft','bound')"));
        assert!(owned.contains("owner.target_type<>'legal_item'"));
        assert!(owned.contains("link.attachment_id=$1"));
        assert!(owned.contains("owner.target_id<>$2"));
        assert!(owned.contains("owner.company_id<>$3"));
        assert!(owned.contains("link.attachment_id=$4"));
        assert!(owned.contains("publication.state='approved'"));
        assert_eq!(placeholders(owned), vec![1, 2, 3, 4]);
        let shared = sql(RD_FILES_LEGAL_SOURCE_SHARED).expect("migration statement");
        assert!(shared.contains("legal_documents"));
        assert!(shared.contains("legal_file_preservations"));
        assert!(shared.contains("link.attachment_id=$1"));
        assert!(shared.contains("owner.target_id<>$2"));
        assert!(shared.contains("owner.company_id<>$3"));
        assert!(shared.contains("preservation.source_id=$4"));
        assert!(shared.contains("preservation.item_id<>$5"));
        assert!(shared.contains("document.attachment_source_id=$6"));
        assert!(shared.contains("document.item_id<>$7"));
        assert!(shared.contains("link.attachment_id=$8"));
        assert_eq!(placeholders(shared), (1..=8).collect::<Vec<_>>());
    }

    #[test]
    fn obligation_facts_use_latest_attempt_scan_pending() {
        fn placeholders(statement: &str) -> Vec<usize> {
            statement
                .split('$')
                .skip(1)
                .filter_map(|fragment| {
                    let digits: String = fragment.chars().take_while(char::is_ascii_digit).collect();
                    digits.parse::<usize>().ok()
                })
                .collect()
        }
        let scan_fragment = "EXISTS(SELECT 1 FROM attachment_scan_attempts scan WHERE scan.attachment_id=a.id AND scan.state IN ('pending','running','error') AND NOT EXISTS(SELECT 1 FROM attachment_scan_attempts newer WHERE newer.attachment_id=scan.attachment_id AND newer.attempt>scan.attempt))";
        let portal_fragment = "EXISTS(SELECT 1 FROM attachment_scan_attempts attempt WHERE attempt.attachment_id=attachment.id AND attempt.state IN ('pending','running','error') AND NOT EXISTS(SELECT 1 FROM attachment_scan_attempts newer WHERE newer.attachment_id=attempt.attachment_id AND newer.attempt>attempt.attempt))";
        for (kind, fragment) in [
            (RD_FILES_PORTAL_OBLIGATION_FACTS, portal_fragment),
            (RD_FILES_PERFORMANCE_OBLIGATION_FACTS, scan_fragment),
            (RD_FILES_MARKETING_OBLIGATION_FACTS, scan_fragment),
            (RD_FILES_ECOMMERCE_OBLIGATION_FACTS, scan_fragment),
        ] {
            let statement = sql(kind).expect("owner statement");
            assert!(statement.contains(fragment), "{kind}");
            assert_eq!(statement.matches("newer.attempt>").count(), 1, "{kind}");
            assert!(!statement.contains("scan.state IN ('pending','running','error'))"), "{kind}");
            assert!(!statement.contains("attempt.state IN ('pending','running','error'))"), "{kind}");
            assert_eq!(placeholders(statement), vec![1], "{kind}");
        }
    }
}

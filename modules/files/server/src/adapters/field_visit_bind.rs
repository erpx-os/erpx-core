//! Files-owned bounded set/manifest witness and its bind mutation.
use crate::domain::field_visit_bind::{
    FieldBindManifestItem, FieldBindSet, prepare_generic_manifest,
    requires_sanitization_attestation,
};
use crate::domain::field_visit_intake::IntakeOwner;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};
type Error = PgTransactionError<BusinessError>;
fn missing() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_SET_NOT_FOUND",
        "File set not found.",
    )
    .into()
}
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_SET_CHANGED",
        "The original file set changed.",
    )
    .into()
}
async fn unit(c: &mut PgConnection) -> Result<(String, i32, String, String), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FILES_TRANSACTION_REQUIRED").into());
    }
    let level: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if level != "serializable" {
        return Err(PersistenceError::new("FILES_SERIALIZABLE_REQUIRED").into());
    }
    Ok(sqlx::query_as("SELECT current_database(),pg_backend_pid(),pg_current_xact_id()::text,pg_postmaster_start_time()::text").fetch_one(c).await?)
}
async fn read_image(
    c: &mut PgConnection,
    company: &CompanyId,
    id: &str,
) -> Result<(FieldBindSet, String, String), Error> {
    let row=sqlx::query("WITH src AS MATERIALIZED (SELECT s.* FROM attachment_sets s WHERE s.id=$1 AND s.company_id=$2), links AS MATERIALIZED (SELECT l.*,to_jsonb(a) attachment,a.source_state,a.checksum_sha256,a.media_type,a.bytes FROM attachment_links l JOIN src s ON s.id=l.set_id LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id), valueset AS (SELECT jsonb_build_object('id',s.id,'branch_id',s.branch_id,'department_id',s.department_id,'target_id',s.target_id,'target_type',s.target_type,'component_kind',s.component_kind,'component_ref',s.component_ref,'purpose_key',s.purpose_key,'expected_version',s.expected_target_version,'policy_version',s.policy_version,'required_count',s.required_count,'state',s.state,'bound_command_id',s.bound_command_id,'links',coalesce((SELECT jsonb_agg(jsonb_build_object('id',l.id,'state',l.state,'source_id',l.attachment_id,'source_state',l.source_state,'checksum',l.checksum_sha256,'media_type',l.media_type,'bytes',l.bytes,'binding_type',l.binding_type,'binding_id',l.binding_id) ORDER BY l.created_at,l.id) FROM links l),'[]'::jsonb)) payload,jsonb_build_array(to_jsonb(s),(SELECT coalesce(jsonb_agg(to_jsonb(l) ORDER BY l.created_at,l.id),'[]'::jsonb) FROM links l)) image,jsonb_build_array(to_jsonb(s)-'state'-'bound_at'-'bound_command_id'-'updated_at',(SELECT coalesce(jsonb_agg(to_jsonb(l)-'state'-'bound_at'-'binding_type'-'binding_id' ORDER BY l.created_at,l.id),'[]'::jsonb) FROM links l)) stable FROM src s) SELECT CASE WHEN octet_length(payload::text)+octet_length(image::text)<=2097152 THEN payload::text END payload,encode(sha256(convert_to(image::text,'UTF8')),'hex') digest,encode(sha256(convert_to(stable::text,'UTF8')),'hex') stable FROM valueset").bind(id).bind(company.as_str()).fetch_optional(c).await?.ok_or_else(missing)?;
    let raw: Option<String> = row.try_get("payload")?;
    let data: FieldBindSet =
        serde_json::from_str(&raw.ok_or_else(changed)?).map_err(|_| changed())?;
    Ok((data, row.try_get("digest")?, row.try_get("stable")?))
}
async fn image(
    c: &mut PgConnection,
    company: &CompanyId,
    id: &str,
    owner: IntakeOwner,
) -> Result<(FieldBindSet, String, String), Error> {
    let image = read_image(c, company, id).await?;
    let data = &image.0;
    if !matches!(owner, IntakeOwner::FieldVisit | IntakeOwner::FieldJournal)
        || data.component_kind != "record"
        || !owner.supports(&data.target_type, &data.component_kind, &data.purpose_key)
    {
        return Err(missing());
    }
    Ok(image)
}
pub struct CurrentFieldBindSet {
    owner: IntakeOwner,
    company: CompanyId,
    unit: (String, i32, String, String),
    data: FieldBindSet,
    digest: String,
    stable: String,
}
impl CurrentFieldBindSet {
    pub fn data(&self) -> &FieldBindSet {
        &self.data
    }
    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit
            || image(c, &self.company, &self.data.id, self.owner).await?
                != (self.data.clone(), self.digest.clone(), self.stable.clone())
        {
            return Err(changed());
        }
        Ok(())
    }
    pub async fn apply(
        &self,
        c: &mut PgConnection,
        manifest: &[FieldBindManifestItem],
        actor: &str,
        key: &str,
        now: i64,
    ) -> Result<(), Error> {
        self.require_current(c).await?;
        let expected = apply_bind(
            c,
            &self.company,
            &self.data,
            FieldBindCall {
                binding_type: "record_document",
                manifest,
                actor,
                key,
                now,
            },
        )
        .await?;
        let (after, _, stable) = image(c, &self.company, &self.data.id, self.owner).await?;
        if after != expected || stable != self.stable {
            return Err(changed());
        }
        Ok(())
    }
}
struct FieldBindCall<'a> {
    binding_type: &'a str,
    manifest: &'a [FieldBindManifestItem],
    actor: &'a str,
    key: &'a str,
    now: i64,
}

async fn apply_bind(
    c: &mut PgConnection,
    company: &CompanyId,
    set: &FieldBindSet,
    call: FieldBindCall<'_>,
) -> Result<FieldBindSet, Error> {
    let FieldBindCall {
        binding_type,
        manifest,
        actor,
        key,
        now,
    } = call;
    for item in manifest {
        let result=sqlx::query("UPDATE attachment_links SET state='bound',bound_at=$1,binding_type=$2,binding_id=$3 WHERE id=$4 AND set_id=$5 AND state='draft'").bind(now).bind(binding_type).bind(&set.target_id).bind(&item.link_id).bind(&set.id).execute(&mut *c).await?;
        if result.rows_affected() != 1 {
            return Err(changed());
        }
    }
    let result=sqlx::query("UPDATE attachment_sets SET state='bound',bound_at=$1,bound_command_id=$2,updated_at=$1 WHERE id=$3 AND company_id=$4 AND state='draft'").bind(now).bind(key).bind(&set.id).bind(company.as_str()).execute(&mut *c).await?;
    if result.rows_affected() != 1 {
        return Err(changed());
    }
    let hash = hex::encode(Sha256::digest(format!("{}\0{}", key, set.id).as_bytes()));
    let event = format!("attachment-bind-{}", &hash[..32]);
    let details=serde_json::json!({"bindingType":binding_type,"bindingId":set.target_id,"manifest":manifest}).to_string();
    sqlx::query("INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at) VALUES($1,$2,$3,$4,'set.bound',$5,$6)").bind(event).bind(company.as_str()).bind(&set.id).bind(actor).bind(details).bind(now).execute(&mut *c).await?;
    let mut expected = set.clone();
    expected.state = "bound".into();
    expected.bound_command_id = Some(key.into());
    for item in manifest {
        let Some(link) = expected.links.iter_mut().find(|l| l.id == item.link_id) else {
            return Err(changed());
        };
        link.state = "bound".into();
        link.binding_type = Some(binding_type.into());
        link.binding_id = Some(set.target_id.clone());
    }
    Ok(expected)
}
pub async fn read_field_bind_set(
    c: &mut PgConnection,
    company: &CompanyId,
    id: &str,
) -> Result<CurrentFieldBindSet, Error> {
    read_owner_record_bind_set(c, company, id, IntakeOwner::FieldVisit).await
}
pub async fn read_owner_record_bind_set(
    c: &mut PgConnection,
    company: &CompanyId,
    id: &str,
    owner: IntakeOwner,
) -> Result<CurrentFieldBindSet, Error> {
    let unit = unit(c).await?;
    let (data, digest, stable) = image(c, company, id, owner).await?;
    Ok(CurrentFieldBindSet {
        owner,
        company: company.clone(),
        unit,
        data,
        digest,
        stable,
    })
}
/// Receipt replay is admitted only against the actual bound Files evidence.
pub async fn verify_field_bind_replay(
    c: &mut PgConnection,
    source: &CurrentFieldBindSet,
    key: &str,
    actor: &str,
    manifest: &[FieldBindManifestItem],
) -> Result<(), Error> {
    source.require_current(c).await?;
    verify_bind_replay(
        c,
        &source.company,
        source.data(),
        "record_document",
        key,
        actor,
        manifest,
    )
    .await
}
async fn verify_bind_replay(
    c: &mut PgConnection,
    company: &CompanyId,
    set: &FieldBindSet,
    binding_type: &str,
    key: &str,
    actor: &str,
    manifest: &[FieldBindManifestItem],
) -> Result<(), Error> {
    if set.state != "bound" || set.bound_command_id.as_deref() != Some(key) || manifest.is_empty() {
        return Err(changed());
    }
    let bound: Vec<_> = set
        .links
        .iter()
        .filter(|l| {
            l.state == "bound"
                && l.binding_type.as_deref() == Some(binding_type)
                && l.binding_id.as_deref() == Some(&set.target_id)
        })
        .collect();
    if bound.len() != manifest.len() {
        return Err(changed());
    }
    for (l, m) in bound.iter().zip(manifest) {
        if l.id != m.link_id
            || l.source_id.as_deref() != Some(&m.source_id)
            || l.checksum.as_deref() != Some(&m.checksum_sha256)
            || l.media_type.as_deref() != Some(&m.media_type)
            || l.bytes != Some(m.bytes)
            || m.purpose_key != set.purpose_key
        {
            return Err(changed());
        }
    }
    let hash = hex::encode(Sha256::digest(format!("{}\0{}", key, set.id).as_bytes()));
    let event = format!("attachment-bind-{}", &hash[..32]);
    let details = serde_json::json!({"bindingType":binding_type,"bindingId":set.target_id,"manifest":manifest});
    let valid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM attachment_events WHERE id=$1 AND company_id=$2 AND set_id=$3 AND actor_id=$4 AND action='set.bound' AND details_json::jsonb=$5)").bind(event).bind(company.as_str()).bind(&set.id).bind(actor).bind(details).fetch_one(c).await?;
    if !valid {
        return Err(changed());
    }
    Ok(())
}

/// Files mutation witness for standalone Generic binds. The caller authorizes
/// the selected owner, retains the owner version fence, and writes the command
/// receipt on this same serializable connection. This witness grants no access.
pub struct CurrentGenericBindSet {
    company: CompanyId,
    unit: (String, i32, String, String),
    image: (FieldBindSet, String, String),
}

pub async fn read_generic_bind_set(
    c: &mut PgConnection,
    company: &CompanyId,
    id: &str,
) -> Result<CurrentGenericBindSet, Error> {
    let unit = unit(c).await?;
    let image = read_image(c, company, id)
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(error) if error.code == "ATTACHMENT_SET_NOT_FOUND" => {
                BusinessError::new(
                    FailureKind::NotFound,
                    "ATTACHMENT_SET_NOT_FOUND",
                    "Attachment set not found.",
                )
                .into()
            }
            error => error,
        })?;
    Ok(CurrentGenericBindSet {
        company: company.clone(),
        unit,
        image,
    })
}

impl CurrentGenericBindSet {
    pub fn data(&self) -> &FieldBindSet {
        &self.image.0
    }

    pub async fn require_current(&self, c: &mut PgConnection) -> Result<(), Error> {
        if unit(c).await? != self.unit
            || read_image(c, &self.company, &self.data().id).await? != self.image
        {
            return Err(changed());
        }
        Ok(())
    }

    async fn require_attestation(&self, c: &mut PgConnection) -> Result<(), Error> {
        if !requires_sanitization_attestation(&self.data().target_type) {
            return Ok(());
        }
        let attested: bool = sqlx::query_scalar(
            "SELECT EXISTS(
                SELECT 1 FROM attachment_events attested
                WHERE attested.set_id=$1 AND attested.company_id=$2
                  AND attested.action='sanitization.attested'
                  AND attested.created_at>=COALESCE((
                      SELECT max(changed.created_at) FROM attachment_events changed
                      WHERE changed.set_id=attested.set_id
                        AND changed.action IN ('file.reserved','link.reused','link.withdrawn')
                  ),0)
            )",
        )
        .bind(&self.data().id)
        .bind(self.company.as_str())
        .fetch_one(c)
        .await?;
        if !attested {
            return Err(BusinessError::invalid(
                "ATTACHMENT_SANITIZATION_ATTESTATION_REQUIRED",
                "Review the final file list and attest that it contains only sanitized evidence before binding it.",
            )
            .into());
        }
        Ok(())
    }

    pub async fn prepare(
        &self,
        c: &mut PgConnection,
        policy_version: i64,
    ) -> Result<Vec<FieldBindManifestItem>, Error> {
        self.require_current(c).await?;
        let manifest = prepare_generic_manifest(self.data(), policy_version)?;
        self.require_attestation(c).await?;
        Ok(manifest)
    }

    pub async fn apply(
        &self,
        c: &mut PgConnection,
        binding_type: &str,
        policy_version: i64,
        actor: &str,
        key: &str,
        now: i64,
    ) -> Result<Vec<FieldBindManifestItem>, Error> {
        self.require_binding_type(binding_type)?;
        let manifest = self.prepare(c, policy_version).await?;
        let expected = apply_bind(
            c,
            &self.company,
            self.data(),
            FieldBindCall {
                binding_type,
                manifest: &manifest,
                actor,
                key,
                now,
            },
        )
        .await?;
        let (after, _, stable) = read_image(c, &self.company, &self.data().id).await?;
        if after != expected || stable != self.image.2 {
            return Err(changed());
        }
        self.require_attestation(c).await?;
        Ok(manifest)
    }

    /// This validates Files evidence for a receipt already authenticated by the
    /// owner command ledger. It does not substitute for current target access.
    pub async fn verify_replay(
        &self,
        c: &mut PgConnection,
        binding_type: &str,
        key: &str,
        actor: &str,
        manifest: &[FieldBindManifestItem],
    ) -> Result<(), Error> {
        self.require_binding_type(binding_type)?;
        self.require_current(c).await?;
        verify_bind_replay(
            c,
            &self.company,
            self.data(),
            binding_type,
            key,
            actor,
            manifest,
        )
        .await
    }

    fn require_binding_type(&self, binding_type: &str) -> Result<(), Error> {
        // The compatibility dialect binds record and action components
        // under `legacy_upload_adapter` (TS `bindCompatibilityAttachmentSet`);
        // publication sources keep `publication_source` in both dialects.
        if matches!(
            (self.data().component_kind.as_str(), binding_type),
            ("record", "record_document")
                | ("record", "legacy_upload_adapter")
                | ("action", "legacy_upload_adapter")
                | ("publication", "publication_source")
        ) {
            return Ok(());
        }
        Err(BusinessError::invalid(
            "ACTION_EVIDENCE_DOMAIN_BIND_REQUIRED",
            "Action, line and event evidence must bind inside its domain command.",
        )
        .into())
    }
}

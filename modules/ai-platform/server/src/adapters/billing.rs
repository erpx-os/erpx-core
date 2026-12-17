use crate::application::billing::BillingStore;
use crate::domain::billing::{
    BillingError, EvalRecord, ProviderClass, StatementRecord, UsageRecord, validate_tenant_id,
};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

#[derive(Default)]
struct TenantData {
    usage: Vec<UsageRecord>,
    evals: Vec<EvalRecord>,
    statements: Vec<StatementRecord>,
}

#[derive(Default)]
pub struct MemoryStore {
    tenants: BTreeMap<String, TenantData>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl BillingStore for MemoryStore {
    fn record_usage(
        &mut self,
        tenant_id: &str,
        records: &[UsageRecord],
    ) -> Result<(), BillingError> {
        validate_tenant_id(tenant_id)?;
        for record in records {
            record.validate()?;
        }
        self.tenants
            .entry(tenant_id.into())
            .or_default()
            .usage
            .extend(records.iter().cloned());
        Ok(())
    }

    fn record_evals(
        &mut self,
        tenant_id: &str,
        records: &[EvalRecord],
    ) -> Result<(), BillingError> {
        validate_tenant_id(tenant_id)?;
        for record in records {
            record.validate()?;
        }
        self.tenants
            .entry(tenant_id.into())
            .or_default()
            .evals
            .extend(records.iter().cloned());
        Ok(())
    }

    fn record_statements(
        &mut self,
        tenant_id: &str,
        records: &[StatementRecord],
    ) -> Result<(), BillingError> {
        validate_tenant_id(tenant_id)?;
        for record in records {
            record.validate()?;
        }
        self.tenants
            .entry(tenant_id.into())
            .or_default()
            .statements
            .extend(records.iter().cloned());
        Ok(())
    }

    fn load(
        &self,
        tenant_id: &str,
    ) -> Result<(Vec<UsageRecord>, Vec<EvalRecord>, Vec<StatementRecord>), BillingError> {
        validate_tenant_id(tenant_id)?;
        Ok(match self.tenants.get(tenant_id) {
            Some(data) => (
                data.usage.clone(),
                data.evals.clone(),
                data.statements.clone(),
            ),
            None => (Vec::new(), Vec::new(), Vec::new()),
        })
    }
}

const HEADER: &str = "ERPXAI1";

fn hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

fn esc(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-' => {
                out.push(byte as char);
            }
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

fn unesc(value: &str) -> Result<String, BillingError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                let high = bytes
                    .get(index + 1)
                    .and_then(|byte| hex(*byte))
                    .ok_or(BillingError::InvalidInput)?;
                let low = bytes
                    .get(index + 2)
                    .and_then(|byte| hex(*byte))
                    .ok_or(BillingError::InvalidInput)?;
                out.push(high * 16 + low);
                index += 3;
            }
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'_' | b'-' => {
                out.push(bytes[index]);
                index += 1;
            }
            _ => return Err(BillingError::InvalidInput),
        }
    }
    String::from_utf8(out).map_err(|_| BillingError::InvalidInput)
}

fn render(tenants: &BTreeMap<String, TenantData>) -> String {
    let mut out = String::from(HEADER);
    out.push('\n');
    for (tenant_id, data) in tenants {
        let _ = writeln!(out, "tenant {}", esc(tenant_id));
        for record in &data.usage {
            let mut line = format!(
                "usage {} {} {} {} {} {} {} {} {} {} {}",
                esc(&record.extension_id),
                esc(&record.provider),
                record.provider_class.as_str(),
                esc(&record.feature),
                u8::from(record.succeeded),
                record.input_tokens,
                record.output_tokens,
                record.verified_cost_satang,
                record.rated_charge_satang,
                u8::from(record.reconciled),
                record.units.len(),
            );
            for (key, value) in &record.units {
                let _ = write!(line, " {}={value}", esc(key));
            }
            out.push_str(&line);
            out.push('\n');
        }
        for record in &data.evals {
            let _ = writeln!(
                out,
                "eval {} {} {} {} {}",
                esc(&record.extension_id),
                esc(&record.provider),
                record.provider_class.as_str(),
                record.requests,
                record.passed,
            );
        }
        for record in &data.statements {
            let _ = writeln!(
                out,
                "statement {} {} {} {}",
                esc(&record.provider),
                record.provider_class.as_str(),
                esc(&record.reference),
                record.total_cost_satang,
            );
        }
    }
    out
}

fn flag(value: &str) -> Result<bool, BillingError> {
    match value {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(BillingError::InvalidInput),
    }
}

fn num(value: &str) -> Result<i64, BillingError> {
    value.parse().map_err(|_| BillingError::InvalidInput)
}

fn parse(text: &str) -> Result<BTreeMap<String, TenantData>, BillingError> {
    let mut tenants: BTreeMap<String, TenantData> = BTreeMap::new();
    if text.is_empty() {
        return Ok(tenants);
    }
    let mut lines = text.lines();
    if lines.next() != Some(HEADER) {
        return Err(BillingError::InvalidInput);
    }
    let mut current: Option<String> = None;
    for line in lines {
        let mut parts = line.split(' ');
        match parts.next().ok_or(BillingError::InvalidInput)? {
            "tenant" => {
                let token = parts.next().ok_or(BillingError::InvalidInput)?;
                if parts.next().is_some() {
                    return Err(BillingError::InvalidInput);
                }
                let tenant_id = unesc(token)?;
                validate_tenant_id(&tenant_id)?;
                if tenants.contains_key(&tenant_id) {
                    return Err(BillingError::InvalidInput);
                }
                tenants.insert(tenant_id.clone(), TenantData::default());
                current = Some(tenant_id);
            }
            "usage" => {
                let tenant_id = current.clone().ok_or(BillingError::InvalidInput)?;
                let fields: Vec<&str> = parts.collect();
                if fields.len() < 11 {
                    return Err(BillingError::InvalidInput);
                }
                let count = usize::try_from(num(fields[10])?).map_err(|_| BillingError::InvalidInput)?;
                if fields.len() != 11 + count {
                    return Err(BillingError::InvalidInput);
                }
                let mut units = BTreeMap::new();
                for token in &fields[11..] {
                    let (key, value) = token.split_once('=').ok_or(BillingError::InvalidInput)?;
                    if units.insert(unesc(key)?, num(value)?).is_some() {
                        return Err(BillingError::InvalidInput);
                    }
                }
                let record = UsageRecord {
                    extension_id: unesc(fields[0])?,
                    provider: unesc(fields[1])?,
                    provider_class: ProviderClass::parse(fields[2])?,
                    feature: unesc(fields[3])?,
                    succeeded: flag(fields[4])?,
                    input_tokens: num(fields[5])?,
                    output_tokens: num(fields[6])?,
                    verified_cost_satang: num(fields[7])?,
                    rated_charge_satang: num(fields[8])?,
                    reconciled: flag(fields[9])?,
                    units,
                };
                record.validate()?;
                tenants
                    .get_mut(&tenant_id)
                    .ok_or(BillingError::InvalidInput)?
                    .usage
                    .push(record);
            }
            "eval" => {
                let tenant_id = current.clone().ok_or(BillingError::InvalidInput)?;
                let fields: Vec<&str> = parts.collect();
                if fields.len() != 5 {
                    return Err(BillingError::InvalidInput);
                }
                let record = EvalRecord {
                    extension_id: unesc(fields[0])?,
                    provider: unesc(fields[1])?,
                    provider_class: ProviderClass::parse(fields[2])?,
                    requests: num(fields[3])?,
                    passed: num(fields[4])?,
                };
                record.validate()?;
                tenants
                    .get_mut(&tenant_id)
                    .ok_or(BillingError::InvalidInput)?
                    .evals
                    .push(record);
            }
            "statement" => {
                let tenant_id = current.clone().ok_or(BillingError::InvalidInput)?;
                let fields: Vec<&str> = parts.collect();
                if fields.len() != 4 {
                    return Err(BillingError::InvalidInput);
                }
                let record = StatementRecord {
                    provider: unesc(fields[0])?,
                    provider_class: ProviderClass::parse(fields[1])?,
                    reference: unesc(fields[2])?,
                    total_cost_satang: num(fields[3])?,
                };
                record.validate()?;
                tenants
                    .get_mut(&tenant_id)
                    .ok_or(BillingError::InvalidInput)?
                    .statements
                    .push(record);
            }
            _ => return Err(BillingError::InvalidInput),
        }
    }
    Ok(tenants)
}

pub struct FileStore {
    path: PathBuf,
    tenants: RefCell<BTreeMap<String, TenantData>>,
}

impl FileStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, BillingError> {
        let path = path.as_ref().to_path_buf();
        let tenants = match fs::read_to_string(&path) {
            Ok(text) => parse(&text)?,
            Err(error) if error.kind() == ErrorKind::NotFound => BTreeMap::new(),
            Err(_) => return Err(BillingError::InvalidInput),
        };
        Ok(Self {
            path,
            tenants: RefCell::new(tenants),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn reload(&self) -> Result<(), BillingError> {
        match fs::read_to_string(&self.path) {
            Ok(text) => {
                let tenants = parse(&text)?;
                *self.tenants.borrow_mut() = tenants;
                Ok(())
            }
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(_) => Err(BillingError::InvalidInput),
        }
    }

    fn save(&self) -> Result<(), BillingError> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|_| BillingError::InvalidInput)?;
            }
        }
        let mut tmp = self.path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        fs::write(&tmp, render(&self.tenants.borrow())).map_err(|_| BillingError::InvalidInput)?;
        match fs::rename(&tmp, &self.path) {
            Ok(()) => Ok(()),
            Err(_) => {
                let _ = fs::remove_file(&tmp);
                Err(BillingError::InvalidInput)
            }
        }
    }
}

impl BillingStore for FileStore {
    fn record_usage(
        &mut self,
        tenant_id: &str,
        records: &[UsageRecord],
    ) -> Result<(), BillingError> {
        validate_tenant_id(tenant_id)?;
        for record in records {
            record.validate()?;
        }
        self.reload()?;
        let prior = {
            let mut tenants = self.tenants.borrow_mut();
            let data = tenants.entry(tenant_id.into()).or_default();
            let prior = data.usage.len();
            data.usage.extend(records.iter().cloned());
            prior
        };
        if let Err(error) = self.save() {
            if let Some(data) = self.tenants.borrow_mut().get_mut(tenant_id) {
                data.usage.truncate(prior);
            }
            return Err(error);
        }
        Ok(())
    }

    fn record_evals(
        &mut self,
        tenant_id: &str,
        records: &[EvalRecord],
    ) -> Result<(), BillingError> {
        validate_tenant_id(tenant_id)?;
        for record in records {
            record.validate()?;
        }
        self.reload()?;
        let prior = {
            let mut tenants = self.tenants.borrow_mut();
            let data = tenants.entry(tenant_id.into()).or_default();
            let prior = data.evals.len();
            data.evals.extend(records.iter().cloned());
            prior
        };
        if let Err(error) = self.save() {
            if let Some(data) = self.tenants.borrow_mut().get_mut(tenant_id) {
                data.evals.truncate(prior);
            }
            return Err(error);
        }
        Ok(())
    }

    fn record_statements(
        &mut self,
        tenant_id: &str,
        records: &[StatementRecord],
    ) -> Result<(), BillingError> {
        validate_tenant_id(tenant_id)?;
        for record in records {
            record.validate()?;
        }
        self.reload()?;
        let prior = {
            let mut tenants = self.tenants.borrow_mut();
            let data = tenants.entry(tenant_id.into()).or_default();
            let prior = data.statements.len();
            data.statements.extend(records.iter().cloned());
            prior
        };
        if let Err(error) = self.save() {
            if let Some(data) = self.tenants.borrow_mut().get_mut(tenant_id) {
                data.statements.truncate(prior);
            }
            return Err(error);
        }
        Ok(())
    }

    fn load(
        &self,
        tenant_id: &str,
    ) -> Result<(Vec<UsageRecord>, Vec<EvalRecord>, Vec<StatementRecord>), BillingError> {
        validate_tenant_id(tenant_id)?;
        self.reload()?;
        let tenants = self.tenants.borrow();
        Ok(match tenants.get(tenant_id) {
            Some(data) => (
                data.usage.clone(),
                data.evals.clone(),
                data.statements.clone(),
            ),
            None => (Vec::new(), Vec::new(), Vec::new()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::billing::BillingService;
    use crate::domain::billing::Totals;
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    fn dir(tag: &str) -> PathBuf {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "erpx-ai-billing-{tag}-{}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn clean(dir: &Path) {
        let _ = fs::remove_dir_all(dir);
    }

    fn usage(tokens: i64, cost: i64) -> UsageRecord {
        UsageRecord {
            extension_id: "ext-a".into(),
            provider: "prov-erpx".into(),
            provider_class: ProviderClass::ErpxAi,
            feature: "menu-generation".into(),
            succeeded: true,
            input_tokens: tokens,
            output_tokens: 10,
            units: BTreeMap::from([("images".into(), 2)]),
            verified_cost_satang: cost,
            rated_charge_satang: cost,
            reconciled: true,
        }
    }

    fn eval(requests: i64, passed: i64) -> EvalRecord {
        EvalRecord {
            extension_id: "ext-a".into(),
            provider: "prov-erpx".into(),
            provider_class: ProviderClass::ErpxAi,
            requests,
            passed,
        }
    }

    #[test]
    fn round_trip_survives_reopen_and_matches_memory() {
        let root = dir("roundtrip");
        let file = root.join("billing.txt");
        let records = vec![usage(100, 1_000), usage(10, 400)];
        let evals = vec![eval(10, 8)];
        let mut memory = MemoryStore::new();
        BillingService::record_usage(&mut memory, "tenant-a", &records).unwrap();
        BillingService::record_evals(&mut memory, "tenant-a", &evals).unwrap();
        let mut store = FileStore::open(&file).unwrap();
        BillingService::record_usage(&mut store, "tenant-a", &records).unwrap();
        BillingService::record_evals(&mut store, "tenant-a", &evals).unwrap();
        let reopened = FileStore::open(&file).unwrap();
        assert_eq!(
            BillingService::attribute_tenant(&reopened, "tenant-a").unwrap(),
            BillingService::attribute_tenant(&memory, "tenant-a").unwrap()
        );
        assert_eq!(
            BillingService::attribute_tenant(&reopened, "tenant-a")
                .unwrap()
                .total
                .verified_cost_satang,
            1_400
        );
        clean(&root);
    }

    #[test]
    fn tenants_are_isolated_on_disk() {
        let root = dir("isolated");
        let file = root.join("billing.txt");
        let mut store = FileStore::open(&file).unwrap();
        BillingService::record_usage(&mut store, "tenant-a", &[usage(100, 1_000)]).unwrap();
        BillingService::record_usage(&mut store, "tenant-b", &[usage(7, 2_000)]).unwrap();
        BillingService::record_evals(&mut store, "tenant-a", &[eval(10, 8)]).unwrap();
        let reopened = FileStore::open(&file).unwrap();
        let a = BillingService::attribute_tenant(&reopened, "tenant-a").unwrap();
        let b = BillingService::attribute_tenant(&reopened, "tenant-b").unwrap();
        let unknown = BillingService::attribute_tenant(&reopened, "tenant-unknown").unwrap();
        assert_eq!(a.total.input_tokens, 100);
        assert_eq!(a.total.eval_requests, 10);
        assert_eq!(b.total.input_tokens, 7);
        assert_eq!(b.total.verified_cost_satang, 2_000);
        assert_eq!(b.total.eval_requests, 0);
        assert_eq!(unknown.total, Totals::default());
        clean(&root);
    }

    #[test]
    fn invalid_tenant_creates_no_file() {
        let root = dir("badtenant");
        let file = root.join("billing.txt");
        let mut store = FileStore::open(&file).unwrap();
        for bad in ["", "  ", "a\nb"] {
            assert_eq!(
                BillingService::record_usage(&mut store, bad, &[usage(1, 1)]).unwrap_err(),
                BillingError::InvalidInput
            );
            assert_eq!(
                BillingService::attribute_tenant(&store, bad).unwrap_err(),
                BillingError::InvalidInput
            );
        }
        assert!(!file.exists());
        clean(&root);
    }

    #[test]
    fn corrupt_file_is_rejected_on_open() {
        let root = dir("corrupt");
        let file = root.join("billing.txt");
        fs::create_dir_all(&root).unwrap();
        fs::write(&file, "BADHEADER\ntenant tenant-a\n").unwrap();
        assert_eq!(
            FileStore::open(&file).map(|_| ()).unwrap_err(),
            BillingError::InvalidInput
        );
        fs::write(&file, "ERPXAI1\ntenant tenant-a\nusage garbage\n").unwrap();
        assert_eq!(
            FileStore::open(&file).map(|_| ()).unwrap_err(),
            BillingError::InvalidInput
        );
        fs::write(&file, "ERPXAI1\ntenant tenant-a\nusage ext-a prov-erpx nope f 1 1 1 1 1 1 0\n").unwrap();
        assert_eq!(
            FileStore::open(&file).map(|_| ()).unwrap_err(),
            BillingError::InvalidInput
        );
        clean(&root);
    }

    #[test]
    fn invalid_batch_persists_nothing_across_reopen() {
        let root = dir("badbatch");
        let file = root.join("billing.txt");
        let mut store = FileStore::open(&file).unwrap();
        let mut bad = usage(1, 1);
        bad.input_tokens = -1;
        assert_eq!(
            BillingService::record_usage(&mut store, "tenant-a", &[usage(1, 1), bad]).unwrap_err(),
            BillingError::InvalidInput
        );
        let reopened = FileStore::open(&file).unwrap();
        let out = BillingService::attribute_tenant(&reopened, "tenant-a").unwrap();
        assert_eq!(out.total, Totals::default());
        assert!(out.by_extension_provider.is_empty());
        clean(&root);
    }

    #[test]
    fn same_fixtures_render_identical_bytes() {
        let root_a = dir("bytesa");
        let root_b = dir("bytesb");
        let file_a = root_a.join("billing.txt");
        let file_b = root_b.join("billing.txt");
        for file in [&file_a, &file_b] {
            let mut store = FileStore::open(file).unwrap();
            BillingService::record_usage(&mut store, "tenant-b", &[usage(7, 2_000)]).unwrap();
            BillingService::record_usage(&mut store, "tenant-a", &[usage(100, 1_000)]).unwrap();
            BillingService::record_evals(&mut store, "tenant-a", &[eval(10, 8)]).unwrap();
        }
        assert_eq!(fs::read(&file_a).unwrap(), fs::read(&file_b).unwrap());
        clean(&root_a);
        clean(&root_b);
    }

    #[test]
    fn interleaved_instances_merge_without_lost_updates() {
        let root = dir("merge");
        let file = root.join("billing.txt");
        let mut a = FileStore::open(&file).unwrap();
        let mut b = FileStore::open(&file).unwrap();
        BillingService::record_usage(&mut a, "tenant-a", &[usage(100, 1_000)]).unwrap();
        BillingService::record_usage(&mut b, "tenant-b", &[usage(7, 2_000)]).unwrap();
        BillingService::record_evals(&mut b, "tenant-a", &[eval(10, 8)]).unwrap();
        BillingService::record_usage(&mut a, "tenant-a", &[usage(10, 400)]).unwrap();
        let seen_by_a = BillingService::attribute_tenant(&a, "tenant-b").unwrap();
        assert_eq!(seen_by_a.total.input_tokens, 7);
        assert_eq!(seen_by_a.total.verified_cost_satang, 2_000);
        assert_eq!(seen_by_a.total.eval_requests, 0);
        let reopened = FileStore::open(&file).unwrap();
        let tenant_a = BillingService::attribute_tenant(&reopened, "tenant-a").unwrap();
        let tenant_b = BillingService::attribute_tenant(&reopened, "tenant-b").unwrap();
        assert_eq!(tenant_a.total.requests, 2);
        assert_eq!(tenant_a.total.input_tokens, 110);
        assert_eq!(tenant_a.total.verified_cost_satang, 1_400);
        assert_eq!(tenant_a.total.eval_requests, 10);
        assert_eq!(tenant_b.total.requests, 1);
        assert_eq!(tenant_b.total.input_tokens, 7);
        assert_eq!(tenant_b.total.verified_cost_satang, 2_000);
        assert_eq!(tenant_b.total.eval_requests, 0);
        clean(&root);
    }

    #[test]
    fn corrupt_disk_blocks_write_and_query_until_removed() {
        let root = dir("repair");
        let file = root.join("billing.txt");
        let mut store = FileStore::open(&file).unwrap();
        BillingService::record_usage(&mut store, "tenant-a", &[usage(100, 1_000)]).unwrap();
        fs::write(&file, "ERPXAI1\ntenant tenant-a\nusage garbage\n").unwrap();
        assert_eq!(
            BillingService::record_usage(&mut store, "tenant-a", &[usage(1, 1)]).unwrap_err(),
            BillingError::InvalidInput
        );
        assert_eq!(
            BillingService::attribute_tenant(&store, "tenant-a").unwrap_err(),
            BillingError::InvalidInput
        );
        fs::remove_file(&file).unwrap();
        BillingService::record_usage(&mut store, "tenant-a", &[usage(10, 400)]).unwrap();
        let reopened = FileStore::open(&file).unwrap();
        let out = BillingService::attribute_tenant(&reopened, "tenant-a").unwrap();
        assert_eq!(out.total.requests, 2);
        assert_eq!(out.total.input_tokens, 110);
        assert_eq!(out.total.verified_cost_satang, 1_400);
        clean(&root);
    }

    fn stmt(total: i64) -> StatementRecord {
        StatementRecord {
            provider: "prov-erpx".into(),
            provider_class: ProviderClass::ErpxAi,
            reference: "stmt-2026-11".into(),
            total_cost_satang: total,
        }
    }

    #[test]
    fn statement_round_trip_survives_reopen_and_verifies() {
        let root = dir("stmtroundtrip");
        let file = root.join("billing.txt");
        let records = vec![usage(100, 1_000), usage(10, 400)];
        let mut memory = MemoryStore::new();
        BillingService::record_usage(&mut memory, "tenant-a", &records).unwrap();
        BillingService::record_statements(&mut memory, "tenant-a", &[stmt(1_400)]).unwrap();
        let mut store = FileStore::open(&file).unwrap();
        BillingService::record_usage(&mut store, "tenant-a", &records).unwrap();
        BillingService::record_statements(&mut store, "tenant-a", &[stmt(1_400)]).unwrap();
        let reopened = FileStore::open(&file).unwrap();
        assert_eq!(
            BillingService::attribute_tenant_reconciled(&reopened, "tenant-a").unwrap(),
            BillingService::attribute_tenant_reconciled(&memory, "tenant-a").unwrap()
        );
        let out = BillingService::attribute_tenant_reconciled(&reopened, "tenant-a").unwrap();
        assert_eq!(out.total.verified_cost_satang, 1_400);
        assert_eq!(out.total.rated_charge_satang, 1_400);
        assert_eq!(out.total.unverified_erpx_cost_satang, 0);
        clean(&root);
    }

    #[test]
    fn statements_are_isolated_on_disk() {
        let root = dir("stmtisolated");
        let file = root.join("billing.txt");
        let mut store = FileStore::open(&file).unwrap();
        BillingService::record_usage(&mut store, "tenant-a", &[usage(100, 1_000)]).unwrap();
        BillingService::record_usage(&mut store, "tenant-b", &[usage(7, 1_000)]).unwrap();
        BillingService::record_statements(&mut store, "tenant-a", &[stmt(1_000)]).unwrap();
        let reopened = FileStore::open(&file).unwrap();
        let a = BillingService::attribute_tenant_reconciled(&reopened, "tenant-a").unwrap();
        let b = BillingService::attribute_tenant_reconciled(&reopened, "tenant-b").unwrap();
        assert_eq!(a.total.verified_cost_satang, 1_000);
        assert_eq!(b.total.verified_cost_satang, 0);
        assert_eq!(b.total.unverified_erpx_cost_satang, 1_000);
        clean(&root);
    }

    #[test]
    fn legacy_file_without_statements_loads_as_unreconciled() {
        let root = dir("stmtlegacy");
        let file = root.join("billing.txt");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            &file,
            "ERPXAI1\ntenant tenant-a\nusage ext-a prov-erpx erpx_ai menu-generation 1 100 10 1000 1100 1 1 images=2\n",
        )
        .unwrap();
        let store = FileStore::open(&file).unwrap();
        let flagged = BillingService::attribute_tenant(&store, "tenant-a").unwrap();
        assert_eq!(flagged.total.verified_cost_satang, 1_000);
        let reconciled =
            BillingService::attribute_tenant_reconciled(&store, "tenant-a").unwrap();
        assert_eq!(reconciled.total.verified_cost_satang, 0);
        assert_eq!(reconciled.total.unverified_erpx_cost_satang, 1_000);
        clean(&root);
    }

    #[test]
    fn corrupt_statement_line_is_rejected_on_open() {
        let root = dir("stmtcorrupt");
        let file = root.join("billing.txt");
        fs::create_dir_all(&root).unwrap();
        fs::write(&file, "ERPXAI1\ntenant tenant-a\nstatement garbage\n").unwrap();
        assert_eq!(
            FileStore::open(&file).map(|_| ()).unwrap_err(),
            BillingError::InvalidInput
        );
        fs::write(
            &file,
            "ERPXAI1\ntenant tenant-a\nstatement prov-erpx nope stmt-2026-11 100\n",
        )
        .unwrap();
        assert_eq!(
            FileStore::open(&file).map(|_| ()).unwrap_err(),
            BillingError::InvalidInput
        );
        clean(&root);
    }

    #[test]
    fn invalid_statement_batch_persists_nothing_across_reopen() {
        let root = dir("stmtbadbatch");
        let file = root.join("billing.txt");
        let mut store = FileStore::open(&file).unwrap();
        BillingService::record_usage(&mut store, "tenant-a", &[usage(100, 1_000)]).unwrap();
        assert_eq!(
            BillingService::record_statements(&mut store, "tenant-a", &[stmt(1_000), stmt(-1)])
                .unwrap_err(),
            BillingError::InvalidInput
        );
        let reopened = FileStore::open(&file).unwrap();
        let out = BillingService::attribute_tenant_reconciled(&reopened, "tenant-a").unwrap();
        assert_eq!(out.total.verified_cost_satang, 0);
        assert_eq!(out.total.unverified_erpx_cost_satang, 1_000);
        clean(&root);
    }

    #[test]
    fn statement_from_second_instance_reconciles_after_reopen() {
        let root = dir("stmtmerge");
        let file = root.join("billing.txt");
        let mut a = FileStore::open(&file).unwrap();
        let mut b = FileStore::open(&file).unwrap();
        BillingService::record_usage(&mut a, "tenant-a", &[usage(100, 1_000)]).unwrap();
        BillingService::record_statements(&mut b, "tenant-a", &[stmt(1_000)]).unwrap();
        let reopened = FileStore::open(&file).unwrap();
        let out = BillingService::attribute_tenant_reconciled(&reopened, "tenant-a").unwrap();
        assert_eq!(out.total.requests, 1);
        assert_eq!(out.total.verified_cost_satang, 1_000);
        clean(&root);
    }
}

//! Bounded portable build exchange. No caller-supplied path, no owner write.
use super::{Server, only};
use serde_json::{Map, Value, json};

const MAX_BACKUP: usize = 2_000_000;
const CHUNK: usize = 2048;
#[derive(Default)]
pub struct Upload {
    buffer: String,
    id: u64,
    complete: bool,
}
impl Upload {
    fn add(&mut self, a: &Map<String, Value>) -> Result<Value, String> {
        if !only(a, &["upload_id", "offset", "chunk", "complete"]) {
            return Err("Unknown backup transfer field.".into());
        }
        let chunk = a
            .get("chunk")
            .and_then(Value::as_str)
            .filter(|s| s.len() <= CHUNK)
            .ok_or("Chunk must contain at most 2048 UTF-8 bytes.")?;
        let offset = a
            .get("offset")
            .and_then(Value::as_u64)
            .ok_or("Expected byte offset.")? as usize;
        let complete = a
            .get("complete")
            .and_then(Value::as_bool)
            .ok_or("Expected complete boolean.")?;
        if a.get("upload_id").is_none() {
            if offset != 0 {
                return Err("A new upload starts at offset 0.".into());
            }
            self.id = self
                .id
                .checked_add(1)
                .ok_or("Backup upload sequence exhausted.")?;
            self.buffer.clear();
            self.complete = false;
        } else if a.get("upload_id").and_then(Value::as_str) != Some(&format!("backup-{}", self.id))
            || self.complete
            || self.id == 0
        {
            return Err("Unknown or closed upload; begin a new one.".into());
        }
        if offset != self.buffer.len() || self.buffer.len() + chunk.len() > MAX_BACKUP {
            return Err("Wrong byte offset or backup exceeds native 2 MB limit.".into());
        }
        self.buffer.push_str(chunk);
        if complete {
            let v: Value =
                serde_json::from_str(&self.buffer).map_err(|_| "Backup is not valid JSON.")?;
            if !v.is_object() {
                return Err("Expected native backup object.".into());
            }
            self.complete = true;
        }
        Ok(
            json!({"upload_id":format!("backup-{}",self.id),"next_offset":self.buffer.len(),"complete":self.complete,"note":"Session-local staged content; no saved build changed."}),
        )
    }
    pub fn expand(&self, a: &Value) -> Result<Value, String> {
        let mut a = a.clone();
        if let Some(ops) = a["ops"].as_array_mut() {
            for op in ops {
                if op["op"] == "import_native_backup" && op.get("backup_id").is_some() {
                    if op.as_object().is_none_or(|o| o.len() != 2)
                        || !self.complete
                        || op["backup_id"].as_str() != Some(&format!("backup-{}", self.id))
                    {
                        return Err("Invalid or incomplete staged backup upload.".into());
                    }
                    let content: Value =
                        serde_json::from_str(&self.buffer).map_err(|_| "Invalid staged JSON.")?;
                    *op = json!({"op":"import_native_backup","backup":content});
                }
            }
        }
        Ok(a)
    }
}
impl Server {
    pub fn stage_native_backup(&mut self, a: &Map<String, Value>) -> Result<Value, String> {
        self.backup_upload.add(a)
    }
    pub fn get_native_backup(&self, a: &Map<String, Value>) -> Result<Value, String> {
        if !only(a, &["build_id", "lifecycle_sha", "offset"]) {
            return Err("Unknown backup read field.".into());
        }
        let id = a
            .get("build_id")
            .and_then(Value::as_i64)
            .filter(|i| *i >= 0)
            .ok_or("Expected explicit build_id.")?;
        let offset = a.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
        let store = self.open_read_store()?;
        let pin = builds::proposal_lifecycle::state_sha(&store, id).map_err(|e| e.to_string())?;
        if a.get("lifecycle_sha").and_then(Value::as_str) != Some(pin.as_str()) {
            return Err("Build state changed or unpinned; re-read get_build lifecycle_sha.".into());
        }
        let bytes = store.export_backup(id).map_err(|e| e.to_string())?;
        // Recheck after export so a concurrent write cannot create mixed pages.
        if builds::proposal_lifecycle::state_sha(&store, id).map_err(|e| e.to_string())? != pin {
            return Err("Build changed during backup read.".into());
        }
        let s = std::str::from_utf8(&bytes).map_err(|_| "Native backup was not UTF-8.")?;
        if offset > s.len() || !s.is_char_boundary(offset) {
            return Err("Invalid UTF-8 byte offset.".into());
        }
        let mut end = (offset + CHUNK).min(s.len());
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        Ok(
            json!({"build_id":id,"lifecycle_sha":pin,"offset":offset,"next_offset":end,"total_bytes":s.len(),"complete":end==s.len(),"chunk":&s[offset..end]}),
        )
    }
}
/// Outbound status omits bulk backup content (the pinned reviewed file keeps it).
pub fn summary(doc: &Value) -> Value {
    let mut doc = doc.clone();
    if let Some(ops) = doc["ops"].as_array_mut() {
        for op in ops {
            if op["op"] == "import_native_backup" {
                let name = op["backup"]["profile"]["name"].clone();
                let bytes = op["backup"].to_string().len();
                *op = json!({"op":"import_native_backup","build_name":name,"backup_bytes":bytes});
            }
        }
    }
    doc
}

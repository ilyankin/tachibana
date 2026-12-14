//! Full, local reader snapshots. A row is a SHA-256 digest, a tab and compact JSON.
//! Only the header and one tap need to be in memory. Ordered arrays keep every rank and duplicate.

use crate::{Error, contract::DictionaryInfo, importer::hex_digest};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::HashMap, io::Write};

fn invalid(reason: &str) -> Error {
    Error::InvalidStore(format!("reader parity: {reason}"))
}

// A FormOf link can refer back to an entry outside its immediate parent. Resolve source locations
// before rewriting the IDs so that a repeated reference cannot silently change its bank or row.
fn locations(value: &Value, rows: &mut HashMap<(String, i64), Value>) -> Result<(), Error> {
    match value {
        Value::Array(items) => {
            for item in items {
                locations(item, rows)?;
            }
        }
        Value::Object(fields) => {
            if let (Some(entry), Some(source)) = (fields.get("entry"), fields.get("source")) {
                let snapshot = entry["snapshot_id"]
                    .as_str()
                    .ok_or_else(|| invalid("missing snapshot"))?;
                let id = entry["entry_id"]
                    .as_i64()
                    .ok_or_else(|| invalid("missing entry"))?;
                if source["bank"].as_u64().is_none() || source["row"].as_u64().is_none() {
                    return Err(invalid("missing source location"));
                }
                if rows
                    .insert((snapshot.to_owned(), id), source.clone())
                    .is_some_and(|old| old != *source)
                {
                    return Err(invalid("one entry points to different rows"));
                }
            }
            for item in fields.values() {
                locations(item, rows)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Replace per-installation UUIDs by slots in the ordered dictionary manifest, and SQLite IDs by
/// archive locations. Apply to one serialized host response. Compare manifests before comparing slots.
pub fn canonicalize(mut value: Value, dictionaries: &[DictionaryInfo]) -> Result<Value, Error> {
    fn rewrite(
        value: &mut Value,
        dictionaries: &[DictionaryInfo],
        rows: &HashMap<(String, i64), Value>,
    ) -> Result<(), Error> {
        match value {
            Value::Array(items) => {
                for item in items {
                    rewrite(item, dictionaries, rows)?;
                }
            }
            Value::Object(fields) => {
                if let Some(snapshot) = fields.get("snapshot_id") {
                    let slot = dictionaries
                        .iter()
                        .position(|d| snapshot == &d.snapshot_id)
                        .ok_or_else(|| invalid("snapshot outside pinned session"))?;
                    let dict = &dictionaries[slot];
                    if let Some(id) = fields.get_mut("dictionary_id") {
                        if *id != dict.dictionary_id {
                            return Err(invalid("dictionary and snapshot disagree"));
                        }
                        *id = Value::from(slot);
                    }
                    if let Some(id) = fields.get_mut("entry_id") {
                        let key = (
                            dict.snapshot_id.clone(),
                            id.as_i64().ok_or_else(|| invalid("invalid entry"))?,
                        );
                        *id = rows
                            .get(&key)
                            .ok_or_else(|| invalid("unresolved entry reference"))?
                            .clone();
                    }
                    fields.insert("snapshot_id".into(), Value::from(slot));
                }
                for item in fields.values_mut() {
                    rewrite(item, dictionaries, rows)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    if let Some(fields) = value.as_object_mut() {
        fields.remove("request_id");
    }
    let mut rows = HashMap::new();
    locations(&value, &mut rows)?;
    rewrite(&mut value, dictionaries, &rows)?;
    value.sort_all_objects();
    Ok(value)
}

pub(super) fn write_row(out: &mut dyn Write, mut value: Value) -> Result<(), Error> {
    value.sort_all_objects();
    let bytes = serde_json::to_vec(&value).map_err(|e| invalid(&e.to_string()))?;
    write!(out, "{}\t", hex_digest(&Sha256::digest(&bytes)))?;
    out.write_all(&bytes)?;
    out.write_all(b"\n")?;
    Ok(())
}

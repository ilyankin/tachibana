use crate::{
    Error, ImportOptions, Metadata,
    model::{SourceLocation, TermEntry},
};
use serde_json::value::RawValue;
use std::{
    collections::HashSet,
    io::{Read, Seek},
};
use zip::ZipArchive;

pub(crate) enum ArchiveItem {
    Entry {
        location: SourceLocation,
        record: TermEntry,
    },
    Resource {
        path: String,
        bytes: Vec<u8>,
    },
}

pub(crate) struct ArchiveSummary {
    pub metadata: Metadata,
    pub entries: u64,
    pub form_of: u64,
    pub resources: u64,
    pub uninterpreted_banks: Vec<String>,
}

pub(crate) fn read_archive(
    reader: impl Read + Seek,
    mut accept: impl FnMut(SourceLocation, TermEntry) -> Result<(), Error>,
) -> Result<Metadata, Error> {
    Ok(visit_archive(reader, &ImportOptions::default(), |item| {
        if let ArchiveItem::Entry { location, record } = item {
            accept(location, record)?;
        }
        Ok(())
    })?
    .metadata)
}

/// Reads each file once, checks actual decoded bytes, and emits bounded records/files.
pub(crate) fn visit_archive(
    reader: impl Read + Seek,
    options: &ImportOptions,
    mut accept: impl FnMut(ArchiveItem) -> Result<(), Error>,
) -> Result<ArchiveSummary, Error> {
    options.cancellation.check()?;
    let mut archive = ZipArchive::new(reader).map_err(Error::Zip)?;
    if archive.len() > options.limits.max_files {
        return Err(Error::LimitExceeded {
            what: "ZIP files",
            limit: options.limits.max_files as u64,
        });
    }
    let mut seen = HashSet::new();
    let mut names = Vec::new();
    for index in 0..archive.len() {
        options.cancellation.check()?;
        let file = archive.by_index(index).map_err(Error::Zip)?;
        let name = file.name().map_err(Error::Zip)?.into_owned();
        validate_path(name.trim_end_matches('/'))?;
        if !seen.insert(name.trim_end_matches('/').to_owned()) {
            return Err(Error::InvalidArchive(format!("duplicate path: {name}")));
        }
        if file
            .unix_mode()
            .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(Error::InvalidArchive(format!("symlink: {name}")));
        }
        if !file.is_dir() {
            names.push(name);
        }
    }
    let mut total = 0;
    let bytes = read_file(&mut archive, "index.json", options, &mut total)?;
    let metadata: Metadata = serde_json::from_slice(&bytes).map_err(|source| Error::Json {
        file: "index.json".into(),
        source,
    })?;
    if metadata.format() != 3 {
        return Err(Error::UnsupportedFormat(metadata.format()));
    }

    let mut banks = Vec::new();
    let mut resources = Vec::new();
    for name in names {
        if name == "index.json" {
            continue;
        }
        if let Some(number) = bank_number(&name)? {
            banks.push((number, name));
        } else {
            resources.push(name);
        }
    }
    banks.sort();
    resources.sort();
    if banks.is_empty() {
        return Err(Error::MissingTermBanks);
    }
    let mut entries = 0;
    let mut form_of = 0;
    for (bank, name) in banks {
        let bytes = read_file(&mut archive, &name, options, &mut total)?;
        let rows: Vec<Box<RawValue>> =
            serde_json::from_slice(&bytes).map_err(|source| Error::Json {
                file: name.clone(),
                source,
            })?;
        for (index, raw) in rows.into_iter().enumerate() {
            options.cancellation.check()?;
            if entries >= options.limits.max_entries {
                return Err(Error::LimitExceeded {
                    what: "entries",
                    limit: options.limits.max_entries,
                });
            }
            if raw.get().len() > options.limits.max_row_bytes {
                return Err(Error::LimitExceeded {
                    what: "row bytes",
                    limit: options.limits.max_row_bytes as u64,
                });
            }
            let location = SourceLocation {
                bank,
                row: index + 1,
            };
            let record: TermEntry = serde_json::from_str(raw.get())
                .map_err(|source| Error::InvalidEntry { location, source })?;
            entries += 1;
            form_of += record.form_of().count() as u64;
            accept(ArchiveItem::Entry { location, record })?;
        }
    }
    let mut uninterpreted_banks = Vec::new();
    let resource_count = resources.len() as u64;
    for path in resources {
        if path.ends_with(".json") && path.contains("_bank_") {
            uninterpreted_banks.push(path.clone());
        }
        let bytes = read_file(&mut archive, &path, options, &mut total)?;
        accept(ArchiveItem::Resource { path, bytes })?;
    }
    options.cancellation.check()?;
    Ok(ArchiveSummary {
        metadata,
        entries,
        form_of,
        resources: resource_count,
        uninterpreted_banks,
    })
}

pub(crate) fn validate_path(name: &str) -> Result<(), Error> {
    if name.is_empty()
        || name.contains('\\')
        || name.contains(':')
        || name
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return Err(Error::InvalidArchive(format!(
            "unsafe resource path: {name}"
        )));
    }
    Ok(())
}

fn bank_number(name: &str) -> Result<Option<u64>, Error> {
    let Some(suffix) = name
        .strip_prefix("term_bank_")
        .and_then(|s| s.strip_suffix(".json"))
    else {
        return Ok(None);
    };
    if suffix.is_empty() || !suffix.bytes().all(|byte| byte.is_ascii_digit()) {
        return Ok(None);
    }
    let number = suffix
        .parse::<u64>()
        .map_err(|_| Error::InvalidArchive(format!("bank number overflow: {name}")))?;
    if number == 0 || number.to_string() != suffix {
        return Err(Error::InvalidArchive(format!(
            "noncanonical bank name: {name}"
        )));
    }
    Ok(Some(number))
}

pub(crate) fn read_file<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    name: &str,
    options: &ImportOptions,
    total: &mut u64,
) -> Result<Vec<u8>, Error> {
    options.cancellation.check()?;
    let mut file = archive.by_name(name).map_err(Error::Zip)?;
    if file.size() > options.limits.max_file_bytes {
        return Err(Error::LimitExceeded {
            what: "file bytes",
            limit: options.limits.max_file_bytes,
        });
    }
    let mut bytes = Vec::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        options.cancellation.check()?;
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        if bytes.len() as u64 + count as u64 > options.limits.max_file_bytes {
            return Err(Error::LimitExceeded {
                what: "file bytes",
                limit: options.limits.max_file_bytes,
            });
        }
        if count as u64 > options.limits.max_total_bytes.saturating_sub(*total) {
            return Err(Error::LimitExceeded {
                what: "decoded bytes",
                limit: options.limits.max_total_bytes,
            });
        }
        *total += count as u64;
        bytes.extend_from_slice(&buffer[..count]);
    }
    Ok(bytes)
}

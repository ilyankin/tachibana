use jp_dictionary::{
    Error,
    contract::{ContractError, ContractErrorCode},
};
use std::assert_matches;
use std::io;

fn code(error: Error) -> ContractErrorCode {
    ContractError::from(error).code
}

#[test]
fn archive_problems_map_to_invalid_archive() {
    assert_eq!(
        code(Error::InvalidArchive("x".into())),
        ContractErrorCode::InvalidArchive
    );
    assert_eq!(
        code(Error::MissingTermBanks),
        ContractErrorCode::InvalidArchive
    );
    assert_eq!(
        code(Error::InvalidMeta {
            file: "term_meta_bank_1.json".into(),
            row: 3,
            message: "x".into()
        }),
        ContractErrorCode::InvalidArchive
    );
    // `ZipError` is opaque, so the error comes from reading something that is not a ZIP.
    let broken =
        jp_dictionary::YomitanArchive::from_reader(io::Cursor::new(b"not a ZIP")).unwrap_err();
    assert_matches!(broken, Error::Zip(_));
    assert_eq!(code(broken), ContractErrorCode::InvalidArchive);
}

#[test]
fn format_and_limit_errors_have_their_own_codes() {
    assert_eq!(
        code(Error::UnsupportedFormat(2)),
        ContractErrorCode::UnsupportedFormat
    );
    assert_eq!(
        code(Error::LimitExceeded {
            what: "entries",
            limit: 1
        }),
        ContractErrorCode::LimitExceeded
    );
    assert_eq!(
        code(Error::InvalidArgument("dictionary title cannot be empty")),
        ContractErrorCode::InvalidArgument
    );
}

#[test]
fn a_full_disk_is_distinguished_from_other_io_errors() {
    assert_eq!(
        code(Error::Io(io::Error::from(io::ErrorKind::StorageFull))),
        ContractErrorCode::DiskFull
    );
    assert_eq!(
        code(Error::Io(io::Error::from(io::ErrorKind::NotFound))),
        ContractErrorCode::Io
    );
}

#[test]
fn sqlite_full_is_disk_full_but_other_storage_errors_keep_their_code() {
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    connection
        .execute_batch("PRAGMA max_page_count = 2; CREATE TABLE contents (data BLOB);")
        .unwrap();
    let error = connection
        .execute("INSERT INTO contents VALUES (zeroblob(65536))", [])
        .unwrap_err();
    assert_eq!(
        error.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DiskFull)
    );
    let error = ContractError::from(Error::Storage(Box::new(error)));
    assert_eq!(error.code, ContractErrorCode::DiskFull);
    assert!(error.message.contains("full"));
    assert_eq!(
        code(Error::Storage(Box::new(rusqlite::Error::InvalidQuery))),
        ContractErrorCode::Storage
    );
}

#[test]
fn malformed_archive_json_is_an_invalid_archive_and_a_damaged_store_corrupt_data() {
    let source = serde_json::from_str::<serde_json::Value>("[").unwrap_err();
    assert_eq!(
        code(Error::Json {
            file: "index.json".into(),
            source
        }),
        ContractErrorCode::InvalidArchive
    );
    assert_eq!(
        code(Error::InvalidStore("x".into())),
        ContractErrorCode::CorruptData
    );
}

#[test]
fn sqlite_corruption_codes_are_corrupt_data() {
    for sqlite_code in [rusqlite::ffi::SQLITE_CORRUPT, rusqlite::ffi::SQLITE_NOTADB] {
        let source = rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(sqlite_code), None);
        let error = ContractError::from(Error::Storage(Box::new(source)));
        assert_eq!(error.code, ContractErrorCode::CorruptData);
    }
}

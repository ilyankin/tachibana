use jp_dictionary::{
    Error,
    contract::{ContractError, ContractErrorCode},
};
use std::io;

fn code(error: Error) -> ContractErrorCode {
    ContractError::from_engine(None, error).code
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
    assert_eq!(
        code(Error::Zip(zip::result::ZipError::InvalidArchive(
            "broken".into()
        ))),
        ContractErrorCode::InvalidArchive
    );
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
fn store_corruption_keeps_the_corrupt_data_code() {
    assert_eq!(
        code(Error::InvalidStore("x".into())),
        ContractErrorCode::CorruptData
    );
    assert_eq!(
        code(Error::UnsupportedStorageVersion {
            kind: "snapshot",
            version: 9
        }),
        ContractErrorCode::CorruptData
    );
}

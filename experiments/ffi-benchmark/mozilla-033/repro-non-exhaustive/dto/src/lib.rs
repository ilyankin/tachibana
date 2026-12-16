#![forbid(unsafe_code)]

uniffi::setup_scaffolding!();

#[derive(Debug, Clone, uniffi::Record)]
#[non_exhaustive]
pub struct SampleDto {
    pub id: u64,
}

#[uniffi::export]
pub fn echo_dto(dto: SampleDto) -> SampleDto {
    dto
}

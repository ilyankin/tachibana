#![forbid(unsafe_code)]
use tachibana::contract::*;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args_os().nth(1).ok_or("missing fixture store")?;
    let reader = HostEngine::open(path, &Default::default())?.session()?;
    let tap = ResolveRequest::new(9, "猫", 0, CoordinateUnit::Utf8Bytes);
    let op = Default::default();
    let mut retained = 0;
    for _ in 0..MAX_RESOLUTIONS {
        let response = reader.resolve(&tap, &op)?;
        assert_eq!(response.words.len(), 1);
        retained += serde_json::to_vec(&response)?.len();
    }
    assert_eq!(
        reader.resolve(&tap, &op).unwrap_err().code,
        ContractErrorCode::ResolutionCapacity
    );
    let eager = reader.lookup_cards(&tap, &op)?;
    println!(
        "JSON bytes for {MAX_RESOLUTIONS} retained decisions {retained}, eager {}",
        serde_json::to_vec(&eager)?.len()
    );
    Ok(())
}

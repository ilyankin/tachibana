import Foundation
import Darwin

let reader = try Reader(path: CommandLine.arguments[1])
let op = Operation()
let tap = ResolveRequest(schemaVersion: 2, requestId: .max, text: "🍡生", position: 2, unit: .utf16CodeUnits)
precondition(tap.context == nil && tap.maxWords == nil && tap.ruby.isEmpty)
let selected = try reader.resolve(request: tap, op: op)
precondition(selected.requestId == .max && selected.decision.resolvedPosition.utf8 == 4)
precondition(selected.decision.highlight?.utf16 == Span(start: 2, end: 3))
precondition(selected.words.count == 2)
let eager = try reader.lookupWords(request: tap, op: op)
precondition(eager.decision == selected.decision)
let id = selected.words[1].id
let load = LoadSelectedRequest(schemaVersion: 2, requestId: 8, resolutionId: selected.resolutionId, wordIds: [id, id])
let subset = try reader.loadSelected(request: load, op: op)
precondition(subset.words.count == 1 && subset.words[0].details == eager.words[1] && subset.words[0].id == id)
try reader.releaseResolution(id: selected.resolutionId)
do {
    _ = try reader.loadSelected(request: load, op: op)
    fatalError("released handle remained usable")
} catch Failure.Host(let code, let requestId) {
    precondition(code == .staleResolution && requestId == 8)
}
op.cancel()
do {
    _ = try reader.resolve(request: tap, op: op)
    fatalError("pre-cancelled call succeeded")
} catch Failure.Host(let code, let requestId) {
    precondition(code == .cancelled && requestId == UInt64.max)
}
let again = try reader.lookupWords(request: tap, op: Operation())
precondition(again == eager)
let stress = ResolveRequest(schemaVersion: 2, requestId: 9, text: "猫", position: 0, unit: .utf8Bytes)
let batch = try reader.lookupWords(request: stress, op: Operation())
precondition(batch.words.count == 1 && batch.words[0].sections[0].articles.count == 16)
let buffer = FfiConverterTypeLookupWordsResponse_lower(batch)
let bytes = buffer.len
let roundTrip = try FfiConverterTypeLookupWordsResponse_lift(buffer)
precondition(roundTrip == batch)
// Estimate live allocations from the difference across release, keeping the same ID array.
func allocatedBytes() -> Int {
    var stats = malloc_statistics_t()
    malloc_zone_statistics(nil, &stats)
    return Int(stats.size_in_use)
}
let handles = try (0..<32).map { _ in try reader.resolve(request: stress, op: Operation()).resolutionId }
let held = allocatedBytes()
for handle in handles { try reader.releaseResolution(id: handle) }
let released = withExtendedLifetime(handles) { allocatedBytes() }
print("Swift OK, eager bytes", bytes, "live allocation delta", held - released)

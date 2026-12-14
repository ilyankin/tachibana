import uniffi.reader_smoke.Failure
import uniffi.reader_smoke.Operation
import uniffi.reader_smoke.Reader
import uniffi.tachibana.*

fun main(args: Array<String>) {
    val reader = Reader(args.single())
    val op = Operation()
    val tap = ResolveRequest(2u, ULong.MAX_VALUE, "🍡生", 2u, CoordinateUnit.UTF16_CODE_UNITS)
    check(tap.context == null && tap.maxWords == null && tap.ruby.isEmpty())
    val selected = reader.resolve(tap, op)
    check(selected.requestId == ULong.MAX_VALUE && selected.decision.resolvedPosition.utf8 == 4u)
    check(selected.decision.highlight?.utf16 == Span(2u, 3u))
    check(selected.words.size == 2)
    val eager = reader.lookupWords(tap, op)
    check(eager.decision == selected.decision)
    val word = selected.words.last()
    val load = LoadSelectedRequest(2u, 8uL, selected.resolutionId, listOf(word.id, word.id))
    val subset = reader.loadSelected(load, op)
    check(subset.words.single().details == eager.words.last())
    check(subset.words.single().id == word.id)
    reader.releaseResolution(selected.resolutionId)
    try {
        reader.loadSelected(load, op)
        error("released handle remained usable")
    } catch (e: Failure.Host) {
        check(e.code == ContractErrorCode.STALE_RESOLUTION && e.requestId == 8uL)
    }
    op.cancel()
    try {
        reader.resolve(tap, op)
        error("pre-cancelled call succeeded")
    } catch (e: Failure.Host) {
        check(e.code == ContractErrorCode.CANCELLED && e.requestId == ULong.MAX_VALUE)
    }
    check(reader.lookupWords(tap, Operation()) == eager)
    val stress = tap.copy(text = "猫", position = 0u)
    val batch = reader.lookupWords(stress, Operation())
    check(batch.words.single().sections.single().articles.size == 16)
    val buffer = FfiConverterTypeLookupWordsResponse.lower(batch)
    val bytes = buffer.len
    check(FfiConverterTypeLookupWordsResponse.lift(buffer) == batch)
    val handles = List(32) { reader.resolve(stress, Operation()).resolutionId }
    for (handle in handles) reader.releaseResolution(handle)
    println("Kotlin OK, eager bytes $bytes")
}

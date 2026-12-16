package io.github.ilyankin.tachibana

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Job
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext
import uniffi.tachibana.ContractErrorCode
import uniffi.tachibana.InstallConflict
import uniffi.tachibana_ffi.FfiException

/**
 * Structured error returned by the Tachibana dictionary engine, catalog, or host contract.
 */
public class TachibanaException(
    public val code: ContractErrorCode,
    public val detail: String,
    public val requestId: ULong? = null,
    public val conflict: InstallConflict? = null,
    cause: Throwable? = null,
) : Exception(
    if (requestId != null) "[$code req=$requestId] $detail" else "[$code] $detail",
    cause,
)

/**
 * Thrown when Sudachi is requested against a native binary built without the `sudachi` Cargo feature.
 */
public class SudachiUnavailableException(
    public val detail: String,
    cause: Throwable? = null,
) : Exception(detail, cause)

internal inline fun <T> mapFfiErrors(block: () -> T): T = try {
    block()
} catch (err: FfiException.Host) {
    throw TachibanaException(
        code = err.code,
        detail = err.detail,
        requestId = err.requestId,
        conflict = err.conflict,
        cause = err,
    )
} catch (err: FfiException.SudachiUnavailable) {
    throw SudachiUnavailableException(detail = err.detail, cause = err)
}

internal suspend fun <T> runCancellable(
    dispatcher: CoroutineDispatcher,
    onCancel: () -> Unit,
    block: () -> T,
): T = withContext(dispatcher) {
    val handle = coroutineContext[Job]?.invokeOnCompletion { cause ->
        if (cause is CancellationException) {
            onCancel()
        }
    }
    try {
        mapFfiErrors(block)
    } catch (err: TachibanaException) {
        if (err.code == ContractErrorCode.CANCELLED) {
            coroutineContext.ensureActive()
        }
        throw err
    } finally {
        handle?.dispose()
    }
}

package io.github.ilyankin.tachibana

import kotlin.concurrent.atomics.AtomicBoolean
import kotlin.concurrent.atomics.AtomicInt
import kotlin.concurrent.atomics.ExperimentalAtomicApi
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.mapNotNull
import kotlinx.coroutines.flow.takeWhile
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import uniffi.tachibana.AnalyzeTextResponse
import uniffi.tachibana.CoordinateUnit
import uniffi.tachibana.HostFrequency
import uniffi.tachibana.InstalledDictionary
import uniffi.tachibana.LookupWordsResponse

/** Settings for one installation. The caller retains ownership of [sudachi]. */
public class TachibanaOptions(
    public val frequency: HostFrequency = HostFrequency.Off,
    public val sudachi: TachibanaSudachi? = null,
    public val dispatcher: CoroutineDispatcher = TachibanaIoDispatcher,
)

/** One owner plus a reference per operation. Closing stops admission without waiting for callbacks. */
@OptIn(ExperimentalAtomicApi::class)
private class Lifetime(private val dispose: () -> Unit) {
    private val closed = AtomicBoolean(false)
    private val references = AtomicInt(1)

    fun retain() {
        check(tryRetain()) { "Tachibana is closed" }
    }

    fun tryRetain(): Boolean {
        while (true) {
            val count = references.load()
            if (count == 0 || closed.load()) return false
            if (references.compareAndSet(count, count + 1)) return true
        }
    }

    fun release() {
        if (references.fetchAndAdd(-1) == 1) dispose()
    }

    fun close() {
        if (!closed.exchange(true)) release()
    }
}

/**
 * Reusable dictionary client. Share one instance per directory. Reads pin a consistent set of
 * dictionaries, including across concurrent imports. Changes through [dictionaries] apply to the next read.
 */
public class Tachibana private constructor(
    private val catalog: TachibanaCatalog,
    private val engine: TachibanaEngine,
) : AutoCloseable {
    private class Snapshot(val session: TachibanaSession) {
        val lifetime = Lifetime(session::close)
    }

    // A version avoids retaining dictionary lists or running a background collector. Null ends observation.
    private val version = MutableStateFlow<Long?>(0)
    private val mutex = Mutex()
    private var current: Snapshot? = null
    private val lifetime = Lifetime {
        // The final reference is gone, so no other operation can be using the mutex.
        catalog.use { engine.use { current?.lifetime?.close() } }
    }

    public val dictionaries: TachibanaDictionaries = TachibanaDictionaries(this)

    private suspend inline fun <T> operation(block: () -> T): T {
        lifetime.retain()
        try {
            return block()
        } finally {
            lifetime.release()
        }
    }

    private suspend fun <T> read(block: suspend (TachibanaSession) -> T): T = operation {
        val snapshot = mutex.withLock {
            val active = current ?: Snapshot(engine.session()).also { current = it }
            active.lifetime.retain()
            active
        }
        try {
            block(snapshot.session)
        } finally {
            snapshot.lifetime.release()
        }
    }

    private suspend fun invalidate() {
        val old = mutex.withLock { current.also { current = null } }
        old?.lifetime?.close()
        version.update { it?.plus(1) }
    }

    internal fun observeCatalog(): Flow<List<InstalledDictionary>> =
        version.takeWhile { it != null }.mapNotNull {
            if (!lifetime.tryRetain()) return@mapNotNull null
            try {
                catalog.list()
            } finally {
                lifetime.release()
            }
        }.distinctUntilChanged()

    internal suspend fun <T> accessCatalog(
        mutate: Boolean,
        block: suspend TachibanaCatalog.() -> T,
    ): T = operation {
        try {
            catalog.block()
        } finally {
            // Cancellation or a failing progress callback can arrive after SQLite committed.
            if (mutate) withContext(NonCancellable) { invalidate() }
        }
    }

    /** Discards the cached session after changes made outside this client. */
    public suspend fun refresh(): Unit = operation { invalidate() }

    /** Pins one dictionary version for all calls in [block]. Do not retain the reader. */
    public suspend fun <T> withReader(block: suspend (TachibanaReader) -> T): T = read {
        val reader = TachibanaReader(it)
        try {
            block(reader)
        } finally {
            reader.expire()
        }
    }

    /** Looks up a Kotlin string index and loads all selected words in one native call. */
    public suspend fun lookupWords(
        text: String,
        position: Int,
        options: ResolveOptions = defaultOptions,
        unit: CoordinateUnit = CoordinateUnit.UTF16_CODE_UNITS,
    ): LookupWordsResponse = read { it.lookupWords(text, position, options, unit) }

    /** Keeps the selection and its session alive until [block] finishes. */
    public suspend fun <T> withResolution(
        text: String,
        position: Int,
        options: ResolveOptions = defaultOptions,
        unit: CoordinateUnit = CoordinateUnit.UTF16_CODE_UNITS,
        block: suspend (ResolutionHandle) -> T,
    ): T = read { it.withResolution(text, position, options, unit, block) }

    public suspend fun analyzeText(text: String): AnalyzeTextResponse = read { it.analyzeText(text) }

    /** Rejects new operations. Active operations release their resources when they finish. */
    override fun close() {
        lifetime.close()
        version.value = null
    }

    public companion object {
        /** Opens or initializes [directory]. The first read opens the SQLite readers. */
        public suspend fun open(
            directory: String,
            options: TachibanaOptions = TachibanaOptions(),
        ): Tachibana {
            val catalog = TachibanaCatalog.open(directory, options.dispatcher)
            try {
                val engine = TachibanaEngine.open(directory, options.frequency, options.sudachi, options.dispatcher)
                return Tachibana(catalog, engine)
            } catch (failure: Throwable) {
                catalog.close()
                throw failure
            }
        }
    }
}

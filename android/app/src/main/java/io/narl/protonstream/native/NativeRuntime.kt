package io.narl.protonstream.native

import android.content.Context
import io.narl.protonstream.settings.SettingsStore
import java.io.File
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import uniffi.pstr_android.AndroidEngine
import uniffi.pstr_android.AndroidPaths
import uniffi.pstr_android.PaletteRecord

/** Process-wide owner of the Rust engine; records and decrypted media remain app-private. */
object NativeRuntime {
    private lateinit var appContext: Context
    @Volatile private var instance: AndroidEngine? = null
    @Volatile private var fileReading: FileReadingPolicy? = null

    /**
     * Whether Android's certificate verifier came up.
     *
     * False means every HTTPS request will fail validation, which otherwise
     * surfaces much later as an unexplained certificate error against a share.
     */
    @Volatile var tlsReady: Boolean = false
        private set

    fun initialize(context: Context) {
        System.loadLibrary("pstr_android")
        tlsReady = initTls(context)
        appContext = context.applicationContext
    }

    /** Initializes Android's certificate verifier before Proton networking. */
    private external fun initTls(context: Context): Boolean

    suspend fun engine(): AndroidEngine = withContext(Dispatchers.IO) {
        instance ?: synchronized(this@NativeRuntime) {
            instance ?: createEngine().also { instance = it }
        }
    }

    /**
     * The stored palette, without building the engine.
     *
     * Callable from the main thread, and meant to be: it is the only palette
     * read early enough to decide what the first frame is painted in, and
     * [engine] is not — that opens SQLite, spins a Tokio runtime and unlocks a
     * Keystore key. This reads one small JSON file and resolves it.
     */
    fun storedPalette(): PaletteRecord = uniffi.pstr_android.storedPalette(paths())

    private fun paths(): AndroidPaths {
        check(::appContext.isInitialized) { "NativeRuntime is not initialized" }
        val config = File(appContext.noBackupFilesDir, "config")
        val data = File(appContext.filesDir, "data")
        val cache = File(appContext.cacheDir, "stream")
        return AndroidPaths(config.absolutePath, data.absolutePath, cache.absolutePath)
    }

    private fun createEngine(): AndroidEngine =
        AndroidEngine(paths(), KeystoreSecretStore(appContext)).apply {
            // The budget is Android's setting, so the engine starts on the
            // default and is told the chosen one before anything streams.
            setStreamCacheBudget(SettingsStore.gibToBytes(SettingsStore(appContext).cacheBudgetGib))
            MpvFrameGrabber.createOrNull()?.let(::setFrameGrabber)
            fileReading = FileReadingPolicy(appContext, this)
        }

    /** The viewer changed whether videos may be read for pictures and details. */
    suspend fun fileReadingChanged() {
        engine()
        fileReading?.apply()
    }
}

package io.narl.protonstream.ui

import io.narl.protonstream.native.reason
import android.content.Context
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import androidx.lifecycle.Observer
import androidx.work.WorkInfo
import androidx.work.WorkManager
import io.narl.protonstream.download.DownloadCoordinator
import io.narl.protonstream.download.DownloadStateStore
import io.narl.protonstream.download.RetainedDownload
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.FlowPreview
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.flow.debounce
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.filter
import io.narl.protonstream.WatchNextPublisher
import io.narl.protonstream.watchNextEntries
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.withContext
import io.narl.protonstream.native.NativeRuntime
import io.narl.protonstream.settings.SettingsStore
import io.narl.protonstream.ui.theme.AppearanceState
import uniffi.pstr_android.AndroidEngine
import uniffi.pstr_android.ArrangementRecord
import uniffi.pstr_android.BrowseFacet
import uniffi.pstr_android.SearchExtrasRecord
import uniffi.pstr_android.PhoneRemote
import uniffi.pstr_android.ShareHandoff
import kotlinx.coroutines.Job
import uniffi.pstr_android.WorkProgressRecord
import uniffi.pstr_android.InvitedShareRecord
import uniffi.pstr_android.InviteRecord
import uniffi.pstr_android.LibraryFilter
import uniffi.pstr_android.LibrarySort
import uniffi.pstr_android.ShareRecord
import uniffi.pstr_android.TitleRecord
import uniffi.pstr_android.OfflineRecord
import uniffi.pstr_android.MatchSummary
import uniffi.pstr_android.MetadataProvider
import uniffi.pstr_android.MetadataSettingsRecord
import uniffi.pstr_android.StorageUsageRecord
import uniffi.pstr_android.EpisodeRecord
import uniffi.pstr_android.WatchStateRecord
import uniffi.pstr_android.AccountState
import uniffi.pstr_android.SignInOutcome
import uniffi.pstr_android.SyncRecord
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive

data class AppUiState(
    val loading: Boolean = true,
    val refreshing: Boolean = false,
    /** A crawl is running, which the banner offers to stop. */
    val crawling: Boolean = false,
    val query: String = "",
    /**
     * The whole library, whatever is searched for: the grid narrows to the
     * search through [arrangement], and a title opened from a search, or from
     * an episode it found, stays one the app can show.
     */
    val titles: List<TitleRecord> = emptyList(),
    /** Which build of the library [titles] are; see `AndroidEngine.libraryRevision`. */
    val revision: ULong? = null,
    /** What the search found besides titles; null with no search. */
    val searchExtras: SearchExtrasRecord? = null,
    /** The last few searches on this device, newest first. */
    val recentSearches: List<String> = emptyList(),
    /**
     * The grid: [titles] ordered, each franchise folded into one tile when
     * [grouped], and the shelves above it. Null until the bridge has answered,
     * when the grid falls back to [titles] as they are.
     */
    val arrangement: ArrangementRecord? = null,
    val filter: LibraryFilter = LibraryFilter.ALL,
    val sort: LibrarySort = LibrarySort.NAME,
    val grouped: Boolean = true,
    val shares: List<ShareRecord> = emptyList(),
    val offline: List<OfflineRecord> = emptyList(),
    val metadataSettings: MetadataSettingsRecord = MetadataSettingsRecord(
        enabled = false,
        provider = MetadataProvider.ANI_LIST,
        language = "en",
        ready = true,
    ),
    val storage: StorageUsageRecord = StorageUsageRecord(0uL, 0uL, 0uL, 0uL),
    val message: String? = null,
    /**
     * What is running in the background right now, said in a banner for as
     * long as it runs: an add, a crawl, a match, a sync. Without it a
     * minute-long crawl looked like a tap that did nothing.
     */
    val activity: String? = null,
    /** How far through [activity] is, 0–1, where that is known; null spins. */
    val activityProgress: Float? = null,
    /** What Undo on [message] puts back, when the message offers one. */
    val undo: List<WatchSnapshot>? = null,
    val account: AccountUiState = AccountUiState(),
) {
    /**
     * [titles] by key, built once per library rather than per lookup: opening
     * a title, its franchise and a facet's page each looked their keys up by
     * a scan of the whole library, which a thousand-title facet made half a
     * million comparisons.
     */
    val byKey: Map<String, TitleRecord> get() = TitleIndex.of(titles)
}

/**
 * The one index of the library in use. A state is copied for every banner
 * tick and keystroke with the same [AppUiState.titles], so the index is kept
 * against that list rather than rebuilt with each copy.
 */
private object TitleIndex {
    @Volatile private var last: Pair<List<TitleRecord>, Map<String, TitleRecord>>? = null

    fun of(titles: List<TitleRecord>): Map<String, TitleRecord> {
        last?.let { (list, index) -> if (list === titles) return index }
        return titles.associateBy { it.key }.also { last = titles to it }
    }
}

/** The Proton account: where a sign-in stands, and how sync is doing. */
data class AccountUiState(
    /** Null until the bridge has said. */
    val state: AccountState? = null,
    /** A sign-in step is out and not answered yet. */
    val busy: Boolean = false,
    /** Why the last sign-in step was refused. */
    val error: String? = null,
    /** The CAPTCHA page Proton wants solved before it accepts the sign-in. */
    val verificationUrl: String? = null,
    /** When watch history last synced, in epoch milliseconds. */
    val syncedAt: Long? = null,
    /** Positions the last sync took from other devices. */
    val applied: Int = 0,
    /** Why the last sync failed, until one succeeds. */
    val syncError: String? = null,
)

/**
 * One episode's watch state as it was before a change the viewer can undo.
 * Null [state] means it had never been played.
 */
data class WatchSnapshot(val shareId: String, val linkId: String, val state: WatchStateRecord?)

@OptIn(FlowPreview::class)
class AppViewModel(context: Context, private val workManager: WorkManager) : ViewModel() {
    private val appContext = context.applicationContext
    private val mutableState = MutableStateFlow(AppUiState())
    private val searchQuery = MutableStateFlow("")
    /** The library read begun last, which alone may publish. */
    private val libraryReads = LatestRequest()
    /** The offline pruning and storage count running now, and whether another is owed after it. */
    private var upkeep: Job? = null
    private var upkeepOwed = false
    val state: StateFlow<AppUiState> = mutableState.asStateFlow()
    /** Launch and coming back both ask; one crawl answers. */
    private var catchingUp = false

    /**
     * Every banner line whose work is still running, oldest first. Touched on
     * the main thread only, as everything in [viewModelScope] is.
     */
    private val activities = mutableListOf<Pair<Long, String>>()
    private var nextActivity = 0L

    /** Reads how far the crawls and matching have got while the banner is up. */
    private var progressPoll: Job? = null

    /** Crawls running now; main thread only, like [activities]. */
    private var crawlsRunning = 0

    /** Set by [stopCrawl], so a queue of shares stops rather than going on to the next. */
    private var crawlStopped = false

    /** Whether Continue watching is offered on the television's home screen. */
    private val watchNextEnabled = MutableStateFlow(SettingsStore(appContext).watchNext)

    init {
        if (!NativeRuntime.tlsReady) {
            mutableState.update {
                it.copy(message = "Certificate verification is unavailable; Proton requests will fail")
            }
        }
        // The arrangement first, so the first grid is drawn the way the viewer
        // left it rather than A–Z and then re-sorted under them.
        viewModelScope.launch {
            val (filter, sort, grouped) = withContext(Dispatchers.IO) {
                SettingsStore(appContext).run {
                    Triple(
                        libraryFilter?.let { name -> LibraryFilter.entries.firstOrNull { it.name == name } },
                        librarySort?.let { name -> LibrarySort.entries.firstOrNull { it.name == name } },
                        libraryGrouped,
                    )
                }
            }
            mutableState.update { it.copy(filter = filter ?: it.filter, sort = sort ?: it.sort, grouped = grouped) }
            reload()
        }
        catchUp()
        viewModelScope.launch {
            val account = runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().accountState() } }
                .getOrDefault(AccountState.SignedOut)
            updateAccount { it.copy(state = account) }
            // While the app is alive, on top of after sign-in and whenever the
            // player closes. Cheap when nothing changed: one folder listing,
            // and no upload.
            while (isActive) {
                syncWatchHistory()
                // A sync WatchSyncWorker ran while the app was away may have
                // brought shares this one has not crawled.
                catchUp()
                delay(SYNC_INTERVAL_MS)
            }
        }
        viewModelScope.launch {
            // Not the empty query the flow starts with: the first reload
            // has read the whole library already.
            searchQuery.drop(1).debounce(300).distinctUntilChanged().collect { reloadLibrary(it) }
        }
        viewModelScope.launch {
            runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().recentSearches() } }
                .onSuccess { recent -> mutableState.update { it.copy(recentSearches = recent) } }
        }
        // A television's home screen offers what Continue watching does. Not
        // before the library has loaded: an empty one would clear the row.
        if (isTelevision(appContext.resources.configuration)) {
            val watchNext = WatchNextPublisher(appContext)
            viewModelScope.launch {
                combine(
                    state.filter { !it.loading }.map { it.titles }.distinctUntilChanged(),
                    watchNextEnabled,
                ) { titles, enabled -> if (enabled) watchNextEntries(titles) else emptyList() }
                    .distinctUntilChanged()
                    .debounce(WATCH_NEXT_SETTLE_MS)
                    .collect { withContext(Dispatchers.IO) { watchNext.publish(it) } }
            }
        }
        viewModelScope.launch {
            workManager.workInfosByTagFlow(DownloadCoordinator.TAG)
                .map { work -> work.filter { it.state.isFinished }.map { it.id }.toSet() }
                .distinctUntilChanged()
                .drop(1)
                .collect { reload() }
        }
    }

    /** Sort and fold the library, and keep both for the next launch. */
    fun arrange(sort: LibrarySort, grouped: Boolean) {
        mutableState.update { it.copy(sort = sort, grouped = grouped) }
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                SettingsStore(appContext).apply {
                    librarySort = sort.name
                    libraryGrouped = grouped
                }
            }
            reloadLibrary(mutableState.value.query)
        }
    }

    /** Narrow the grid to some titles, and keep the choice for the next launch. */
    fun filter(filter: LibraryFilter) {
        mutableState.update { it.copy(filter = filter) }
        viewModelScope.launch {
            withContext(Dispatchers.IO) { SettingsStore(appContext).libraryFilter = filter.name }
            reloadLibrary(mutableState.value.query)
        }
    }

    fun search(query: String) {
        mutableState.update { it.copy(query = query) }
        searchQuery.value = query
    }

    /**
     * Keep the search being shown as one to offer again: called when a viewer
     * opens something it found. Nothing for an empty one.
     */
    fun rememberSearch() {
        val query = mutableState.value.query.takeIf(String::isNotBlank) ?: return
        viewModelScope.launch {
            runCatching {
                withContext(Dispatchers.IO) {
                    NativeRuntime.engine().run {
                        rememberSearch(query)
                        recentSearches()
                    }
                }
            }.onSuccess { recent -> mutableState.update { it.copy(recentSearches = recent) } }
        }
    }

    fun forgetSearches() {
        viewModelScope.launch {
            runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().forgetSearches() } }
                .onSuccess { mutableState.update { it.copy(recentSearches = emptyList()) } }
                .onFailure(::reportError)
        }
    }

    fun refresh() {
        viewModelScope.launch {
            busy("Refreshing the library…") {
                mutableState.update { it.copy(message = null) }
                runCatching { crawlShares(null) }
                    .onFailure { error -> mutableState.update { it.copy(message = error.reason) } }
            }
            reloadNow()
            matchAfterCrawl()
        }
    }

    /**
     * Look up whatever a crawl brought that has no answer yet: a new show, or
     * a new episode its stored guide cannot name. When everything already has
     * one the bridge asks nothing, so this is cheap after every crawl.
     */
    private suspend fun matchAfterCrawl() {
        val settings = mutableState.value.metadataSettings
        if (settings.enabled && settings.ready) match(force = false, quiet = true)
    }

    /**
     * Say [what] in the activity banner while [work] runs.
     *
     * The banner shows the newest line still running. Work overlaps — a sync
     * starts during a crawl and ends after it — so each line is removed by
     * itself rather than by putting back whatever was showing before, which
     * once brought back a finished crawl's line and spun it forever.
     */
    private suspend fun busy(what: String, work: suspend () -> Unit) {
        val token = nextActivity++
        activities += token to what
        showActivity()
        try {
            work()
        } finally {
            activities.removeAll { it.first == token }
            showActivity()
        }
    }

    /** Crawl one share, or all with null, with the banner offering Stop meanwhile. */
    private suspend fun crawlShares(id: String?) {
        crawlsRunning++
        mutableState.update { it.copy(crawling = true) }
        try {
            withContext(Dispatchers.IO) { NativeRuntime.engine().crawl(id) }
        } finally {
            crawlsRunning--
            mutableState.update { it.copy(crawling = crawlsRunning > 0) }
        }
    }

    /**
     * Stop the crawls running now. Shares already read stay in the library;
     * the one being read keeps what it had.
     */
    fun stopCrawl() {
        crawlStopped = true
        viewModelScope.launch(Dispatchers.IO) { NativeRuntime.engine().stopCrawl() }
    }

    private fun showActivity() {
        val newest = activities.lastOrNull()?.second
        mutableState.update { it.copy(activity = newest, activityProgress = null, refreshing = newest != null) }
        if (newest == null) {
            progressPoll?.cancel()
            progressPoll = null
        } else if (progressPoll?.isActive != true) {
            progressPoll = viewModelScope.launch { pollProgress() }
        }
    }

    /**
     * Add to the banner's line how far the work has got, as the desktop's
     * status line does: how much a crawl has found, how many titles matching
     * has looked up. A minute-long read with no number on it looks stuck.
     */
    private suspend fun pollProgress() {
        while (true) {
            delay(PROGRESS_POLL_MS)
            val base = activities.lastOrNull()?.second ?: return
            val progress = runCatching {
                withContext(Dispatchers.IO) { NativeRuntime.engine().workProgress() }
            }.getOrNull() ?: continue
            val line = activityLine(base, progress)
            val fraction = progress.toMatch.toInt().takeIf { it > 0 }
                ?.let { progress.matched.toFloat() / it.toFloat() }
            mutableState.update { it.copy(activity = line, activityProgress = fraction) }
        }
    }

    /**
     * Recrawl one share rather than the whole library.
     *
     * A viewer who has just added files to one link should not have to pay for
     * a walk of every other one — and a share whose link has expired makes a
     * whole-library refresh fail, which used to leave no way to refresh the
     * shares that still work.
     */
    fun refreshShare(id: String) {
        viewModelScope.launch {
            val name = mutableState.value.shares.firstOrNull { it.id == id }?.name ?: "the share"
            busy("Reading $name…") {
                mutableState.update { it.copy(message = null) }
                runCatching { crawlShares(id) }
                    .onFailure { error -> mutableState.update { it.copy(message = error.reason) } }
            }
            reloadNow()
            matchAfterCrawl()
        }
    }

    /**
     * Run enrichment again.
     *
     * With [force] every title is looked up afresh, including ones that already
     * matched — the way out of a library where a provider's early answers were
     * wrong, or where a match was made against a provider that has since been
     * changed.
     */
    fun matchTitles(force: Boolean) {
        viewModelScope.launch { match(force) }
    }

    /**
     * With [quiet], a run nobody asked for says nothing when it found nothing
     * to do.
     */
    private suspend fun match(force: Boolean, quiet: Boolean = false) {
        busy("Looking up titles…") {
            runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().matchTitles(force) } }
                .onSuccess { summary ->
                    if (!quiet || !summary.isEmpty()) {
                        mutableState.update { it.copy(message = describe(summary)) }
                    }
                }
                .onFailure { error -> mutableState.update { it.copy(message = error.reason) } }
        }
        reloadNow()
    }

    private fun MatchSummary.isEmpty() = matched == 0u && unmatched == 0u && failed == 0u && episodes == 0u

    /**
     * Add a link, and return why it was refused, if it was.
     *
     * The link is opened before anything is stored, so the form can stay up
     * with the reason under it and a retry is a retry — not "already in the
     * library" for a share that never opened. Only the new share is crawled:
     * another share that fails to open must not make this one look broken.
     */
    suspend fun addShare(name: String, url: String, password: String?): String? {
        val share = runCatching {
            withContext(Dispatchers.IO) {
                NativeRuntime.engine().addShare(name, url, password?.takeIf(String::isNotBlank))
            }
        }.getOrElse { return it.reason ?: "That link could not be added" }
        reload()
        viewModelScope.launch { crawlAdded(listOf(share.id), announce = true) }
        return null
    }

    /** The shares an invite adds, each marked when the library has it already. */
    suspend fun decodeInvite(text: String): Result<List<InvitedShareRecord>> = runCatching {
        withContext(Dispatchers.IO) { NativeRuntime.engine().decodeInvite(text) }
    }

    /**
     * Add every share of a confirmed invite, each opened first as [addShare]
     * does, then crawl the ones that opened. Returns why any were refused.
     */
    suspend fun addInvited(shares: List<InvitedShareRecord>): String? {
        val added = mutableListOf<String>()
        val failed = mutableListOf<String>()
        for (invited in shares) {
            runCatching {
                withContext(Dispatchers.IO) {
                    NativeRuntime.engine().addShare(invited.name, invited.url, invited.customPassword)
                }
            }.onSuccess { added += it.id }
                .onFailure { failed += "${invited.name.ifBlank { "Shared folder" }}: ${it.reason}" }
        }
        reload()
        if (added.isNotEmpty()) viewModelScope.launch { crawlAdded(added, announce = true) }
        return failed.takeIf { it.isNotEmpty() }?.joinToString("\n")
    }

    /** The invite for these shares, or for the whole library when empty. */
    suspend fun inviteLink(shareIds: List<String>): Result<InviteRecord> = runCatching {
        withContext(Dispatchers.IO) { NativeRuntime.engine().inviteLink(shareIds) }
    }

    /** Offer Continue watching on the television's home screen, or take it off. */
    fun setWatchNext(enabled: Boolean) {
        SettingsStore(appContext).watchNext = enabled
        watchNextEnabled.value = enabled
    }

    /**
     * Listen for a share link from a phone on this device's home network; see
     * [PhoneHandoffDialog]. Fails with what to do when there is no network a
     * phone can reach.
     */
    suspend fun startShareHandoff(): Result<ShareHandoff> = runCatching {
        withContext(Dispatchers.IO) {
            val host = lanAddress()
                ?: error("This device is not on a network your phone can reach. Connect it to Wi-Fi or Ethernet.")
            NativeRuntime.engine().startShareHandoff(host)
        }
    }

    /**
     * Turn the phone remote on: listen on this device's home network for a
     * phone's browser. See `remote.PhoneRemoteDialog`.
     */
    suspend fun startPhoneRemote(): Result<PhoneRemote> = runCatching {
        withContext(Dispatchers.IO) {
            val host = lanAddress()
                ?: error("This device is not on a network your phone can reach. Connect it to Wi-Fi or Ethernet.")
            NativeRuntime.engine().startPhoneRemote(host)
        }
    }

    /**
     * Crawl shares that are new here — added on this device or by sync — then
     * match them when enrichment is on.
     */
    private suspend fun crawlAdded(ids: List<String>, announce: Boolean) {
        if (ids.isEmpty()) return
        val before = mutableState.value.titles.map { it.key }.toSet()
        val failed = mutableListOf<String>()
        crawlStopped = false
        for (id in ids) {
            if (crawlStopped) break
            val name = mutableState.value.shares.firstOrNull { it.id == id }?.name ?: "the new share"
            busy("Reading $name…") {
                runCatching { crawlShares(id) }
                    .onFailure { failed += "$name: ${it.reason}" }
            }
        }
        reloadNow()
        // A catch-up is the app's doing, not the viewer's: a failure goes on
        // the share's row rather than in their face, and only news is said.
        if (failed.isNotEmpty() && announce) {
            mutableState.update { it.copy(message = failed.joinToString("\n")) }
            return
        }
        matchAfterCrawl()
        if (announce) {
            val added = (mutableState.value.titles.map { it.key }.toSet() - before).size
            mutableState.update { it.copy(message = if (added == 1) "1 title added" else "$added titles added") }
        } else {
            val files = mutableState.value.shares.filter { it.id in ids }.sumOf { it.crawlAdded ?: 0uL }
            if (files > 0uL) {
                mutableState.update { it.copy(message = if (files == 1uL) "1 new file" else "$files new files") }
            }
        }
    }

    /**
     * Crawl shares due a look: ones the catalog has nothing of — brought by a
     * sync that ran in [io.narl.protonstream.sync.WatchSyncWorker], or an add
     * whose crawl never finished — and ones not crawled for six hours, so new
     * episodes turn up without a pull to refresh. Folders of the account's own
     * Drive are also crawled as soon as Drive reports a change in them.
     */
    fun catchUp() {
        if (catchingUp) return
        catchingUp = true
        viewModelScope.launch {
            try {
                val engine = NativeRuntime.engine()
                val due = runCatching { withContext(Dispatchers.IO) { engine.uncrawledShares() } }
                    .getOrDefault(emptyList())
                // Not while a crawl runs: it may be crawling the very share,
                // and what changed under it is reported on the next look.
                val changed = if (crawlsRunning == 0) {
                    runCatching { engine.changedShares() }.getOrDefault(emptyList())
                } else {
                    emptyList()
                }
                crawlAdded((due + changed).distinct(), announce = false)
            } finally {
                catchingUp = false
            }
        }
    }

    /**
     * Re-supply the link behind a share whose stored secret cannot be read.
     *
     * The Keystore key is invalidated by a lockscreen change or a device
     * restore, and after that every open of every share fails — including the
     * read inside "remove this share", so the obvious way out is closed too.
     * Re-entering the link rewrites the secret and leaves the catalog and the
     * offline files alone.
     */
    fun repairShare(id: String, url: String, password: String?) {
        viewModelScope.launch {
            runCatching {
                withContext(Dispatchers.IO) {
                    val engine = NativeRuntime.engine()
                    engine.repairShare(id, url, password?.takeIf(String::isNotBlank))
                    engine.crawl(id)
                }
            }.onFailure(::reportError)
            reloadNow()
            matchAfterCrawl()
        }
    }

    /** Call a share something else. The library, history and downloads stay. */
    fun renameShare(id: String, name: String) {
        viewModelScope.launch {
            runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().renameShare(id, name) } }
                .onFailure(::reportError)
            reload()
        }
    }

    fun removeShare(id: String) {
        viewModelScope.launch {
            runCatching {
                withContext(Dispatchers.IO) {
                    // Wait for WorkManager cancellation before Rust removes
                    // catalog/files. Rust also rejects any late publication.
                    workManager.cancelAllWorkByTag(DownloadCoordinator.shareTag(id)).result.get()
                    val downloads = DownloadStateStore(appContext)
                    val engine = NativeRuntime.engine()
                    downloads.records().filter { it.shareId == id }.forEach {
                        engine.removeOfflineEpisode(it.shareId, it.linkId)
                    }
                    downloads.removeShare(id)
                    engine.removeShare(id)
                }
            }
                .onFailure { error -> mutableState.update { it.copy(message = error.reason) } }
            reload()
        }
    }

    fun dismissMessage() = mutableState.update { it.copy(message = null, undo = null) }

    private fun updateAccount(change: (AccountUiState) -> AccountUiState) =
        mutableState.update { it.copy(account = change(it.account)) }

    /**
     * Start signing in, or start again with [verificationToken] once the
     * CAPTCHA from a first try is solved.
     */
    fun signIn(username: String, password: String, verificationToken: String? = null) =
        signInStep { engine -> engine.signIn(username, password, verificationToken) }

    fun submitSecondFactor(code: String) = signInStep { engine -> engine.submitSecondFactor(code) }

    fun submitMailboxPassword(password: String) =
        signInStep(keepStepOnFailure = true) { engine -> engine.submitMailboxPassword(password) }

    fun cancelSignIn() {
        updateAccount { AccountUiState(state = AccountState.SignedOut) }
        viewModelScope.launch { runCatching { NativeRuntime.engine().cancelSignIn() } }
    }

    /** The CAPTCHA page closed without a token. */
    fun dismissVerification() = updateAccount { it.copy(verificationUrl = null, busy = false) }

    private fun signInStep(
        keepStepOnFailure: Boolean = false,
        step: suspend (uniffi.pstr_android.AndroidEngine) -> SignInOutcome,
    ) {
        updateAccount { it.copy(busy = true, error = null, verificationUrl = null) }
        viewModelScope.launch {
            runCatching { withContext(Dispatchers.IO) { step(NativeRuntime.engine()) } }
                .onSuccess { outcome ->
                    when (outcome) {
                        is SignInOutcome.Done -> {
                            updateAccount {
                                AccountUiState(state = AccountState.SignedIn(outcome.username))
                            }
                            mutableState.update { it.copy(message = "Signed in as ${outcome.username}") }
                            syncWatchHistory()
                            reload()
                        }
                        SignInOutcome.SecondFactor ->
                            updateAccount { it.copy(state = AccountState.SecondFactor, busy = false) }
                        SignInOutcome.MailboxPassword ->
                            updateAccount { it.copy(state = AccountState.MailboxPassword, busy = false) }
                        is SignInOutcome.HumanVerification ->
                            updateAccount { it.copy(verificationUrl = outcome.url) }
                    }
                }
                .onFailure { error ->
                    updateAccount {
                        it.copy(
                            busy = false,
                            error = error.reason ?: "Sign-in failed",
                            // A refused code spends the half-made session.
                            state = if (keepStepOnFailure) it.state else AccountState.SignedOut,
                        )
                    }
                }
        }
    }

    fun signOut() {
        viewModelScope.launch {
            runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().signOut() } }
                .onFailure(::reportError)
            updateAccount { AccountUiState(state = AccountState.SignedOut) }
            reload()
        }
    }

    /** Sync now, from a tap: says so when it is done. */
    fun syncNow() {
        viewModelScope.launch {
            if (syncWatchHistory()) {
                val applied = mutableState.value.account.applied
                mutableState.update {
                    it.copy(
                        message = if (applied > 0) {
                            "Watch history synced, $applied from other devices"
                        } else {
                            "Watch history is up to date"
                        },
                    )
                }
            }
        }
    }

    /**
     * Pull other devices' positions in and push this one's out. Quiet: it runs
     * on a timer, and a failure is shown on the account card rather than as a
     * snackbar every five minutes of an offline evening. Returns whether it
     * synced.
     */
    private suspend fun syncWatchHistory(): Boolean {
        val signedIn = mutableState.value.account.state is AccountState.SignedIn ||
            runCatching { NativeRuntime.engine().anySignedIn() }.getOrDefault(false)
        if (!signedIn) return false
        return runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().syncWatchHistory() } }
            .fold(
                onSuccess = { report ->
                    if (report == null) return false
                    updateAccount {
                        it.copy(
                            syncedAt = System.currentTimeMillis(),
                            applied = report.applied.toInt(),
                            syncError = null,
                        )
                    }
                    takeSynced(report)
                    true
                },
                onFailure = { error ->
                    val state = runCatching { NativeRuntime.engine().accountState() }.getOrNull()
                    updateAccount { it.copy(state = state ?: it.state, syncError = error.reason) }
                    // Signed out by the engine: the session ended, and that is
                    // worth interrupting for, unlike a dropped connection.
                    if (state == AccountState.SignedOut) reportError(error)
                    false
                },
            )
    }

    /**
     * What another device changed: its shares crawled or dropped here, its
     * settings repainted.
     */
    private suspend fun takeSynced(report: SyncRecord) {
        if (report.sharesRemoved.isNotEmpty()) {
            withContext(Dispatchers.IO) {
                val downloads = DownloadStateStore(appContext)
                report.sharesRemoved.forEach { id ->
                    workManager.cancelAllWorkByTag(DownloadCoordinator.shareTag(id)).result.get()
                    downloads.removeShare(id)
                }
            }
        }
        if (report.settingsChanged) AppearanceState.reload()
        if (report.applied > 0u || report.titles > 0u || report.settingsChanged || report.listChanged ||
            report.sharesRemoved.isNotEmpty()
        ) {
            reloadNow()
        }
        if (report.sharesAdded.isNotEmpty()) {
            crawlAdded(report.sharesAdded, announce = false)
            val count = report.sharesAdded.size
            mutableState.update {
                it.copy(message = if (count == 1) "A share arrived from another device" else "$count shares arrived from other devices")
            }
        }
    }

    /** After the player closes: where it stopped is what another device wants next. */
    fun playerClosed() {
        reload()
        viewModelScope.launch { syncWatchHistory() }
    }

    /** A share added outside this model, by an account a build adds: show it and crawl it. */
    fun shareAdded(id: String) {
        viewModelScope.launch {
            reload()
            crawlAdded(listOf(id), announce = true)
        }
    }

    /** An account a build adds signed in or out: its folders open, or stop opening. */
    fun accountsChanged() {
        reload()
        syncNow()
    }

    fun addAccountFolder(name: String, volumeId: String, linkId: String) {
        viewModelScope.launch {
            runCatching {
                withContext(Dispatchers.IO) { NativeRuntime.engine().addAccountFolder(name, volumeId, linkId) }
            }.onSuccess { share ->
                reload()
                crawlAdded(listOf(share.id), announce = true)
            }.onFailure(::reportError)
        }
    }

    /**
     * Every episode of a title watched or unwatched, with an Undo: a whole
     * title's positions are what this throws away, and a mis-tap on a tile's
     * menu should not cost them.
     */
    /** Put a title on My List, or take it off. */
    fun setOnList(title: TitleRecord, on: Boolean) {
        viewModelScope.launch {
            runCatching {
                withContext(Dispatchers.IO) { NativeRuntime.engine().setOnList(title.key, on) }
            }.onFailure(::reportError)
            reload()
        }
    }

    /**
     * Read what the files of [key] say about it, for its page, and show it. A
     * file that cannot be read now leaves the page as it is.
     */
    suspend fun describe(key: String) {
        val news = runCatching { NativeRuntime.engine().describeTitle(key) }.getOrDefault(false)
        if (news) reload()
    }

    /** The keys of the titles most like [key], best first; none if the engine cannot say. */
    suspend fun moreLike(key: String): List<String> =
        runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().moreLike(key) } }.getOrDefault(emptyList())

    /** The keys of every title [facet] stands for, in library order. */
    suspend fun browse(facet: BrowseFacet): List<String> =
        runCatching { withContext(Dispatchers.IO) { NativeRuntime.engine().browse(facet) } }
            .onFailure(::reportError)
            .getOrDefault(emptyList())

        fun setTitleWatched(title: TitleRecord, watched: Boolean) =
        markEpisodes(title.seasons.flatMap { it.episodes }, watched, title.displayName)

    /**
     * Some episodes seen or unseen — a season, or a whole title — with an
     * Undo; [what] names them in the message.
     */
    fun markEpisodes(episodes: List<EpisodeRecord>, watched: Boolean, what: String) {
        changeWatch(
            episodes.filter { it.watched != watched },
            "$what marked ${if (watched) "watched" else "unwatched"}",
        ) { engine, episode, before ->
            val duration = before?.durationSecs
            engine.saveWatchState(
                episode.shareId,
                episode.linkId,
                if (watched) duration ?: 0.0 else 0.0,
                duration,
                watched,
            )
        }
    }

    /**
     * Off Continue watching by forgetting where the episode stopped — what the
     * desktop does — with an Undo that puts the position back.
     */
    fun forgetPosition(title: TitleRecord, episode: EpisodeRecord) {
        changeWatch(
            listOf(episode),
            "${title.displayName} removed from Continue watching",
        ) { engine, target, before ->
            engine.saveWatchState(target.shareId, target.linkId, 0.0, before?.durationSecs, false)
        }
    }

    /**
     * Off the history page: the position and the watched mark both go, which
     * is "never played", with an Undo.
     */
    fun removeFromHistory(title: TitleRecord, episode: EpisodeRecord) {
        changeWatch(
            listOf(episode),
            "${episode.label} of ${title.displayName} removed from history",
        ) { engine, target, before ->
            engine.saveWatchState(target.shareId, target.linkId, 0.0, before?.durationSecs, false)
        }
    }

    /** Put back what the last undoable change replaced. */
    fun undo() {
        val snapshots = mutableState.value.undo ?: return
        mutableState.update { it.copy(message = null, undo = null) }
        viewModelScope.launch {
            runCatching {
                withContext(Dispatchers.IO) {
                    val engine = NativeRuntime.engine()
                    snapshots.forEach { snapshot ->
                        engine.restoreWatchState(snapshot.shareId, snapshot.linkId, snapshot.state)
                    }
                }
            }.onFailure(::reportError)
            reload()
        }
    }

    private fun changeWatch(
        episodes: List<EpisodeRecord>,
        message: String,
        change: (uniffi.pstr_android.AndroidEngine, EpisodeRecord, WatchStateRecord?) -> Unit,
    ) {
        viewModelScope.launch {
            runCatching {
                withContext(Dispatchers.IO) {
                    val engine = NativeRuntime.engine()
                    episodes.map { episode ->
                        val before = engine.watchState(episode.shareId, episode.linkId)
                        change(engine, episode, before)
                        WatchSnapshot(episode.shareId, episode.linkId, before)
                    }
                }
            }.onSuccess { snapshots ->
                mutableState.update { it.copy(message = message, undo = snapshots) }
            }.onFailure(::reportError)
            reload()
        }
    }

    fun reportError(error: Throwable) {
        mutableState.update { it.copy(message = error.reason ?: "Unexpected error") }
    }

    /**
     * Store the enrichment settings, and return why not, if they were not.
     *
     * The page shows the new settings as soon as they are stored; the match
     * run that follows can take minutes and says so in the activity banner.
     */
    suspend fun saveMetadataSettings(enabled: Boolean, provider: MetadataProvider, language: String, apiKey: String): String? {
        val stored = runCatching {
            withContext(Dispatchers.IO) {
                val engine = NativeRuntime.engine()
                // TMDB's is the only key: the provider's with TMDB chosen, and
                // film art's with AniList.
                if (apiKey.isNotBlank()) {
                    engine.setMetadataApiKey(MetadataProvider.TMDB, apiKey)
                }
                engine.setMetadataSettings(MetadataSettingsRecord(enabled, provider, language, true))
                engine.metadataSettings()
            }
        }.getOrElse { return it.reason ?: "The settings could not be saved" }
        mutableState.update { it.copy(metadataSettings = stored) }
        reloadNow()
        if (enabled) viewModelScope.launch { match(force = false) }
        return null
    }

    fun reloadAfterMetadataChange() = reload()

    /**
     * What an enrichment pass did, in one line.
     *
     * Failures are reported even when most titles matched: a run that quietly
     * dropped a third of the library is the case this counting exists for.
     */
    private fun describe(summary: MatchSummary): String {
        if (summary.matched == 0u && summary.unmatched == 0u && summary.failed == 0u) {
            return "Everything is already matched"
        }
        val parts = mutableListOf("${summary.matched} matched")
        if (summary.unmatched > 0u) parts += "${summary.unmatched} not found"
        if (summary.episodes > 0u) parts += "${summary.episodes} episodes named"
        if (summary.failed > 0u) parts += "${summary.failed} failed"
        return parts.joinToString(", ")
    }

    fun removeOffline(file: OfflineRecord) {
        viewModelScope.launch {
            runCatching {
                withContext(Dispatchers.IO) { NativeRuntime.engine().removeOfflineEpisode(file.shareId, file.linkId) }
            }.onFailure { error -> mutableState.update { it.copy(message = error.reason) } }
            reload()
        }
    }

    fun pauseDownload(download: RetainedDownload) = DownloadCoordinator.pause(appContext, download)

    fun resumeDownload(download: RetainedDownload) = DownloadCoordinator.resume(appContext, download)

    fun deletePartial(download: RetainedDownload) {
        viewModelScope.launch {
            DownloadCoordinator.cancel(appContext, download)
            runCatching {
                withContext(Dispatchers.IO) {
                    workManager.cancelUniqueWork(
                        DownloadCoordinator.workName(download.shareId, download.linkId),
                    ).result.get()
                    NativeRuntime.engine().removeOfflineEpisode(download.shareId, download.linkId)
                    DownloadStateStore(appContext).remove(download.shareId, download.linkId)
                }
            }.onFailure(::reportError)
            reload()
        }
    }

    /**
     * Persist where an episode was left.
     *
     * The player calls this while it is still up and once more as it leaves, so
     * it runs on the ViewModel's scope rather than the screen's — a save issued
     * on the way out must not be cancelled by the screen going away.
     */
    fun saveProgress(episode: EpisodeRecord, position: Double, duration: Double, watched: Boolean) {
        viewModelScope.launch {
            runCatching {
                withContext(Dispatchers.IO) {
                    NativeRuntime.engine().saveWatchState(
                        episode.shareId,
                        episode.linkId,
                        position.coerceIn(0.0, duration),
                        duration,
                        watched,
                    )
                }
            }.onFailure(::reportError)
        }
    }

    /**
     * Mark an episode seen, or unseen, without playing it.
     *
     * Unwatching rewinds, matching the desktop client: an episode marked unseen
     * that kept its position would come straight back as "resume at 19:04",
     * which is not what the viewer asked for. Marking one seen puts the position
     * at its duration where one is known, so the progress bar agrees with the
     * tick.
     */
    /** One episode's tick, with the same Undo a season's has. */
    fun setWatched(episode: EpisodeRecord, watched: Boolean) = markEpisodes(listOf(episode), watched, episode.label)

    fun removeAllOffline() {
        viewModelScope.launch {
            runCatching {
                withContext(Dispatchers.IO) {
                    workManager.cancelAllWorkByTag(DownloadCoordinator.TAG).result.get()
                    NativeRuntime.engine().removeAllOffline()
                    DownloadStateStore(appContext).clear()
                }
            }.onFailure(::reportError)
            reload()
        }
    }

    fun clearBlockCache() {
        viewModelScope.launch {
            runCatching {
                withContext(Dispatchers.IO) { NativeRuntime.engine().clearBlockCache() }
            }.onSuccess { reclaimed ->
                mutableState.update { it.copy(message = "Reclaimed ${formatBytes(reclaimed)} of cache") }
            }.onFailure(::reportError)
            reload()
        }
    }

    private fun reload() {
        viewModelScope.launch { reloadNow() }
    }

    /** [reload], for a caller that goes on to read what it loaded. */
    private suspend fun reloadNow() {
        val request = libraryReads.begin()
        val current = mutableState.value
        runCatching {
            withContext(Dispatchers.IO) {
                val engine = NativeRuntime.engine()
                val query = current.query.takeIf(String::isNotBlank)
                Reloaded(
                    engine.shares(),
                    readLibrary(engine.source(current), query, current.revision),
                    engine.offlineFiles(),
                    engine.metadataSettings(),
                )
            }
        }.onSuccess { result ->
                mutableState.update { it.copy(
                    loading = false,
                    shares = result.shares,
                    offline = result.offline,
                    metadataSettings = result.metadataSettings,
                ) }
                if (libraryReads.isLatest(request)) publish(result.library)
            }
            .onFailure { error ->
                mutableState.update { it.copy(loading = false, message = error.reason) }
            }
        // After the library is on screen, not before it: both walk the disk,
        // and on a large block cache that walk is what held the first screen
        // back, for totals only Settings shows.
        refreshStorage()
    }

    /**
     * Forget offline files that have gone from the disk, and count what the
     * downloads and the streaming cache hold.
     *
     * One at a time: asked again while one runs, another runs after it rather
     * than beside it. Never touches watch history — a file removed under the
     * app loses its offline copy, not where the viewer was in it.
     */
    fun refreshStorage() {
        if (upkeep?.isActive == true) {
            upkeepOwed = true
            return
        }
        upkeep = viewModelScope.launch {
            do {
                upkeepOwed = false
                runCatching {
                    withContext(Dispatchers.IO) {
                        val engine = NativeRuntime.engine()
                        val pruned = engine.pruneOfflineFiles()
                        Triple(pruned, engine.offlineFiles().takeIf { pruned > 0u }, engine.storageUsage())
                    }
                }.onSuccess { (pruned, offline, storage) ->
                    mutableState.update { it.copy(storage = storage, offline = offline ?: it.offline) }
                    // The records say which episodes are offline.
                    if (pruned > 0u) reloadLibrary(mutableState.value.query)
                }.onFailure(::reportError)
            } while (upkeepOwed)
        }
    }

    private suspend fun reloadLibrary(query: String) {
        val request = libraryReads.begin()
        val current = mutableState.value
        runCatching {
            withContext(Dispatchers.IO) {
                readLibrary(NativeRuntime.engine().source(current), query.takeIf(String::isNotBlank), current.revision)
            }
        }.onSuccess { if (libraryReads.isLatest(request)) publish(it) }
            .onFailure { error ->
                if (libraryReads.isLatest(request)) mutableState.update { it.copy(message = error.reason) }
            }
    }

    /** Show what [readLibrary] read, keeping the titles held when it did not need new ones. */
    private fun publish(read: LibraryRead) {
        mutableState.update {
            it.copy(
                titles = read.titles ?: it.titles,
                revision = read.revision,
                arrangement = read.arrangement,
                searchExtras = read.extras,
            )
        }
    }

    private companion object {
        const val SYNC_INTERVAL_MS = 5 * 60 * 1000L

        /** A played episode saves its place more than once on the way out; write the row once. */
        const val WATCH_NEXT_SETTLE_MS = 2_000L
    }

    class Factory(private val context: Context, private val workManager: WorkManager) : ViewModelProvider.Factory {
        @Suppress("UNCHECKED_CAST")
        override fun <T : ViewModel> create(modelClass: Class<T>): T = AppViewModel(context, workManager) as T
    }
}

private data class Reloaded(
    val shares: List<ShareRecord>,
    val library: LibraryRead,
    val offline: List<OfflineRecord>,
    val metadataSettings: MetadataSettingsRecord,
)

/** The engine as [readLibrary] reads it, arranged the way [state] asks. */
private fun AndroidEngine.source(state: AppUiState) = object : LibrarySource {
    override fun arrangement(search: String?) = this@source.arrangement(search, state.filter, state.sort, state.grouped)
    override fun titles() = this@source.library(null)
    override fun extras(search: String) = this@source.searchExtras(search)
    override fun revision() = this@source.libraryRevision()
}

private fun WorkManager.workInfosByTagFlow(tag: String) = callbackFlow {
    val work = getWorkInfosByTagLiveData(tag)
    val observer = Observer<List<WorkInfo>> { trySend(it).isSuccess }
    work.observeForever(observer)
    awaitClose { work.removeObserver(observer) }
}

/** How often the banner's numbers move. */
private const val PROGRESS_POLL_MS = 500L

/** The banner's line: what runs, then how far it has got. */
internal fun activityLine(base: String, progress: WorkProgressRecord): String {
    val parts = buildList {
        if (progress.crawling.toInt() > 0 && progress.found > 0u) {
            add("%,d found".format(progress.found.toLong()))
        }
        if (progress.toMatch.toInt() > 0) {
            add("${progress.matched} of ${progress.toMatch} titles")
        }
    }
    return if (parts.isEmpty()) base else "$base " + parts.joinToString(" · ")
}

package com.dmwf994.stillmoves.state

import android.app.Application
import android.net.Uri
import android.util.Log
import android.provider.OpenableColumns
import androidx.core.content.FileProvider
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.dmwf994.stillmoves.BuildConfig
import com.dmwf994.stillmoves.core.CoreApi
import com.dmwf994.stillmoves.core.NativeCore
import com.dmwf994.stillmoves.model.Dir
import com.dmwf994.stillmoves.model.ItemResult
import com.dmwf994.stillmoves.model.Phase
import com.dmwf994.stillmoves.model.Picked
import com.dmwf994.stillmoves.model.Role
import com.dmwf994.stillmoves.model.Session
import com.dmwf994.stillmoves.model.plan
import com.dmwf994.stillmoves.model.uniqueStem
import com.dmwf994.stillmoves.work.Converter
import com.dmwf994.stillmoves.work.Saver
import com.dmwf994.stillmoves.work.VerifyException
import com.dmwf994.stillmoves.work.isNoSpace
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

/** Something the person should be told about after saving. */
sealed interface Notice {
    /** [missing] bytes short (0 if not known). */
    data class NoSpace(val missing: Long, val files: Int) : Notice
    data class SaveFailed(val reason: String?) : Notice
    data class Verify(val name: String) : Notice
}

data class UiState(val session: Session = Session(), val saving: Boolean = false, val notice: Notice? = null) {
    val plan get() = plan(session.dir, session.files)
    /** How many of this run's pieces are done. */
    val finished get() = if (session.phase == Phase.Converting) session.total - plan.units.size else 0
}

@OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
class MainViewModel(app: Application) : AndroidViewModel(app) {
    private val core: CoreApi = NativeCore
    private val store = SessionStore(File(app.filesDir, "session.json"))
    private val converter = Converter(app, core, File(app.filesDir, "work"))
    private val saver = Saver(app)
    private val disk = Dispatchers.IO.limitedParallelism(1)

    private val _ui = MutableStateFlow(UiState())
    val ui: StateFlow<UiState> = _ui

    private var convertJob: Job? = null

    /** Debug builds only: wait this long before each conversion, so that a test can kill the app in the middle. */
    var debugDelayMs = 0L

    private val session get() = _ui.value.session

    init {
        converter.root.mkdirs()
        // Whatever goes wrong while taking up the last session, the app must open.
        val read = store.load()
        val loaded = runCatching { usable(read ?: Session()) }.getOrElse { Session() }
        _ui.value = UiState(loaded)
        // Converted files are only cleared away when we know what we still need: not after a session we could not read.
        val known = read != null || !store.exists
        viewModelScope.launch(disk) {
            runCatching { saver.removeLeftovers() }
            runCatching {
                if (known) converter.purge(jobsOf(loaded))
                converter.root.walkTopDown().filter { it.isDirectory && it.name == "out" }.forEach { core.removeLeftovers(it, 3600) }
            }
        }
        if (loaded.phase == Phase.Converting) {
            when {
                plan(loaded.dir, loaded.files).units.isEmpty() -> update { it.copy(phase = Phase.Idle, files = emptyList()) }
                // It was taken up once already and got nowhere: do not try for ever. What is converted stays.
                loaded.resumes >= 1 -> finishRun()
                else -> {
                    // On disk before we start, so that a run that hangs or dies is not started a third time.
                    val s = loaded.copy(resumes = loaded.resumes + 1)
                    store.save(s)
                    _ui.value = UiState(s)
                    runLoop()
                }
            }
        }
    }

    /** Leave out what the screens could not show: a result without its files, a failure without its source. */
    private fun usable(s: Session) = s.copy(
        results = s.results.filter { r ->
            if (r.ok) r.outputs.any { it.role == Role.Photo } && r.outputs.all { File(it.path).exists() } else r.sources.isNotEmpty()
        },
    )

    private fun jobsOf(s: Session): Set<String> = s.results.map { it.id.substringBeforeLast('-') }.toSet() + s.job

    private fun update(f: (Session) -> Session) {
        val s = f(_ui.value.session)
        _ui.update { it.copy(session = s) }
        viewModelScope.launch(disk) { store.save(s) }
    }

    fun setDir(d: Dir) = update { it.copy(dir = d) }

    // ---- choosing ----

    fun addFiles(uris: List<Uri>) {
        viewModelScope.launch {
            val picked = withContext(Dispatchers.IO) { uris.map { describe(it) } }
            _ui.update { it.copy(notice = null) }
            update { s ->
                val known = s.files.map { it.uri }.toSet()
                s.copy(files = s.files + picked.filter { it.uri !in known })
            }
        }
    }

    private fun describe(uri: Uri): Picked {
        var name: String? = null
        var size = -1L
        if (uri.scheme == "file") {
            val f = File(uri.path.orEmpty()); name = f.name; size = f.length()
        } else runCatching {
            getApplication<Application>().contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { c ->
                if (c.moveToFirst()) {
                    name = c.getString(0)
                    size = if (c.isNull(1)) -1 else c.getLong(1)
                }
            }
        }
        val mime = runCatching { getApplication<Application>().contentResolver.getType(uri) }.getOrNull()
        return Picked(uri.toString(), name ?: uri.lastPathSegment ?: "file", size, mime)
    }

    fun removeFile(uri: String) = update { s -> s.copy(files = s.files.filter { it.uri != uri }) }

    // ---- converting ----

    /** Convert what can be converted; chosen files that cannot are left out. */
    fun convert() {
        val s = session
        if (convertJob?.isActive == true || s.phase == Phase.Converting) return
        val p = plan(s.dir, s.files)
        if (p.units.isEmpty()) return
        val job = "j" + System.currentTimeMillis()
        _ui.update { it.copy(notice = null) }
        update { it.copy(files = p.units.flatMap { u -> u.sources }, phase = Phase.Converting, job = job, total = p.units.size) }
        runLoop()
    }

    fun stop() {
        convertJob?.cancel()
    }

    private fun runLoop() {
        convertJob = viewModelScope.launch {
            try {
                while (isActive) {
                    val s = session
                    val units = plan(s.dir, s.files).units
                    val unit = units.firstOrNull() ?: break
                    val index = s.total - units.size
                    // Off the main thread: whatever this run does, the screen and its Stop button stay alive.
                    val stem = withContext(Dispatchers.IO) { uniqueStem(unit.stem, s.results.map { it.stem }) }
                    if (BuildConfig.DEBUG && debugDelayMs > 0) delay(debugDelayMs)
                    // Not cancellable: a conversion that has run must not be thrown away.
                    val r = withContext(Dispatchers.IO + NonCancellable) { converter.convert(s.job, index, s.dir, stem, unit.sources) }
                    // The person went back to the start meanwhile: this result belongs to nothing any more.
                    if (session.job != s.job || session.phase != Phase.Converting) {
                        File(r.outputs.firstOrNull()?.path ?: break).parentFile?.parentFile?.deleteRecursively()
                        break
                    }
                    update { it.copy(files = it.files - unit.sources.toSet(), results = it.results + r, resumes = 0) }
                }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                Log.w("StillMoves", "conversion run ended early", e)
            } finally {
                withContext(NonCancellable) { finishRun() }
            }
        }
    }

    /** The run is over: what was not converted (the person stopped it) is reported as interrupted. */
    private fun finishRun() {
        val s = session
        val left = plan(s.dir, s.files).units
        val interrupted = left.mapIndexed { i, u ->
            ItemResult("${s.job}-i${s.total - left.size + i}", u.stem, u.sources, false, failCode = "interrupted")
        }
        update { it.copy(files = emptyList(), results = it.results + interrupted, phase = Phase.Idle, resumes = 0) }
    }

    /** Put a failed item's files back among the chosen ones, to try again. */
    fun retry(id: String) = update { s ->
        val r = s.results.firstOrNull { it.id == id } ?: return@update s
        s.copy(results = s.results - r, files = s.files + r.sources.filter { p -> s.files.none { it.uri == p.uri } })
    }

    /** Drop a failed item; the person is going to choose another file. */
    fun discard(id: String) = update { s -> s.copy(results = s.results.filter { it.id != id }) }

    // ---- saving and sharing ----

    fun save() {
        if (_ui.value.saving || session.phase == Phase.Converting) return
        viewModelScope.launch {
            _ui.update { it.copy(saving = true, notice = null) }
            val todo = session.results.filter { it.ok && !it.saved }
            val need = todo.sumOf { it.bytes }
            val free = withContext(Dispatchers.IO) { saver.freeBytes() }
            if (need + Saver.MARGIN > free) {
                _ui.update { it.copy(saving = false, notice = Notice.NoSpace(need + Saver.MARGIN - free, todo.sumOf { r -> r.outputs.size })) }
                return@launch
            }
            var notice: Notice? = null
            for (r in todo) {
                try {
                    val saved = withContext(Dispatchers.IO + NonCancellable) { saver.save(r) }
                    update { s -> s.copy(results = s.results.map { if (it.id == r.id) saved else it }) }
                } catch (e: VerifyException) {
                    notice = Notice.Verify(e.name); break
                } catch (e: Exception) {
                    notice = if (isNoSpace(e)) {
                        val left = todo.filter { t -> session.results.first { it.id == t.id }.saved.not() }
                        val now = withContext(Dispatchers.IO) { saver.freeBytes() }
                        Notice.NoSpace(maxOf(1, left.sumOf { it.bytes } + Saver.MARGIN - now), left.sumOf { it.outputs.size })
                    } else Notice.SaveFailed(e.message)
                    break
                }
            }
            _ui.update { it.copy(saving = false, notice = notice) }
        }
    }

    /** Addresses for the system share sheet: the converted files in our own folder, handed out one by one. */
    fun shareUris(): List<Uri> = session.results.filter { it.ok }.flatMap { it.outputs }.map {
        FileProvider.getUriForFile(getApplication(), getApplication<Application>().packageName + ".share", File(it.path))
    }

    // ---- going back ----

    fun back() {
        val s = session
        when {
            s.phase == Phase.Converting -> stop()
            s.files.isNotEmpty() && s.results.isNotEmpty() -> update { it.copy(files = emptyList()) }
            s.files.isNotEmpty() || s.results.isNotEmpty() -> reset()
        }
    }

    /** Back to the start. Converted files that were not saved are gone; the originals were never touched. */
    fun reset() {
        convertJob?.cancel()
        _ui.update { it.copy(notice = null, saving = false) }
        update { Session(dir = it.dir) }
        viewModelScope.launch(disk) { converter.purge(emptySet()) }
    }

    // ---- debug builds only ----

    fun debugSeed(paths: List<String>, dir: Dir, convertNow: Boolean) {
        if (!BuildConfig.DEBUG) return
        reset()
        setDir(dir)
        viewModelScope.launch {
            val picked = withContext(Dispatchers.IO) { paths.map { describe(Uri.fromFile(File(it))) } }
            update { it.copy(files = picked) }
            if (convertNow) convert()
        }
    }
}

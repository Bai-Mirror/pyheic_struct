package com.dmwf994.stillmoves.ui

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.net.Uri
import androidx.compose.runtime.remember
import androidx.core.net.toUri
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.dmwf994.stillmoves.R
import com.dmwf994.stillmoves.model.Phase
import com.dmwf994.stillmoves.state.MainViewModel
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

@Composable
fun StillMovesApp(vm: MainViewModel) {
    val ui by vm.ui.collectAsStateWithLifecycle()
    val ctx = LocalContext.current
    var about by rememberSaveable { mutableStateOf(false) }
    // The system's file picker: it hands over the original files, not copies that a gallery app has re-encoded.
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris ->
        uris.forEach { runCatching { ctx.contentResolver.takePersistableUriPermission(it, Intent.FLAG_GRANT_READ_URI_PERMISSION) } }
        vm.addFiles(uris)
    }
    val openPicker = { picker.launch(arrayOf("image/*", "video/*")) }
    val s = ui.session
    val busy = about || s.phase == Phase.Converting || s.files.isNotEmpty() || s.results.isNotEmpty()
    BackHandler(enabled = busy) { if (about) about = false else vm.back() }

    StillMovesTheme {
        when {
            about -> AboutScreen { about = false }
            s.phase == Phase.Converting -> ConvertingScreen(s.dir, ui.finished, s.total, vm::stop)
            s.files.isNotEmpty() -> ChosenScreen(s.dir, ui.plan, s.results.isNotEmpty(), vm::removeFile, vm::convert, openPicker, vm::back)
            s.results.isNotEmpty() -> ResultScreen(
                s.dir, s.results, ui.saving, ui.notice, onSave = vm::save,
                onShare = {
                    val uris = vm.shareUris()
                    val send = if (uris.size == 1) Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, uris[0])
                    else Intent(Intent.ACTION_SEND_MULTIPLE).putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(uris))
                    // As files, not as pictures: apps that are offered "image/*" tend to treat the file as a picture and re-encode it.
                    send.setType("*/*").addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
                    ctx.startActivity(Intent.createChooser(send, null))
                },
                onAgain = vm::reset, onPick = { vm.reset(); openPicker() },
                onRetry = vm::retry, onReplace = { vm.discard(it); openPicker() }, onBack = vm::back,
            )
            else -> HomeScreen(s.dir, vm::setDir, openPicker) { about = true }
        }
    }
}

@Composable
fun AboutScreen(onBack: () -> Unit) {
    val ctx = LocalContext.current
    val version = remember0 { runCatching { ctx.packageManager.getPackageInfo(ctx.packageName, 0).versionName }.getOrNull().orEmpty() }
    val licenses by produceState("") {
        value = withContext(Dispatchers.IO) { runCatching { ctx.assets.open("licenses.txt").bufferedReader().readText() }.getOrDefault("") }
    }
    Page(stringResource(R.string.about), onBack) {
        Card {
            ZText(stringResource(R.string.app_name) + " · Still Moves", ZyType.heading)
            ZText(stringResource(R.string.version, version), ZyType.caption, color = Zy.c.inkMuted)
            Facts(listOf(
                Ic.ok to stringResource(R.string.about_no_data),
                Ic.ok to stringResource(R.string.about_no_permissions),
                Ic.ok to stringResource(R.string.about_readonly),
            ))
        }
        ContactCard(version)
        ZText(stringResource(R.string.licenses), ZyType.heading)
        Card {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                ZText(stringResource(R.string.licenses_intro), ZyType.caption, color = Zy.c.inkMuted)
                // one Text per paragraph: the licences are long
                licenses.split("\n\n").forEach { ZText(it, ZyType.caption.copy(fontFamily = androidx.compose.ui.text.font.FontFamily.Monospace, lineHeight = androidx.compose.ui.unit.TextUnit.Unspecified)) }
            }
        }
    }
}

const val CONTACT_EMAIL = "stillmoves@nymiro.moe"
const val PRIVACY_URL = "https://pyheic.dmwf994.com/privacy.html"
const val ISSUES_URL = "https://github.com/Bai-Mirror/pyheic_struct/issues"

/** A new mail whose subject is the app's name and version; nothing about the person, the phone or the photos. */
fun mailIntent(appName: String, version: String): Intent =
    Intent(Intent.ACTION_SENDTO, "mailto:$CONTACT_EMAIL?subject=${Uri.encode("$appName $version")}".toUri())

/** The privacy page and the two ways to ask. The pages open in the browser: this app has no network access of its own. */
@Composable
private fun ContactCard(version: String) {
    val ctx = LocalContext.current
    val app = stringResource(R.string.app_name)
    var copied by remember { mutableStateOf(false) }
    var problem by rememberSaveable { mutableStateOf<String?>(null) }
    val noMail = stringResource(R.string.contact_no_mail)
    val noBrowser = stringResource(R.string.contact_no_browser, "%s")
    fun open(intent: Intent, failed: String) {
        problem = try { ctx.startActivity(intent); null } catch (e: ActivityNotFoundException) { failed }
    }
    Card {
        ZyButton(stringResource(R.string.privacy_link), { open(Intent(Intent.ACTION_VIEW, PRIVACY_URL.toUri()), noBrowser.format(PRIVACY_URL)) }, kind = BtnKind.Outline)
        ZText(stringResource(R.string.contact_title), ZyType.heading)
        ZText(CONTACT_EMAIL, ZyType.numeric)
        ZyButton(stringResource(R.string.contact_mail), { open(mailIntent(app, version), noMail) }, kind = BtnKind.Outline)
        ZyButton(stringResource(if (copied) R.string.contact_copied else R.string.contact_copy), {
            ctx.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(app, CONTACT_EMAIL))
            copied = true
        }, kind = BtnKind.Ghost)
        ZyButton(stringResource(R.string.contact_github), { open(Intent(Intent.ACTION_VIEW, ISSUES_URL.toUri()), noBrowser.format(ISSUES_URL)) }, kind = BtnKind.Outline)
        problem?.let { ZText(it, ZyType.caption, color = Zy.c.inkMuted) }
    }
}

@Composable
private fun <T> remember0(f: () -> T): T = androidx.compose.runtime.remember { f() }

package com.dmwf994.stillmoves

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import com.dmwf994.stillmoves.model.Dir
import com.dmwf994.stillmoves.state.MainViewModel
import com.dmwf994.stillmoves.ui.StillMovesApp

class MainActivity : ComponentActivity() {
    private val vm: MainViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent { StillMovesApp(vm) }
        if (savedInstanceState == null) debugIntent(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        debugIntent(intent)
    }

    /** Debug builds only (the constant is false in release builds, so none of this reaches them): lets a script choose files. */
    private fun debugIntent(i: Intent) {
        if (!BuildConfig.DEBUG) return
        vm.debugDelayMs = i.getLongExtra("sm_delay_ms", vm.debugDelayMs)
        val paths = i.getStringExtra("sm_pick")?.split(',')?.filter { it.isNotBlank() } ?: return
        i.removeExtra("sm_pick")
        vm.debugSeed(paths, Dir.of(i.getStringExtra("sm_dir")), i.getBooleanExtra("sm_convert", false))
    }
}

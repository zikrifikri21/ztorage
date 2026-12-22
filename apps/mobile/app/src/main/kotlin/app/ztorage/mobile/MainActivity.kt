package app.ztorage.mobile

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import app.ztorage.mobile.data.ConnectionStore
import app.ztorage.mobile.data.Prefs
import app.ztorage.mobile.data.ThemeMode
import app.ztorage.mobile.ui.ZtorageApp
import app.ztorage.mobile.ui.theme.ZtorageTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        Prefs.init(this)
        ConnectionStore.init(this)
        app.ztorage.mobile.data.Links.install(this)
        setContent {
            val mode by Prefs.theme.collectAsState()
            ZtorageTheme(dark = when (mode) { ThemeMode.System -> isSystemInDarkTheme(); ThemeMode.Light -> false; ThemeMode.Dark -> true }) { ZtorageApp() }
        }
    }
}

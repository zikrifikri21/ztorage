package app.ztorage.mobile.data

import android.content.Context
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

enum class ThemeMode { System, Light, Dark }

/** App settings in SharedPreferences, exposed as StateFlows so the UI recomposes when one changes. Call [init] once at start. */
object Prefs {
    private lateinit var sp: android.content.SharedPreferences
    private val _theme = MutableStateFlow(ThemeMode.System)
    private val _hidden = MutableStateFlow(false)
    private val _grid = MutableStateFlow(true)
    private val _linkBg = MutableStateFlow(false)
    val theme: StateFlow<ThemeMode> = _theme
    /** Keep a foreground service alive so this device can receive files while the app is closed. */
    val linkBackground: StateFlow<Boolean> = _linkBg
    /** Show dot-files and folders (.thumbnails, .nomedia, ...). */
    val showHidden: StateFlow<Boolean> = _hidden
    /** Folders open as a grid of stack cards (true) or as a list (false). */
    val gridView: StateFlow<Boolean> = _grid

    fun init(ctx: Context) {
        if (::sp.isInitialized) return
        sp = ctx.applicationContext.getSharedPreferences("settings", Context.MODE_PRIVATE)
        _theme.value = runCatching { ThemeMode.valueOf(sp.getString("theme", "")!!) }.getOrDefault(ThemeMode.System)
        _hidden.value = sp.getBoolean("hidden", false)
        _grid.value = sp.getBoolean("grid", true)
        _linkBg.value = sp.getBoolean("linkBg", false)
    }

    /** Last Home screen as JSON, so the next launch paints at once and refreshes behind it. */
    var homeCache: String?
        get() = sp.getString("home", null)
        set(v) { sp.edit().putString("home", v).apply() }

    fun setTheme(m: ThemeMode) { _theme.value = m; sp.edit().putString("theme", m.name).apply() }
    fun setShowHidden(v: Boolean) { _hidden.value = v; sp.edit().putBoolean("hidden", v).apply() }
    fun setGridView(v: Boolean) { _grid.value = v; sp.edit().putBoolean("grid", v).apply() }
    fun setLinkBackground(v: Boolean) { _linkBg.value = v; sp.edit().putBoolean("linkBg", v).apply() }
}

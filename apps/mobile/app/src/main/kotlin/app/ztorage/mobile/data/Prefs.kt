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
    val theme: StateFlow<ThemeMode> = _theme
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
    }

    fun setTheme(m: ThemeMode) { _theme.value = m; sp.edit().putString("theme", m.name).apply() }
    fun setShowHidden(v: Boolean) { _hidden.value = v; sp.edit().putBoolean("hidden", v).apply() }
    fun setGridView(v: Boolean) { _grid.value = v; sp.edit().putBoolean("grid", v).apply() }
}

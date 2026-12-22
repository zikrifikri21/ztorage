package app.ztorage.mobile.ui

import androidx.annotation.DrawableRes
import app.ztorage.mobile.ui.components.MenuItem

/** One button of the glass action bar that floats above the bottom tabs. */
class BarAction(@DrawableRes val icon: Int, val label: String, val destructive: Boolean = false, val onClick: () -> Unit)

/** The floating glass action bar: [title] ("3 selected", "2 items to paste") plus its actions. null hides it. */
class ActionBar(val title: String, val actions: List<BarAction>, val onClose: (() -> Unit)? = null, val topAction: BarAction? = null)

/**
 * Everything a screen needs from the app shell. Glass surfaces (menus, dialogs, toasts, the action bar) have to be drawn by the
 * shell, as siblings ABOVE the layer that screens render into, so screens ask the shell to show them through this interface
 * instead of drawing them. `sourceId` is "local" for the phone or a cloud connection id (see Repository.repo(sourceId)).
 */
interface ShellActions {
    fun toast(message: String)
    fun openFolder(sourceId: String, path: String)
    fun openFile(sourceId: String, path: String)
    fun showDetail(sourceId: String, path: String)
    fun openSearch(sourceId: String, path: String)
    /** Glass menu under the top-right button. [target] is the path of the item it is for; that row stays highlighted while the menu is open. */
    fun showMenu(items: List<MenuItem>, target: String? = null)
    /** Glass text-input dialog (rename, new folder, new file). [onDone] gets the trimmed, non-blank text. */
    fun askName(title: String, hint: String, initial: String, confirm: String, onDone: (String) -> Unit)
    /** Glass yes/no dialog; [destructive] colours the confirm button red. */
    fun confirm(title: String, message: String, confirm: String, destructive: Boolean, onYes: () -> Unit)
    /** Pick a paired device, then send these local paths (files or folders) to it with Ztorage. */
    fun sendToDevice(paths: List<String>)
    /** Show, replace or (null) hide the floating action bar. */
    fun setActionBar(bar: ActionBar?)
    /** Bottom-nav and FAB are hidden while true (selection mode, search). */
    fun setImmersive(on: Boolean)
}

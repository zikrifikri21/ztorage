//! Explorer-style shell actions.
//!
//! Threading: call everything here from the UI thread. [`open`], [`open_with`] and
//! [`properties`] show Windows dialogs that expect a long-lived, message-pumping STA thread.
//! [`drag_out`] **must** run on the thread that owns the window, while the mouse button is down.
#![allow(dead_code)]

use std::ffi::OsString;
use std::path::PathBuf;

#[allow(unused_imports)]
pub use imp::{
    drag_out, is_default_folder_handler, open, open_terminal, open_with, properties, reveal_in_explorer, set_default_folder_handler,
};

/// The window that owns the mouse or has focus (call on the UI thread).
#[cfg(windows)]
pub fn window() -> isize {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, GetCapture};
    // SAFETY: plain queries for this thread's windows.
    unsafe {
        let w = GetCapture();
        if w.is_invalid() { GetActiveWindow().0 as isize } else { w.0 as isize }
    }
}

/// Mouse position in physical screen pixels.
#[cfg(windows)]
pub fn cursor_position() -> (i32, i32) {
    let mut p = Default::default();
    // SAFETY: valid out pointer.
    let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p) };
    (p.x, p.y)
}

/// True while the left button is held with the pointer outside this window's content.
#[cfg(windows)]
pub fn pointer_outside_window() -> bool {
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_LBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
    let (hwnd, (x, y)) = (HWND(window() as *mut _), cursor_position());
    let (mut p, mut r) = (POINT { x, y }, RECT::default());
    // SAFETY: valid pointers; a stale window handle only makes the calls fail.
    unsafe {
        GetKeyState(VK_LBUTTON.0.into()) < 0
            && ScreenToClient(hwnd, &mut p).as_bool()
            && GetClientRect(hwnd, &mut r).is_ok()
            && (p.x < 0 || p.y < 0 || p.x >= r.right || p.y >= r.bottom)
    }
}

/// Mouse position in this window, in physical pixels. Unlike the toolkit's, it is current during a drag from outside.
#[cfg(windows)]
pub fn cursor_in_window() -> Option<(i32, i32)> {
    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    let (x, y) = cursor_position();
    let mut p = POINT { x, y };
    // SAFETY: valid pointer; without a window the call just fails.
    unsafe { ScreenToClient(HWND(window() as *mut _), &mut p) }.as_bool().then_some((p.x, p.y))
}

#[cfg(not(windows))]
pub fn cursor_in_window() -> Option<(i32, i32)> {
    None
}
#[cfg(not(windows))]
pub fn window() -> isize {
    0
}
#[cfg(not(windows))]
pub fn cursor_position() -> (i32, i32) {
    (0, 0)
}
#[cfg(not(windows))]
pub fn pointer_outside_window() -> bool {
    false
}

/// The first argument after the program name that is an existing folder. Pass `std::env::args_os()`.
pub fn startup_dir(args: impl IntoIterator<Item = OsString>) -> Option<PathBuf> {
    args.into_iter().skip(1).find_map(|arg| {
        let mut path = PathBuf::from(&arg);
        if let Some(s) = arg.to_str() {
            if s.starts_with('-') {
                return None;
            }
            if cfg!(windows) {
                // `"C:\"` on a command line arrives as `C:"` (the backslash escapes the quote).
                if let Some(rest) = s.strip_suffix('"') {
                    path = PathBuf::from(format!("{rest}\\"));
                } else if s.len() == 2 && s.ends_with(':') {
                    path = PathBuf::from(format!("{s}\\"));
                }
            }
        }
        path.is_dir().then_some(path)
    })
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use windows::Win32::Foundation::{ERROR_CANCELLED, LPARAM, WIN32_ERROR, WPARAM};
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, OleInitialize, OleUninitialize};
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ, RRF_RT_REG_SZ, RegCloseKey, RegDeleteKeyValueW, RegDeleteKeyW, RegDeleteTreeW,
        RegGetValueW, RegOpenKeyExW, RegQueryInfoKeyW, RegSetKeyValueW,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, GetKeyState, VK_LBUTTON, VK_RBUTTON};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        BHID_DataObject, OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OPENASINFO, SEE_MASK_NOASYNC, SHCNE_ASSOCCHANGED, SHCNF_IDLIST,
        SHChangeNotify, SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHELLEXECUTEINFOW, SHOP_FILEPATH, SHObjectProperties,
        SHOpenWithDialog, SHParseDisplayName, ShellExecuteExW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL, WM_LBUTTONUP};
    use windows::core::{HRESULT, PCWSTR};

    use super::super::clipboard::{Com, wide};

    fn fail(path: &Path, e: impl std::fmt::Display) -> String {
        format!("{}: {e}", path.display())
    }

    /// A user pressing Cancel in a Windows dialog is not an error.
    fn cancellable(path: &Path, result: windows::core::Result<()>) -> Result<(), String> {
        match result {
            Err(e) if e.code() != HRESULT::from_win32(ERROR_CANCELLED.0) => Err(fail(path, e)),
            _ => Ok(()),
        }
    }

    /// Opens a file or folder with its default program.
    pub fn open(path: &Path) -> Result<(), String> {
        let _com = Com::new();
        let file = wide(path);
        // Programs expect to start in their own folder.
        let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).map(wide);
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC,
            lpFile: PCWSTR(file.as_ptr()),
            lpDirectory: dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // SAFETY: the strings outlive the call.
        cancellable(path, unsafe { ShellExecuteExW(&mut info) })
    }

    /// Shows the Windows "Open with" dialog.
    pub fn open_with(path: &Path) -> Result<(), String> {
        let _com = Com::new();
        let file = wide(path);
        let info =
            OPENASINFO { pcszFile: PCWSTR(file.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC };
        // SAFETY: `file` outlives the modal dialog.
        cancellable(path, unsafe { SHOpenWithDialog(None, &info) })
    }

    /// Shows the native Properties dialog.
    pub fn properties(path: &Path) -> Result<(), String> {
        let _com = Com::new();
        let file = wide(path);
        // SAFETY: `file` is NUL-terminated.
        let shown = unsafe { SHObjectProperties(None, SHOP_FILEPATH, PCWSTR(file.as_ptr()), None) };
        if shown.as_bool() { Ok(()) } else { Err(fail(path, "Could not show properties")) }
    }

    /// Owned shell item id list.
    struct Pidl(*mut ITEMIDLIST);

    impl Pidl {
        fn new(path: &Path) -> Result<Self, String> {
            let file = wide(path);
            let mut pidl = std::ptr::null_mut();
            // SAFETY: valid string and out pointer; the result is freed by Drop.
            unsafe { SHParseDisplayName(PCWSTR(file.as_ptr()), None, &mut pidl, 0, None) }.map_err(|e| fail(path, e))?;
            Ok(Pidl(pidl))
        }
    }

    impl Drop for Pidl {
        fn drop(&mut self) {
            // SAFETY: allocated by the shell with the COM allocator.
            unsafe { CoTaskMemFree(Some(self.0 as *const c_void)) }
        }
    }

    /// Opens an Explorer window with `path` selected.
    pub fn reveal_in_explorer(path: &Path) -> Result<(), String> {
        // Not SHOpenFolderAndSelectItems: it blocks the UI thread until Explorer answers and
        // fails with E_ABORT (0x80004004) when that window is closed meanwhile.
        Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", path.display())).spawn().map(drop).map_err(|e| fail(path, e))
    }

    /// Opens Windows Terminal in `dir`, or PowerShell if it is not installed.
    pub fn open_terminal(dir: &Path) -> Result<(), String> {
        const CREATE_NEW_CONSOLE: u32 = 0x10;
        // wt treats ';' as a command separator.
        let escaped = dir.to_string_lossy().replace(';', r"\;");
        if Command::new("wt.exe").arg("-d").arg(escaped).spawn().is_ok() {
            return Ok(());
        }
        Command::new("powershell.exe")
            .arg("-NoExit")
            .current_dir(dir)
            .creation_flags(CREATE_NEW_CONSOLE)
            .spawn()
            .map(drop)
            .map_err(|e| fail(dir, e))
    }

    /// Drags files out to Explorer or other programs. Blocks (modal loop) until dropped or
    /// cancelled; returns at once if no mouse button is down. Refresh the folder afterwards,
    /// the target may have moved the files.
    pub fn drag_out(paths: &[PathBuf]) -> Result<(), String> {
        // SAFETY: plain key state queries.
        let down = |vk: u16| unsafe { GetKeyState(vk.into()) } < 0;
        if paths.is_empty() || !(down(VK_LBUTTON.0) || down(VK_RBUTTON.0)) {
            return Ok(());
        }
        // SAFETY: balanced below; fails on a non-STA thread, which cannot drag anyway.
        unsafe { OleInitialize(None) }.map_err(|e| e.to_string())?;
        let result = drag(paths);
        // SAFETY: pairs with the OleInitialize above, after all COM objects are released.
        unsafe { OleUninitialize() };
        result
    }

    fn drag(paths: &[PathBuf]) -> Result<(), String> {
        let pidls = paths.iter().map(|p| Pidl::new(p)).collect::<Result<Vec<_>, _>>()?;
        let ids: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| p.0.cast_const()).collect();
        let err = |e: windows::core::Error| e.to_string();
        // SAFETY: the pidls stay alive for the whole drag; the shell supplies the data object
        // and (with no IDropSource) the drop source.
        unsafe {
            let items = SHCreateShellItemArrayFromIDLists(&ids).map_err(err)?;
            let data: windows::Win32::System::Com::IDataObject = items.BindToHandler(None, &BHID_DataObject).map_err(err)?;
            let window = GetCapture();
            let button_was_left = GetKeyState(VK_LBUTTON.0.into()) < 0;
            SHDoDragDrop(None, &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK).map_err(err)?;
            // OLE swallows the button release; without this the UI thinks it is still held.
            if button_was_left && !window.is_invalid() {
                let _ = PostMessageW(Some(window), WM_LBUTTONUP, WPARAM(0), LPARAM(0));
            }
        }
        Ok(())
    }

    // Default folder handler. Everything lives under HKCU\Software\Classes\{Directory,Drive}\shell:
    //   shell            (default) = "ztorage"
    //   shell\ztorage    PreviousDefault = what (default) was before, if anything
    //   shell\ztorage\command   (default) = "<exe>" "%1"
    const CLASSES: [&str; 2] = ["Directory", "Drive"];
    const VERB: &str = "ztorage";

    fn text(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn command_line() -> Result<String, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        Ok(format!("\"{}\" \"%1\"", exe.display()))
    }

    fn check(code: WIN32_ERROR) -> Result<(), String> {
        code.ok().map_err(|e| format!("Registry: {e}"))
    }

    /// `name` empty means the key's default value.
    fn read(key: &str, name: &str) -> Option<String> {
        let (key, name) = (text(key), text(name));
        let mut buf = vec![0u16; 4096];
        let mut bytes = (buf.len() * 2) as u32;
        // SAFETY: `bytes` is the size of `buf`.
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PCWSTR(key.as_ptr()),
                PCWSTR(name.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        }
        .ok()
        .ok()?;
        buf.truncate(bytes as usize / 2);
        while buf.last() == Some(&0) {
            buf.pop();
        }
        Some(String::from_utf16_lossy(&buf))
    }

    /// Creates the key if needed.
    fn write(key: &str, name: &str, value: &str) -> Result<(), String> {
        let (key, name, value) = (text(key), text(name), text(value));
        // SAFETY: the byte count matches `value`, terminator included.
        check(unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                PCWSTR(key.as_ptr()),
                PCWSTR(name.as_ptr()),
                REG_SZ.0,
                Some(value.as_ptr().cast()),
                (value.len() * 2) as u32,
            )
        })
    }

    fn delete_if_empty(key: &str) {
        let key = text(key);
        let mut handle = HKEY::default();
        let (mut subkeys, mut values) = (0u32, 0u32);
        // SAFETY: the handle is closed before the key is deleted.
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), None, KEY_READ, &mut handle).is_err() {
                return;
            }
            let info =
                RegQueryInfoKeyW(handle, None, None, None, Some(&mut subkeys), None, None, Some(&mut values), None, None, None, None);
            let _ = RegCloseKey(handle);
            if info.is_ok() && subkeys == 0 && values == 0 {
                let _ = RegDeleteKeyW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()));
            }
        }
    }

    fn enable_for(class: &str, command: &str) -> Result<(), String> {
        let shell = format!(r"Software\Classes\{class}\shell");
        let verb = format!(r"{shell}\{VERB}");
        write(&format!(r"{verb}\command"), "", command)?;
        write(&verb, "", "Open in Ztorage")?;
        match read(&shell, "") {
            Some(previous) if previous != VERB => write(&verb, "PreviousDefault", &previous)?,
            _ => {}
        }
        write(&shell, "", VERB)
    }

    fn disable_for(class: &str) -> Result<(), String> {
        let root = format!(r"Software\Classes\{class}");
        let shell = format!(r"{root}\shell");
        let verb = format!(r"{shell}\{VERB}");
        // Only undo the default if it is still ours.
        if read(&shell, "").as_deref() == Some(VERB) {
            match read(&verb, "PreviousDefault") {
                Some(previous) => write(&shell, "", &previous)?,
                None => {
                    let key = text(&shell);
                    // SAFETY: deletes only the default value of our HKCU key.
                    check(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr()), PCWSTR::null()) })?;
                }
            }
        }
        if read(&verb, "").is_some() {
            let key = text(&verb);
            // SAFETY: `verb` is our own subkey, never a shared one.
            check(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, PCWSTR(key.as_ptr())) })?;
        }
        delete_if_empty(&shell);
        delete_if_empty(&root);
        Ok(())
    }

    /// Makes (or stops making) this executable open folders and drives, for the current user only.
    pub fn set_default_folder_handler(enable: bool) -> Result<(), String> {
        let command = command_line()?;
        let result = CLASSES.iter().try_for_each(|class| if enable { enable_for(class, &command) } else { disable_for(class) });
        // SAFETY: no item arguments with SHCNE_ASSOCCHANGED.
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
        result
    }

    /// True if this executable, at its current location, opens both folders and drives.
    pub fn is_default_folder_handler() -> bool {
        command_line().is_ok_and(|command| {
            CLASSES.iter().all(|class| {
                let shell = format!(r"Software\Classes\{class}\shell");
                read(&shell, "").as_deref() == Some(VERB) && read(&format!(r"{shell}\{VERB}\command"), "").as_ref() == Some(&command)
            })
        })
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::{Path, PathBuf};

    fn unsupported() -> Result<(), String> {
        Err("This action is only supported on Windows".into())
    }

    /// Starts a helper detached from the app (its output is discarded), so closing a terminal that launched Ztorage cannot take it down.
    fn run(cmd: &str, args: &[&std::ffi::OsStr]) -> Result<(), String> {
        std::process::Command::new(cmd)
            .args(args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map(drop)
            .map_err(|e| format!("Could not run {cmd}: {e}"))
    }

    pub fn open(path: &Path) -> Result<(), String> {
        run(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }, &[path.as_os_str()])
    }

    pub fn open_with(path: &Path) -> Result<(), String> {
        open(path)
    }

    pub fn properties(_path: &Path) -> Result<(), String> {
        unsupported()
    }

    /// Finder highlights the file; elsewhere the containing folder opens.
    pub fn reveal_in_explorer(path: &Path) -> Result<(), String> {
        if cfg!(target_os = "macos") {
            return run("open", &["-R".as_ref(), path.as_os_str()]);
        }
        open(path.parent().unwrap_or(path))
    }

    pub fn open_terminal(dir: &Path) -> Result<(), String> {
        if cfg!(target_os = "macos") {
            return run("open", &["-a".as_ref(), "Terminal".as_ref(), dir.as_os_str()]);
        }
        let mut cwd = std::process::Command::new("x-terminal-emulator");
        cwd.current_dir(dir).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        cwd.spawn().map(drop).map_err(|e| format!("Could not open a terminal: {e}"))
    }

    pub fn drag_out(_paths: &[PathBuf]) -> Result<(), String> {
        unsupported()
    }

    pub fn set_default_folder_handler(_enable: bool) -> Result<(), String> {
        unsupported()
    }

    pub fn is_default_folder_handler() -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_dir_picks_a_folder() {
        let dir = std::env::temp_dir();
        let args = |v: &[OsString]| v.to_vec();
        let exe: OsString = "ztorage".into();
        assert_eq!(startup_dir(args(&[dir.clone().into()])), None); // argv[0] is skipped
        assert_eq!(startup_dir(args(&[exe.clone(), "--x".into(), "no-such".into(), dir.clone().into()])), Some(dir));
        if cfg!(windows) {
            assert_eq!(startup_dir(args(&[exe, "C:\"".into()])), Some(PathBuf::from("C:\\")));
        }
    }
}

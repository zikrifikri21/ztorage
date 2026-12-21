//! The real Windows context menu (shell extensions included) for files in one folder.
#![allow(dead_code)]

use std::path::PathBuf;

/// Shows the Explorer context menu for `paths` (all in the same folder) at a point in
/// physical screen pixels, and runs the chosen command. Dismissing the menu is `Ok`.
///
/// Threading: call on the thread that owns `hwnd` (the egui UI thread), which must be
/// a single-threaded COM apartment (winit's default with drag and drop enabled). It
/// blocks in a modal message loop until the menu closes. "Rename" needs an Explorer
/// view and does nothing here; rescan the folder afterwards, a command may change it.
#[cfg(windows)]
pub fn context_menu(hwnd: isize, paths: &[PathBuf], screen_x: i32, screen_y: i32) -> Result<(), String> {
    win::show(hwnd, paths, screen_x, screen_y)
}

#[cfg(not(windows))]
pub fn context_menu(_hwnd: isize, _paths: &[PathBuf], _screen_x: i32, _screen_y: i32) -> Result<(), String> {
    Err("The system context menu is only available on Windows".into())
}

#[cfg(windows)]
mod win {
    use std::path::PathBuf;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RPC_E_CHANGED_MODE, WPARAM};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoTaskMemFree};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        CMF_EXPLORE, CMF_EXTENDEDVERBS, CMF_NORMAL, CMINVOKECOMMANDINFO, CMINVOKECOMMANDINFOEX, DefSubclassProc, IContextMenu,
        IContextMenu2, IContextMenu3, IShellFolder, RemoveWindowSubclass, SHBindToParent, SHParseDisplayName, SetWindowSubclass,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreatePopupMenu, DestroyMenu, HMENU, PostMessageW, SW_SHOWNORMAL, SetForegroundWindow, TPM_RETURNCMD, TPM_RIGHTBUTTON,
        TrackPopupMenuEx, WM_DRAWITEM, WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR, WM_NULL,
    };
    use windows_core::{HSTRING, Interface, PCSTR, PCWSTR};

    const SUBCLASS_ID: usize = 0x5A54;
    const FIRST_ID: u32 = 1;
    // From shellapi.h; the windows crate does not expose them under these features.
    const CMIC_MASK_UNICODE: u32 = 0x4000;
    const CMIC_MASK_PTINVOKE: u32 = 0x2000_0000;

    struct Pidl(*mut ITEMIDLIST);
    impl Drop for Pidl {
        fn drop(&mut self) {
            // SAFETY: allocated by SHParseDisplayName.
            unsafe { CoTaskMemFree(Some(self.0 as *const _)) }
        }
    }

    struct Menu(HMENU);
    impl Drop for Menu {
        fn drop(&mut self) {
            // SAFETY: we created it.
            unsafe {
                let _ = DestroyMenu(self.0);
            }
        }
    }

    struct Handlers {
        v2: Option<IContextMenu2>,
        v3: Option<IContextMenu3>,
    }

    /// Lets the shell fill "Send to" / "Open with" and draw owner-drawn items.
    unsafe extern "system" fn forward(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, data: usize) -> LRESULT {
        // SAFETY: `data` points to the `Handlers` that outlives the subclass.
        unsafe {
            let handlers = &*(data as *const Handlers);
            if matches!(msg, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
                // For WM_DRAWITEM/MEASUREITEM, wparam != 0 means a control, not a menu.
                let for_control = matches!(msg, WM_DRAWITEM | WM_MEASUREITEM) && wparam.0 != 0;
                if !for_control {
                    if let Some(cm) = &handlers.v3 {
                        let mut result = LRESULT(0);
                        if cm.HandleMenuMsg2(msg, wparam, lparam, Some(&mut result)).is_ok() {
                            return result;
                        }
                    } else if let Some(cm) = &handlers.v2
                        && msg != WM_MENUCHAR
                        && cm.HandleMenuMsg(msg, wparam, lparam).is_ok()
                    {
                        return LRESULT(isize::from(msg != WM_INITMENUPOPUP));
                    }
                }
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
    }

    pub(super) fn show(hwnd: isize, paths: &[PathBuf], x: i32, y: i32) -> Result<(), String> {
        let first = paths.first().ok_or("Nothing selected")?;
        if paths.iter().any(|p| p.parent() != first.parent()) {
            return Err("The selected items are not in the same folder".into());
        }
        let err = |e: windows_core::Error| e.message();
        let hwnd = HWND(hwnd as *mut _);

        // SAFETY: plain FFI; the PIDLs, menu and handlers outlive every use below.
        unsafe {
            if CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) == RPC_E_CHANGED_MODE {
                return Err("The context menu needs a single-threaded COM apartment".into());
            }

            let mut pidls = Vec::with_capacity(paths.len());
            let mut children: Vec<*const ITEMIDLIST> = Vec::with_capacity(paths.len());
            let mut folder: Option<IShellFolder> = None;
            for path in paths {
                let path = std::path::absolute(path).map_err(|e| e.to_string())?;
                let mut pidl = Pidl(std::ptr::null_mut());
                SHParseDisplayName(&HSTRING::from(path.as_os_str()), None, &mut pidl.0, 0, None).map_err(err)?;
                let mut child: *mut ITEMIDLIST = std::ptr::null_mut();
                let parent: IShellFolder = SHBindToParent(pidl.0, Some(&mut child)).map_err(err)?;
                folder.get_or_insert(parent);
                children.push(child); // points into `pidl`
                pidls.push(pidl);
            }
            let folder = folder.ok_or("Nothing selected")?;
            let cm: IContextMenu = folder.GetUIObjectOf(hwnd, &children, None).map_err(err)?;

            let menu = Menu(CreatePopupMenu().map_err(err)?);
            let mut flags = CMF_NORMAL | CMF_EXPLORE;
            if GetKeyState(i32::from(VK_SHIFT.0)) < 0 {
                flags |= CMF_EXTENDEDVERBS;
            }
            cm.QueryContextMenu(menu.0, 0, FIRST_ID, 0x7FFF, flags).ok().map_err(err)?;

            let handlers = Box::new(Handlers { v2: cm.cast().ok(), v3: cm.cast().ok() });
            let data = &raw const *handlers as usize;
            if !SetWindowSubclass(hwnd, Some(forward), SUBCLASS_ID, data).as_bool() {
                return Err("Could not hook the window for the context menu".into());
            }
            // Without this the menu does not close when clicking elsewhere.
            let _ = SetForegroundWindow(hwnd);
            let chosen = TrackPopupMenuEx(menu.0, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, x, y, hwnd, None).0 as u32;
            let _ = RemoveWindowSubclass(hwnd, Some(forward), SUBCLASS_ID);
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            if chosen < FIRST_ID {
                return Ok(());
            }

            // MAKEINTRESOURCE: the menu offset travels in the pointer value.
            let verb = (chosen - FIRST_ID) as usize;
            let info = CMINVOKECOMMANDINFOEX {
                cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                fMask: CMIC_MASK_UNICODE | CMIC_MASK_PTINVOKE,
                hwnd,
                lpVerb: PCSTR(verb as *const u8),
                lpVerbW: PCWSTR(verb as *const u16),
                nShow: SW_SHOWNORMAL.0,
                ptInvoke: POINT { x, y },
                ..Default::default()
            };
            cm.InvokeCommand((&raw const info).cast::<CMINVOKECOMMANDINFO>()).map_err(err)
        }
    }
}

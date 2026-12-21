//! Interop with Explorer's file clipboard (CF_HDROP) and shell copy/move (IFileOperation).
//!
//! - [`set_files`] / [`get_files`]: quick, call from any thread. `set_files(&[], _)` empties the
//!   clipboard (do that after pasting a cut, like Explorer does).
//! - [`paste_into`]: blocks while Windows shows its progress/conflict dialogs; run it on a
//!   background thread. It initialises COM itself.
#![allow(dead_code)]

#[cfg(windows)]
pub(super) use imp::{Com, wide};
#[allow(unused_imports)]
pub use imp::{get_files, paste_into, set_files};

#[cfg(windows)]
mod imp {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};

    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::UI::Shell::{
        DragQueryFileW, FOF_ALLOWUNDO, FOF_RENAMEONCOLLISION, FOFX_ADDUNDORECORD, FileOperation, HDROP, IFileOperation, IShellItem,
        SHCreateItemFromParsingName,
    };
    use windows::core::{PCWSTR, w};

    const CF_HDROP: u32 = 15;
    const DROPEFFECT_COPY: u32 = 1;
    const DROPEFFECT_MOVE: u32 = 2;
    const DROPEFFECT_LINK: u32 = 4;

    /// NUL-terminated UTF-16 form of a path, in the shape the shell accepts
    /// (backslashes only, no `\\?\` prefix).
    pub(in super::super) fn wide(path: &Path) -> Vec<u16> {
        let mut w: Vec<u16> = path.as_os_str().encode_wide().map(|c| if c == u16::from(b'/') { u16::from(b'\\') } else { c }).collect();
        let verbatim: Vec<u16> = r"\\?\".encode_utf16().collect();
        if w.starts_with(&verbatim) {
            let unc: Vec<u16> = r"\\?\UNC\".encode_utf16().collect();
            if w.starts_with(&unc) {
                w.drain(2..unc.len()); // keep the leading "\\"
            } else if w.get(5) == Some(&u16::from(b':')) {
                w.drain(..verbatim.len());
            }
        }
        w.push(0);
        w
    }

    /// COM apartment for the current thread, released on drop.
    pub(in super::super) struct Com(bool);

    impl Com {
        pub(in super::super) fn new() -> Self {
            // SAFETY: balanced by CoUninitialize only when this call succeeded. A thread already
            // in another apartment (RPC_E_CHANGED_MODE) keeps it.
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
            Com(hr.is_ok())
        }
    }

    impl Drop for Com {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: pairs with the successful CoInitializeEx above.
                unsafe { CoUninitialize() }
            }
        }
    }

    struct Clipboard;

    impl Clipboard {
        fn open() -> Result<Self, String> {
            // Another process may hold the clipboard for a moment.
            let mut last = String::new();
            for _ in 0..10 {
                // SAFETY: closed by Drop.
                match unsafe { OpenClipboard(None) } {
                    Ok(()) => return Ok(Clipboard),
                    Err(e) => last = e.to_string(),
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(format!("Could not open the clipboard: {last}"))
        }
    }

    impl Drop for Clipboard {
        fn drop(&mut self) {
            // SAFETY: the clipboard was opened by this guard.
            let _ = unsafe { CloseClipboard() };
        }
    }

    /// CF_HDROP payload: a 20-byte DROPFILES header, then NUL-terminated paths, then one more NUL.
    fn hdrop_bytes(paths: &[PathBuf]) -> Vec<u8> {
        // pFiles = 20, pt = (0, 0), fNC = 0, fWide = 1
        let mut out: Vec<u8> = [20u32, 0, 0, 0, 1].iter().flat_map(|v| v.to_le_bytes()).collect();
        for p in paths {
            out.extend(wide(p).iter().flat_map(|c| c.to_le_bytes()));
        }
        out.extend([0, 0]);
        out
    }

    fn global(bytes: &[u8]) -> Result<HGLOBAL, String> {
        // SAFETY: the block is at least bytes.len() long and is locked while written.
        unsafe {
            let h = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).map_err(|e| e.to_string())?;
            let p = GlobalLock(h);
            if p.is_null() {
                let _ = GlobalFree(Some(h));
                return Err("Out of memory".into());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p.cast(), bytes.len());
            let _ = GlobalUnlock(h); // "fails" when the lock count reaches zero
            Ok(h)
        }
    }

    fn put(format: u32, bytes: &[u8]) -> Result<(), String> {
        let h = global(bytes)?;
        // SAFETY: the clipboard is open (caller holds the guard). On success the system owns `h`.
        unsafe {
            SetClipboardData(format, Some(HANDLE(h.0))).map(drop).map_err(|e| {
                let _ = GlobalFree(Some(h));
                e.to_string()
            })
        }
    }

    fn drop_effect_format() -> u32 {
        // SAFETY: constant, NUL-terminated name.
        unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) }
    }

    /// Puts files on the clipboard so Explorer (and Ztorage) can paste them.
    pub fn set_files(paths: &[PathBuf], cut: bool) -> Result<(), String> {
        let _clip = Clipboard::open()?;
        // SAFETY: the clipboard is open.
        unsafe { EmptyClipboard() }.map_err(|e| e.to_string())?;
        if paths.is_empty() {
            return Ok(());
        }
        let effect = if cut { DROPEFFECT_MOVE } else { DROPEFFECT_COPY | DROPEFFECT_LINK };
        put(CF_HDROP, &hdrop_bytes(paths))?;
        put(drop_effect_format(), &effect.to_le_bytes())
    }

    fn query(drop: HDROP) -> Vec<PathBuf> {
        // SAFETY: `drop` is a valid CF_HDROP block; buffers are sized from the reported length.
        unsafe {
            let count = DragQueryFileW(drop, u32::MAX, None);
            (0..count)
                .map(|i| {
                    let len = DragQueryFileW(drop, i, None) as usize;
                    let mut buf = vec![0u16; len + 1];
                    let got = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
                    PathBuf::from(OsString::from_wide(&buf[..got]))
                })
                .collect()
        }
    }

    /// Files currently on the clipboard and whether they were cut. `None` if there are none.
    pub fn get_files() -> Option<(Vec<PathBuf>, bool)> {
        let _clip = Clipboard::open().ok()?;
        // SAFETY: the clipboard stays open while the returned handles are read.
        unsafe {
            let files = query(HDROP(GetClipboardData(CF_HDROP).ok()?.0));
            let cut = GetClipboardData(drop_effect_format()).is_ok_and(|h| {
                let h = HGLOBAL(h.0);
                if GlobalSize(h) < 4 {
                    return false;
                }
                let p = GlobalLock(h);
                if p.is_null() {
                    return false;
                }
                let effect = p.cast::<u32>().read_unaligned();
                let _ = GlobalUnlock(h);
                effect & DROPEFFECT_MOVE != 0
            });
            (!files.is_empty()).then_some((files, cut))
        }
    }

    fn item(path: &Path) -> Result<IShellItem, String> {
        let w = wide(path);
        // SAFETY: `w` is NUL-terminated and outlives the call.
        unsafe { SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None) }.map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Copies (or moves, `mv`) `paths` into the folder `dest` with the Windows file operation
    /// engine. Blocks. A cancelled or partly skipped operation is an `Err`.
    pub fn paste_into(dest: &Path, paths: &[PathBuf], mv: bool) -> Result<(), String> {
        let _com = Com::new();
        let in_dest = |p: &PathBuf| p.parent() == Some(dest);
        // Moving something into the folder it is already in is a no-op.
        let paths: Vec<&PathBuf> = paths.iter().filter(|p| !(mv && in_dest(p))).collect();
        if paths.is_empty() {
            return Ok(());
        }
        let target = item(dest)?;
        let err = |e: windows::core::Error| e.to_string();
        // SAFETY: plain COM calls on objects owned by this thread.
        unsafe {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(err)?;
            let mut flags = FOF_ALLOWUNDO | FOFX_ADDUNDORECORD;
            // Pasting a copy next to the original makes "name - Copy" instead of failing.
            if paths.iter().any(|p| in_dest(p)) {
                flags |= FOF_RENAMEONCOLLISION;
            }
            op.SetOperationFlags(flags).map_err(err)?;
            for p in paths {
                let source = item(p)?;
                if mv {
                    op.MoveItem(&source, &target, PCWSTR::null(), None).map_err(err)?;
                } else {
                    op.CopyItem(&source, &target, PCWSTR::null(), None).map_err(err)?;
                }
            }
            op.PerformOperations().map_err(err)?;
            if op.GetAnyOperationsAborted().map_err(err)?.as_bool() {
                return Err("The operation was cancelled or some items were skipped".into());
            }
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        // Parses our payload with the shell's own reader; the real clipboard is not touched.
        #[test]
        fn hdrop_round_trip() {
            let paths = vec![PathBuf::from(r"C:\a b\ü.txt"), PathBuf::from(r"D:\dir")];
            let h = global(&hdrop_bytes(&paths)).unwrap();
            assert_eq!(query(HDROP(h.0)), paths);
            // SAFETY: allocated above, not handed to anyone.
            let _ = unsafe { GlobalFree(Some(h)) };
        }

        #[test]
        fn wide_normalises() {
            let s = |p: &str| String::from_utf16(&wide(Path::new(p))).unwrap();
            assert_eq!(s(r"\\?\C:\a/b"), "C:\\a\\b\0");
            assert_eq!(s(r"\\?\UNC\srv\share"), "\\\\srv\\share\0");
        }

        #[test]
        fn copy_and_move_in_temp_dir() {
            let root = std::env::temp_dir().join(format!("ztorage-paste-{}", std::process::id()));
            let (a, b) = (root.join("a"), root.join("b"));
            std::fs::create_dir_all(&a).unwrap();
            std::fs::create_dir_all(&b).unwrap();
            std::fs::write(a.join("f.txt"), "x").unwrap();

            paste_into(&b, &[a.join("f.txt")], false).unwrap();
            assert!(a.join("f.txt").exists() && b.join("f.txt").exists());
            // Copy next to itself gets a new name, move onto itself does nothing.
            paste_into(&a, &[a.join("f.txt")], false).unwrap();
            assert_eq!(std::fs::read_dir(&a).unwrap().count(), 2);
            paste_into(&a, &[a.join("f.txt")], true).unwrap();
            assert!(a.join("f.txt").exists());

            std::fs::remove_file(b.join("f.txt")).unwrap();
            paste_into(&b, &[a.join("f.txt")], true).unwrap();
            assert!(!a.join("f.txt").exists() && b.join("f.txt").exists());
            std::fs::remove_dir_all(&root).unwrap();
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::path::{Path, PathBuf};

    const UNSUPPORTED: &str = "The file clipboard is only supported on Windows";

    pub fn set_files(_paths: &[PathBuf], _cut: bool) -> Result<(), String> {
        Err(UNSUPPORTED.into())
    }

    pub fn get_files() -> Option<(Vec<PathBuf>, bool)> {
        None
    }

    pub fn paste_into(_dest: &Path, _paths: &[PathBuf], _mv: bool) -> Result<(), String> {
        Err(UNSUPPORTED.into())
    }
}

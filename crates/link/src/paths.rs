//! Confine received names to a destination folder.
use crate::error::{LinkError, Result};
use std::path::{Path, PathBuf};

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4",
    "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

fn bad(rel: &str, why: &str) -> LinkError {
    LinkError::Path(format!("{rel:?}: {why}"))
}

/// Join a '/'-separated relative path under `root`, rejecting anything that could escape it.
pub fn safe_join(root: &Path, rel: &str) -> Result<PathBuf> {
    if rel.is_empty() || rel.contains('\0') {
        return Err(bad(rel, "empty or NUL"));
    }
    if rel.contains('\\') || rel.starts_with('/') || rel.as_bytes().get(1) == Some(&b':') {
        return Err(bad(rel, "absolute or drive path"));
    }
    let mut out = root.to_path_buf();
    for part in rel.trim_end_matches('/').split('/') {
        if part.is_empty() || part == "." || part == ".." || part.len() > 255 || part.contains(':') {
            return Err(bad(rel, "bad component"));
        }
        let stem = part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        if RESERVED.contains(&stem.as_str())
            || part.ends_with(' ')
            || part.ends_with('.')
            || part.chars().any(|c| c.is_control() || "<>\"|?*".contains(c))
        {
            return Err(bad(rel, "reserved or invalid name"));
        }
        out.push(part);
    }
    Ok(out)
}

/// `a.txt` -> `a (2).txt` -> `a (3).txt` … the first path that does not exist yet.
pub fn unique_name(dir: &Path, name: &str) -> PathBuf {
    unique_name_where(dir, name, |p| p.exists())
}

/// Same, with a caller-supplied "is this taken" test (the receiver also avoids names used earlier in the same offer).
pub fn unique_name_where(dir: &Path, name: &str, taken: impl Fn(&Path) -> bool) -> PathBuf {
    let first = dir.join(name);
    if !taken(&first) {
        return first;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    (2..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !taken(p)).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_join_rejects_traversal() {
        let root = Path::new("/dl");
        for bad in ["../x", "/etc/x", "C:\\x", "C:/x", "a/../../b", "CON", "a/nul.txt", "a\0b", "a\\b", "", "a//b", "x/./y"] {
            assert!(safe_join(root, bad).is_err(), "{bad:?} accepted");
        }
        assert_eq!(safe_join(root, "a/b.txt").unwrap(), Path::new("/dl/a/b.txt"));
        assert_eq!(safe_join(root, "dir/").unwrap(), Path::new("/dl/dir"));
    }

    #[test]
    fn unique_name_adds_suffix() {
        let d = std::env::temp_dir().join(format!("zlink-un-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(unique_name(&d, "a.txt"), d.join("a.txt"));
        std::fs::write(d.join("a.txt"), b"x").unwrap();
        assert_eq!(unique_name(&d, "a.txt"), d.join("a (2).txt"));
        std::fs::write(d.join("a (2).txt"), b"x").unwrap();
        assert_eq!(unique_name(&d, "a.txt"), d.join("a (3).txt"));
    }
}

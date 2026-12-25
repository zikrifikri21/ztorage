//! Native features for folders on this computer (the File Explorer side of Ztorage).
//! One file per area; every public function exists on all platforms (non-Windows may return an error).
pub mod archive;
pub mod clipboard;
pub mod drives;
pub mod hotspot;
pub mod menu;
pub mod search;
pub mod shell;
pub mod thumbs;

//! The filesystem as a port: what deleting an image needs, so the viewer is driven by a
//! fake in tests. [`RealFiles`] is the real one.

use std::fs;
use std::io;
use std::path::Path;

#[cfg(test)]
mod tests;

/// Where images are deleted.
pub trait Files {
    /// Removes the file at `path` (a symlink itself, not what it points to).
    ///
    /// # Errors
    ///
    /// When the file can't be removed.
    fn remove(&self, path: &Path) -> io::Result<()>;
}

/// The filesystem.
#[derive(Debug, Clone, Copy, Default)]
pub struct RealFiles;

impl Files for RealFiles {
    fn remove(&self, path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }
}

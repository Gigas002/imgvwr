//! Directory-based image list with prev/next navigation.
//!
//! [`Navigator`] scans a directory for supported image files (determined by
//! enabled Cargo features), sorts them by filename, and tracks the current
//! position. Wrap-around is always enabled.

#[cfg(test)]
mod tests;

use std::{
    cmp::Ordering,
    ffi::OsStr,
    io,
    path::{Path, PathBuf},
};

/// An ordered list of image paths in a directory with a current-position
/// cursor.
pub struct Navigator {
    /// Sorted list of supported image paths found in the scanned directory.
    pub paths: Vec<PathBuf>,
    /// Index into `paths` for the currently displayed image.
    pub current: usize,
}

impl Navigator {
    /// Build a [`Navigator`] from a file or directory path.
    ///
    /// - If `p` is a **file**: scans its directory (the current one for a bare
    ///   file name) and starts at `p`. `p` is listed even when its extension
    ///   is not one the scan recognises, since the user asked for it.
    /// - If `p` is a **directory**: scans it; cursor starts at index `0`.
    ///
    /// Returns an error if the directory cannot be read or contains no
    /// supported image files.
    pub fn from_path(p: &Path) -> io::Result<Navigator> {
        if p.is_dir() {
            return Self::from_list(scan_dir(p)?, 0);
        }

        // A missing file is an error, not a cue to show its neighbours.
        std::fs::metadata(p).map_err(|e| with_path(p, e))?;
        let dir = parent_dir(p);
        let mut paths = scan_dir(dir)?;
        let name = p
            .file_name()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "path has no file name"))?;
        let current = match paths.iter().position(|q| q.file_name() == Some(name)) {
            Some(i) => i,
            None => {
                let file = dir.join(name);
                let i = paths.partition_point(|q| {
                    natural_cmp_opt(q.file_name(), Some(name)) == Ordering::Less
                });
                paths.insert(i, file);
                i
            }
        };
        Self::from_list(paths, current)
    }

    /// Build a [`Navigator`] from command-line paths.
    ///
    /// A single path behaves like [`Navigator::from_path`]. Several paths are
    /// browsed in the order given, each directory contributing its supported
    /// images, and the cursor starts at the first.
    pub fn from_paths(paths: &[PathBuf]) -> io::Result<Navigator> {
        match paths {
            [] => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "no image paths given",
            )),
            [one] => Self::from_path(one),
            many => {
                let mut list = Vec::new();
                for p in many {
                    if p.is_dir() {
                        list.extend(scan_dir(p)?);
                    } else {
                        std::fs::metadata(p).map_err(|e| with_path(p, e))?;
                        list.push(p.clone());
                    }
                }
                Self::from_list(list, 0)
            }
        }
    }

    fn from_list(paths: Vec<PathBuf>, current: usize) -> io::Result<Navigator> {
        if paths.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "no supported images found",
            ));
        }
        Ok(Navigator { paths, current })
    }

    /// Return the path of the currently selected image.
    pub fn current(&self) -> &Path {
        &self.paths[self.current]
    }

    /// Advance to the next image, wrapping around to the first after the last.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> &Path {
        self.current = (self.current + 1) % self.paths.len();
        &self.paths[self.current]
    }

    /// Remove the current entry from the list and advance to the next image.
    /// Returns the new current path, or `None` if the list is now empty.
    pub fn remove_current(&mut self) -> Option<&Path> {
        self.paths.remove(self.current);
        if self.paths.is_empty() {
            return None;
        }
        if self.current >= self.paths.len() {
            self.current = self.paths.len() - 1;
        }
        Some(&self.paths[self.current])
    }

    /// Step back to the previous image, wrapping around to the last before the
    /// first.
    pub fn prev(&mut self) -> &Path {
        self.current = self.current.checked_sub(1).unwrap_or(self.paths.len() - 1);
        &self.paths[self.current]
    }
}

/// `e` with `path` in front, so the message says which file it is about.
fn with_path(path: &Path, e: io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("{}: {e}", path.display()))
}

/// Directory holding `p`; `.` for a bare file name.
fn parent_dir(p: &Path) -> &Path {
    match p.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    }
}

/// Supported images in `dir`, sorted naturally by file name.
fn scan_dir(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| with_path(dir, e))?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| is_supported(p))
        .collect();
    paths.sort_by(|a, b| natural_cmp_opt(a.file_name(), b.file_name()));
    Ok(paths)
}

fn natural_cmp_opt(a: Option<&OsStr>, b: Option<&OsStr>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => natural_cmp(a, b),
        (a, b) => a.cmp(&b),
    }
}

/// Natural filename comparison: ASCII digit runs compare numerically without
/// overflowing on arbitrary lengths, non-digit ASCII compares case-insensitively,
/// and ties break deterministically by raw byte order (`A.png` before `a.png`,
/// `img01.png` before `img1.png`).
pub fn natural_cmp(a: &OsStr, b: &OsStr) -> Ordering {
    let ab = a.as_encoded_bytes();
    let bb = b.as_encoded_bytes();
    let (mut i, mut j) = (0, 0);

    while i < ab.len() && j < bb.len() {
        if ab[i].is_ascii_digit() && bb[j].is_ascii_digit() {
            let a_start = i;
            while i < ab.len() && ab[i].is_ascii_digit() {
                i += 1;
            }
            let b_start = j;
            while j < bb.len() && bb[j].is_ascii_digit() {
                j += 1;
            }
            let a_sig = trim_leading_zeros(&ab[a_start..i]);
            let b_sig = trim_leading_zeros(&bb[b_start..j]);
            match a_sig.len().cmp(&b_sig.len()).then_with(|| a_sig.cmp(b_sig)) {
                Ordering::Equal => {}
                ord => return ord,
            }
        } else {
            let ca = ab[i].to_ascii_lowercase();
            let cb = bb[j].to_ascii_lowercase();
            match ca.cmp(&cb) {
                Ordering::Equal => {
                    i += 1;
                    j += 1;
                }
                ord => return ord,
            }
        }
    }

    (ab.len() - i).cmp(&(bb.len() - j)).then_with(|| ab.cmp(bb))
}

fn trim_leading_zeros(digits: &[u8]) -> &[u8] {
    let first_nonzero = digits
        .iter()
        .position(|&b| b != b'0')
        .unwrap_or(digits.len());
    &digits[first_nonzero..]
}

fn is_supported(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());

    match ext.as_deref() {
        #[cfg(feature = "png")]
        Some("png") => true,
        #[cfg(feature = "jpeg")]
        Some("jpg") | Some("jpeg") => true,
        #[cfg(feature = "webp")]
        Some("webp") => true,
        #[cfg(any(feature = "avif", feature = "avif-anim"))]
        Some("avif") => true,
        #[cfg(feature = "jxl")]
        Some("jxl") => true,
        #[cfg(feature = "gif")]
        Some("gif") => true,
        _ => false,
    }
}

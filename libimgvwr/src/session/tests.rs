use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};

use super::*;

#[derive(Default)]
struct FakeFiles {
    fail: Option<io::ErrorKind>,
    removed: RefCell<Vec<PathBuf>>,
}

impl Files for FakeFiles {
    fn remove(&self, path: &Path) -> io::Result<()> {
        self.removed.borrow_mut().push(path.to_path_buf());
        match self.fail {
            Some(kind) => Err(io::Error::new(kind, "refused")),
            None => Ok(()),
        }
    }
}

const KEY_Q: Key = Key(1);
const KEY_LEFT_ROT: Key = Key(2);
const KEY_RIGHT_ROT: Key = Key(3);
const KEY_DEL: Key = Key(4);
const KEY_PREV: Key = Key(5);
const KEY_NEXT: Key = Key(6);

fn config() -> SessionConfig {
    SessionConfig {
        min_scale: 0.1,
        max_scale: 100.0,
        scale_step: 0.08,
        keybind_map: KeybindMap::new(KEY_Q, KEY_LEFT_ROT, KEY_RIGHT_ROT, KEY_DEL),
        key_left: KEY_PREV,
        key_right: KEY_NEXT,
    }
}

fn bitmap(w: u32, h: u32) -> Bitmap {
    Bitmap {
        width: w,
        height: h,
        pixels: vec![0; w as usize * h as usize * 4],
    }
}

fn still_session(w: u32, h: u32) -> Session {
    Session::from_loaded(
        config(),
        Navigator {
            paths: vec![PathBuf::from("/pics/a.png")],
            current: 0,
        },
        ImageHolder::Static(bitmap(w, h)),
    )
}

#[test]
fn repeat_allows_navigation_and_rotation_but_blocks_delete_and_quit() {
    let files = FakeFiles::default();
    let mut s = still_session(4, 4);

    assert_eq!(s.classify_key(KEY_NEXT, true), Some(KeyAction::Next));
    assert_eq!(s.classify_key(KEY_PREV, true), Some(KeyAction::Prev));
    assert_eq!(
        s.classify_key(KEY_RIGHT_ROT, true),
        Some(KeyAction::RotateRight)
    );
    assert_eq!(
        s.classify_key(KEY_LEFT_ROT, true),
        Some(KeyAction::RotateLeft)
    );
    assert_eq!(s.classify_key(KEY_DEL, true), None);
    assert_eq!(s.classify_key(KEY_Q, true), None);

    // Repeating Delete or Quit must be a complete no-op.
    assert_eq!(
        s.handle(
            Command::Key {
                key: KEY_DEL,
                repeat: true
            },
            (800, 600),
            Duration::ZERO,
            &files
        ),
        Outcome::default()
    );
    assert!(files.removed.borrow().is_empty());
    assert_eq!(
        s.handle(
            Command::Key {
                key: KEY_Q,
                repeat: true
            },
            (800, 600),
            Duration::ZERO,
            &files
        ),
        Outcome::default()
    );

    // Non-repeat Quit works.
    assert!(
        s.handle(
            Command::Key {
                key: KEY_Q,
                repeat: false
            },
            (800, 600),
            Duration::ZERO,
            &files
        )
        .quit
    );
}

#[test]
fn fit_scale_accounts_for_rotation_and_clamps() {
    let img = bitmap(400, 200);
    assert_eq!(fit_scale(&img, 0, (200, 400), 0.01, 100.0), 0.5);
    assert_eq!(fit_scale(&img, 90, (200, 400), 0.01, 100.0), 1.0);
    assert_eq!(fit_scale(&bitmap(10, 10), 0, (1000, 1000), 0.1, 5.0), 5.0);
}

#[cfg(feature = "png")]
#[test]
fn open_skips_broken_files_and_navigates_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let png = include_bytes!("../../tests/fixtures/4x4.png");
    std::fs::write(dir.path().join("bad_1.png"), &png[..20]).unwrap();
    std::fs::write(dir.path().join("ok_2.png"), png).unwrap();
    std::fs::write(dir.path().join("ok_3.png"), png).unwrap();

    let nav = Navigator::from_path(&dir.path().join("bad_1.png")).unwrap();
    let mut s = Session::open(config(), nav, Duration::ZERO).unwrap();
    assert_eq!(s.current_path().file_name().unwrap(), "ok_2.png");

    let files = FakeFiles::default();
    let out = s.handle(
        Command::Key {
            key: KEY_NEXT,
            repeat: false,
        },
        (800, 600),
        Duration::ZERO,
        &files,
    );
    assert!(out.navigated);
    assert_eq!(s.current_path().file_name().unwrap(), "ok_3.png");
}

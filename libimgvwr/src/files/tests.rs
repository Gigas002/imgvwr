use super::{Files, RealFiles};

#[test]
fn removes_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.png");
    std::fs::write(&path, b"x").unwrap();
    RealFiles.remove(&path).unwrap();
    assert!(!path.exists());
}

#[test]
fn removes_a_symlink_not_its_target() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target.png");
    std::fs::write(&target, b"keep").unwrap();
    let link = dir.path().join("link.png");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    RealFiles.remove(&link).unwrap();
    assert!(std::fs::symlink_metadata(&link).is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"keep");
}

#[test]
fn a_missing_file_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let error = RealFiles.remove(&dir.path().join("gone.png")).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
}

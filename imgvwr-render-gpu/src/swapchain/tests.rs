use super::*;

#[test]
fn present_error_displays_reason() {
    let err = PresentError::Unavailable("validation error");
    assert!(err.to_string().contains("validation error"));
}

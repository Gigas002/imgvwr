use super::keysym_from_str;

#[test]
fn keysym_from_str_known_key() {
    assert_eq!(keysym_from_str("q").unwrap(), 0x71);
}

#[test]
fn keysym_from_str_bracket_keys() {
    assert_eq!(keysym_from_str("bracketleft").unwrap(), 0x5b);
    assert_eq!(keysym_from_str("bracketright").unwrap(), 0x5d);
}

#[test]
fn keysym_from_str_unknown_errors() {
    let error = keysym_from_str("invalid_xyz_key").unwrap_err();
    assert_eq!(error.to_string(), "unknown key name: \"invalid_xyz_key\"");
}

#[test]
fn keysym_from_str_accepts_single_characters() {
    // "[" is not an XKB keysym name, but it is the character on the key.
    assert_eq!(
        keysym_from_str("[").unwrap(),
        keysym_from_str("bracketleft").unwrap()
    );
    assert_eq!(
        keysym_from_str("=").unwrap(),
        keysym_from_str("equal").unwrap()
    );
    assert_eq!(
        keysym_from_str("ä").unwrap(),
        keysym_from_str("adiaeresis").unwrap()
    );
}

#[test]
fn keysym_from_str_rejects_empty_and_long_garbage() {
    assert!(keysym_from_str("").is_err());
    assert!(keysym_from_str("[[").is_err());
}

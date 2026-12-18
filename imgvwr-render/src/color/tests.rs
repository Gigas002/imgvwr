use super::*;

#[test]
fn parses_hex_and_transparent() {
    assert_eq!("transparent".parse::<Color>().unwrap(), Color::TRANSPARENT);
    assert_eq!("TRANSPARENT".parse::<Color>().unwrap(), Color::TRANSPARENT);
    assert_eq!("#000000".parse::<Color>().unwrap(), Color::BLACK);
    assert_eq!(
        "#1e2a3b".parse::<Color>().unwrap(),
        Color::rgba(0x1e, 0x2a, 0x3b, 255)
    );
    assert_eq!(
        "#ff008080".parse::<Color>().unwrap(),
        Color::rgba(0xff, 0x00, 0x80, 0x80)
    );
}

#[test]
fn rejects_invalid_colors_naming_the_input() {
    for bad in ["", "red", "#fff", "#12345", "#gggggg", "000000"] {
        let err = bad.parse::<Color>().unwrap_err();
        assert!(err.to_string().contains(bad), "{err}");
    }
}

#[test]
fn premultiplies_bgra8_for_wayland_shm() {
    assert_eq!(
        Color::rgba(255, 0, 0, 255).to_premul_bgra8(),
        [0, 0, 255, 255]
    );
    assert_eq!(
        Color::rgba(255, 0, 0, 128).to_premul_bgra8(),
        [0, 0, 128, 128]
    );
    assert_eq!(Color::TRANSPARENT.to_premul_bgra8(), [0, 0, 0, 0]);
}

#[test]
fn formats_round_trip() {
    for color in [
        Color::BLACK,
        Color::TRANSPARENT,
        Color::rgba(0x12, 0x34, 0x56, 255),
        Color::rgba(0x12, 0x34, 0x56, 0x78),
    ] {
        assert_eq!(color.to_hex_string().parse::<Color>().unwrap(), color);
    }
}

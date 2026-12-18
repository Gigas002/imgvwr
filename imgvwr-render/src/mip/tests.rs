use super::*;

fn px_at(p: &Pixels, x: u32, y: u32) -> [u8; 4] {
    let i = (y * p.width + x) as usize * 4;
    p.data[i..i + 4].try_into().unwrap()
}

#[test]
fn mip_level_keeps_minification_below_two() {
    assert_eq!(mip_level_for_scale(4.0), 0);
    assert_eq!(mip_level_for_scale(1.0), 0);
    assert_eq!(mip_level_for_scale(0.75), 0);
    assert_eq!(mip_level_for_scale(0.5), 1);
    assert_eq!(mip_level_for_scale(0.3), 1);
    assert_eq!(mip_level_for_scale(0.25), 2);
    assert_eq!(mip_level_for_scale(0.1), 3);
    assert_eq!(mip_level_for_scale(0.0), 0);
}

#[test]
fn level_size_halves_and_never_reaches_zero() {
    assert_eq!(level_size(100, 50, 0), (100, 50));
    assert_eq!(level_size(100, 50, 1), (50, 25));
    assert_eq!(level_size(100, 50, 6), (2, 1));
    assert_eq!(level_size(100, 50, 40), (1, 1));
}

#[test]
fn level_size_matches_the_levels_halve_builds() {
    let (mut w, mut h) = (6001u32, 3999u32);
    let mut data = vec![0u8; (w * h * 4) as usize];
    for level in 1..=4 {
        let next = halve(&data, w, h, FilterMethod::Triangle);
        (w, h) = (next.width, next.height);
        assert_eq!(level_size(6001, 3999, level), (w, h), "level {level}");
        data = next.data;
    }
}

#[test]
fn halve_averages_blocks_and_repeats_odd_edges() {
    let px = |v: u8| [v, v, v, 255];
    let src: Vec<u8> = [px(0), px(100), px(200)].concat();
    let out = halve(&src, 3, 1, FilterMethod::Lanczos3);
    assert_eq!((out.width, out.height), (2, 1));
    assert_eq!(px_at(&out, 0, 0), [50, 50, 50, 255]);
    assert_eq!(px_at(&out, 1, 0), [200, 200, 200, 255]);
}

#[test]
fn halve_keeps_hard_pixels_for_nearest() {
    let px = |v: u8| [v, v, v, 255];
    let src: Vec<u8> = [px(0), px(100), px(200), px(255)].concat();
    let out = halve(&src, 2, 2, FilterMethod::Nearest);
    assert_eq!((out.width, out.height), (1, 1));
    assert_eq!(px_at(&out, 0, 0), [0, 0, 0, 255]);
}

#[test]
fn halve_does_not_bleed_transparent_black_into_opaque_neighbours() {
    // Two opaque red pixels + two fully transparent black pixels.
    // Straight averaging would darken red to 128; alpha-weighted averaging
    // keeps straight RGB = (255, 0, 0) with alpha = 128.
    let src: Vec<u8> = [
        [255, 0, 0, 255],
        [0, 0, 0, 0],
        [255, 0, 0, 255],
        [0, 0, 0, 0],
    ]
    .concat();
    let out = halve(&src, 2, 2, FilterMethod::Triangle);
    assert_eq!(px_at(&out, 0, 0), [255, 0, 0, 128]);
}

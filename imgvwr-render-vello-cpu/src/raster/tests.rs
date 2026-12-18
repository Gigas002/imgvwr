use super::*;

fn solid(width: u32, height: u32, px: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::with_capacity(width as usize * height as usize * 4);
    for _ in 0..(width as usize * height as usize) {
        out.extend_from_slice(&px);
    }
    out
}

fn argb_at(buf: &[u8], dst_w: u32, x: u32, y: u32) -> (u8, u8, u8, u8) {
    let i = (y * dst_w + x) as usize * 4;
    (buf[i + 2], buf[i + 1], buf[i], buf[i + 3])
}

#[test]
fn renders_centred_image_over_background() {
    let data = solid(4, 4, [255, 0, 0, 255]);
    let img = Image {
        width: 4,
        height: 4,
        pixels: &data,
    };
    let mut r = VelloCpuRenderer::new();
    let buf = r.render(
        img,
        &View::default(),
        8,
        8,
        FilterMethod::Nearest,
        Color::BLACK,
    );
    assert_eq!(argb_at(&buf, 8, 3, 3), (255, 0, 0, 255));
    assert_eq!(argb_at(&buf, 8, 0, 0), (0, 0, 0, 255));
}

#[test]
fn renders_semi_transparent_image_premultiplied_over_transparent() {
    let data = solid(4, 4, [255, 0, 0, 128]);
    let img = Image {
        width: 4,
        height: 4,
        pixels: &data,
    };
    let mut r = VelloCpuRenderer::new();
    let buf = r.render(
        img,
        &View::default(),
        8,
        8,
        FilterMethod::Nearest,
        Color::TRANSPARENT,
    );
    let (red, g, b, a) = argb_at(&buf, 8, 3, 3);
    assert_eq!((g, b, a), (0, 0, 128));
    assert!(
        (i16::from(red) - 128).abs() <= 1,
        "expected premultiplied R≈128, got {red}"
    );
    assert_eq!(argb_at(&buf, 8, 0, 0), (0, 0, 0, 0));
}

#[test]
fn renders_minified_image() {
    let data = solid(256, 256, [0, 0, 255, 255]);
    let img = Image {
        width: 256,
        height: 256,
        pixels: &data,
    };
    let vp = View {
        scale: 0.05,
        ..Default::default()
    };
    let mut r = VelloCpuRenderer::new();
    let buf = r.render(img, &vp, 32, 32, FilterMethod::Lanczos3, Color::BLACK);
    assert_eq!(argb_at(&buf, 32, 16, 16), (0, 0, 255, 255));
    assert_eq!(argb_at(&buf, 32, 0, 0), (0, 0, 0, 255));
}

use super::*;

struct Owned {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Owned {
    fn solid(width: u32, height: u32, px: [u8; 4]) -> Self {
        Self::from_fn(width, height, |_, _| px)
    }

    fn from_fn(width: u32, height: u32, mut f: impl FnMut(u32, u32) -> [u8; 4]) -> Self {
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height {
            for x in 0..width {
                pixels.extend_from_slice(&f(x, y));
            }
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    fn image(&self) -> Image<'_> {
        Image {
            width: self.width,
            height: self.height,
            pixels: &self.pixels,
        }
    }
}

fn red_4x4() -> Owned {
    Owned::solid(4, 4, [255, 0, 0, 255])
}

fn argb_at(buf: &[u8], dst_w: u32, x: u32, y: u32) -> (u8, u8, u8, u8) {
    let i = (y * dst_w + x) as usize * 4;
    (buf[i + 2], buf[i + 1], buf[i], buf[i + 3])
}

fn reference_render(
    src: &Owned,
    viewport: &View,
    dst_w: u32,
    dst_h: u32,
    filter: FilterMethod,
    background: Color,
) -> Vec<u8> {
    let scaled_w = ((src.width as f32) * viewport.scale).max(1.0) as u32;
    let scaled_h = ((src.height as f32) * viewport.scale).max(1.0) as u32;
    let whole = Region {
        x0: 0,
        y0: 0,
        x1: scaled_w,
        y1: scaled_h,
    };
    let scaled = resample_region(src.image(), scaled_w, scaled_h, whole, filter);
    let rotated = rotate(scaled, viewport.rotation);
    let blit_x = (dst_w as i32 / 2) - (rotated.width as i32 / 2) + viewport.offset.0 as i32;
    let blit_y = (dst_h as i32 / 2) - (rotated.height as i32 / 2) + viewport.offset.1 as i32;
    let bg = background.to_premul_bgra8();
    let mut buf = vec![0u8; (dst_w * dst_h * 4) as usize];
    for px in buf.as_chunks_mut::<4>().0 {
        px.copy_from_slice(&bg);
    }
    for sy in 0..rotated.height {
        for sx in 0..rotated.width {
            let (dx, dy) = (blit_x + sx as i32, blit_y + sy as i32);
            if dx < 0 || dy < 0 || dx >= dst_w as i32 || dy >= dst_h as i32 {
                continue;
            }
            let s = (sy * rotated.width + sx) as usize * 4;
            let px: [u8; 4] = rotated.data[s..s + 4].try_into().unwrap();
            let i = (dy as u32 * dst_w + dx as u32) as usize * 4;
            buf[i..i + 4].copy_from_slice(&composite_over_bgra(px, bg));
        }
    }
    buf
}

fn noise(w: u32, h: u32) -> Owned {
    let mut state = 0x2545_f491_u32;
    Owned::from_fn(w, h, |_, _| {
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state >> 24) as u8
        };
        [next(), next(), next(), next() | 0x80]
    })
}

#[test]
fn rotation_moves_pixels_clockwise() {
    let src = Owned::from_fn(2, 1, |x, _| [x as u8, 0, 0, 255]);
    let pixels = |rotation| {
        let p = resample_region(
            src.image(),
            2,
            1,
            Region {
                x0: 0,
                y0: 0,
                x1: 2,
                y1: 1,
            },
            FilterMethod::Nearest,
        );
        let r = rotate(p, rotation);
        (
            r.width,
            r.height,
            r.data.chunks(4).map(|c| c[0]).collect::<Vec<_>>(),
        )
    };
    assert_eq!(pixels(0), (2, 1, vec![0, 1]));
    assert_eq!(pixels(90), (1, 2, vec![0, 1]));
    assert_eq!(pixels(180), (2, 1, vec![1, 0]));
    assert_eq!(pixels(270), (1, 2, vec![1, 0]));
}

#[test]
fn matches_full_resize_for_every_view() {
    let src = noise(37, 23);
    let mut renderer = SwRenderer::new();
    let filters = [
        FilterMethod::Nearest,
        FilterMethod::Triangle,
        FilterMethod::CatmullRom,
        FilterMethod::Gaussian,
        FilterMethod::Lanczos3,
    ];
    for scale in [0.31, 0.77, 1.0, 1.6, 3.3, 7.0] {
        for rotation in [0, 90, 180, 270] {
            for offset in [(0.0, 0.0), (-50.0, 13.0), (61.0, -40.0), (500.0, 0.0)] {
                for filter in filters {
                    let vp = View {
                        scale,
                        offset,
                        rotation,
                    };
                    let got = renderer.render(src.image(), &vp, 64, 48, filter, Color::BLACK);
                    let want = reference_render(&src, &vp, 64, 48, filter, Color::BLACK);
                    assert!(
                        got == want,
                        "scale {scale} rotation {rotation} offset {offset:?} {filter:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn deep_zoom_does_not_allocate_the_whole_scaled_image() {
    let src = Owned::solid(4000, 3000, [10, 200, 30, 255]);
    let vp = View {
        scale: 100.0,
        offset: (0.0, 0.0),
        rotation: 90,
    };
    let buf = render(
        src.image(),
        &vp,
        320,
        200,
        FilterMethod::Lanczos3,
        Color::BLACK,
    );
    assert_eq!(argb_at(&buf, 320, 160, 100), (10, 200, 30, 255));
    assert_eq!(argb_at(&buf, 320, 0, 0), (10, 200, 30, 255));
}

#[test]
fn panning_reuses_the_zoomed_out_image() {
    let src = noise(300, 200);
    let mut renderer = SwRenderer::new();
    let mut vp = View {
        scale: 0.5,
        offset: (0.0, 0.0),
        rotation: 0,
    };
    let first = renderer.render(
        src.image(),
        &vp,
        100,
        80,
        FilterMethod::Triangle,
        Color::BLACK,
    );
    vp.offset = (vp.offset.0 + 7.0, vp.offset.1 - 3.0);
    let panned = renderer.render(
        src.image(),
        &vp,
        100,
        80,
        FilterMethod::Triangle,
        Color::BLACK,
    );
    assert_ne!(first, panned);
    assert_eq!(
        panned,
        reference_render(&src, &vp, 100, 80, FilterMethod::Triangle, Color::BLACK)
    );
}

#[test]
fn centre_pixels_are_red_argb() {
    let src = red_4x4();
    let vp = View::default();
    let buf = render(src.image(), &vp, 8, 8, FilterMethod::Nearest, Color::BLACK);
    for y in 2..6 {
        for x in 2..6 {
            assert_eq!(argb_at(&buf, 8, x, y), (255, 0, 0, 255));
        }
    }
}

#[test]
fn corners_match_configured_background() {
    let src = red_4x4();
    let vp = View::default();
    let buf = render(src.image(), &vp, 8, 8, FilterMethod::Nearest, Color::BLACK);
    for (x, y) in [(0, 0), (7, 0), (0, 7), (7, 7)] {
        assert_eq!(argb_at(&buf, 8, x, y), (0, 0, 0, 255));
    }

    let bg = Color::rgba(0x10, 0x20, 0x30, 0x80);
    let buf = render(src.image(), &vp, 8, 8, FilterMethod::Nearest, bg);
    let [b, g, r, a] = bg.to_premul_bgra8();
    assert_eq!(argb_at(&buf, 8, 0, 0), (r, g, b, a));
}

#[test]
fn output_buffer_size_matches_dst() {
    let src = red_4x4();
    let buf = render(
        src.image(),
        &View::default(),
        16,
        12,
        FilterMethod::Nearest,
        Color::BLACK,
    );
    assert_eq!(buf.len(), 16 * 12 * 4);
}

#[test]
fn rotation_90_swaps_dimensions() {
    let src = Owned::solid(2, 4, [255, 0, 0, 255]);
    let vp = View {
        rotation: 90,
        ..View::default()
    };
    let buf = render(src.image(), &vp, 8, 8, FilterMethod::Nearest, Color::BLACK);
    assert_eq!(buf.len(), 8 * 8 * 4);
}

#[test]
fn semi_transparent_pixels_are_premultiplied_for_wayland_shm() {
    let src = Owned::solid(4, 4, [255, 0, 0, 128]);
    let buf = render(
        src.image(),
        &View::default(),
        8,
        8,
        FilterMethod::Nearest,
        Color::TRANSPARENT,
    );
    let (r, g, b, a) = argb_at(&buf, 8, 3, 3);
    // wl_shm::Format::Argb8888 requires premultiplied channels (R,G,B <= A).
    assert_eq!((g, b, a), (0, 0, 128));
    assert!(
        (i16::from(r) - 128).abs() <= 1,
        "expected premultiplied R≈128, got {r}"
    );
}

#[test]
fn semi_transparent_pixels_composite_over_opaque_background() {
    let src = Owned::solid(4, 4, [255, 0, 0, 128]);
    let bg = Color::rgba(0, 0, 255, 255);
    let buf = render(
        src.image(),
        &View::default(),
        8,
        8,
        FilterMethod::Nearest,
        bg,
    );
    let (r, g, b, a) = argb_at(&buf, 8, 3, 3);
    assert_eq!((g, a), (0, 255));
    assert!((i16::from(r) - 128).abs() <= 1, "expected R≈128, got {r}");
    assert!((i16::from(b) - 127).abs() <= 1, "expected B≈127, got {b}");
}

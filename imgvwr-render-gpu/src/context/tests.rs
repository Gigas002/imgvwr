use std::fs::File;

use super::*;

struct Owned {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Owned {
    fn solid(width: u32, height: u32, px: [u8; 4]) -> Self {
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
        for _ in 0..(width as usize * height as usize) {
            pixels.extend_from_slice(&px);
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

fn argb_at(buf: &[u8], dst_w: u32, x: u32, y: u32) -> (u8, u8, u8, u8) {
    let i = (y * dst_w + x) as usize * 4;
    (buf[i + 2], buf[i + 1], buf[i], buf[i + 3])
}

struct Gpu {
    ctx: GpuContext,
    _turn: File,
}

fn gpu() -> Option<Gpu> {
    let path = std::env::temp_dir().join("imgvwr-render-gpu-tests.lock");
    let turn = File::create(&path).expect("the GPU tests' lock file");
    turn.lock().expect("lock the GPU tests' lock file");
    Some(Gpu {
        ctx: GpuContext::new().ok()?,
        _turn: turn,
    })
}

#[test]
fn renders_centred_image() {
    let Some(mut gpu) = gpu() else {
        eprintln!("no GPU adapter available, skipping");
        return;
    };
    let src = Owned::solid(4, 4, [255, 0, 0, 255]);
    let buf = render(
        src.image(),
        &View::default(),
        8,
        8,
        FilterMethod::Nearest,
        Color::BLACK,
        &mut gpu.ctx,
    );
    assert_eq!(buf.len(), 8 * 8 * 4);
    assert_eq!(argb_at(&buf, 8, 3, 3), (255, 0, 0, 255));
    assert_eq!(argb_at(&buf, 8, 0, 0), (0, 0, 0, 255));

    let buf_transparent = render(
        src.image(),
        &View::default(),
        8,
        8,
        FilterMethod::Nearest,
        Color::TRANSPARENT,
        &mut gpu.ctx,
    );
    assert_eq!(argb_at(&buf_transparent, 8, 0, 0), (0, 0, 0, 0));
}

#[test]
fn renders_semi_transparent_image_premultiplied() {
    let Some(mut gpu) = gpu() else {
        eprintln!("no GPU adapter available, skipping");
        return;
    };
    let src = Owned::solid(4, 4, [255, 0, 0, 128]);
    let buf = render(
        src.image(),
        &View::default(),
        8,
        8,
        FilterMethod::Nearest,
        Color::TRANSPARENT,
        &mut gpu.ctx,
    );
    let (r, g, b, a) = argb_at(&buf, 8, 3, 3);
    assert_eq!((g, b, a), (0, 0, 128));
    assert!(
        (i16::from(r) - 128).abs() <= 1,
        "expected premultiplied R≈128, got {r}"
    );
}

#[test]
fn renders_image_larger_than_max_texture() {
    let Some(mut gpu) = gpu() else {
        eprintln!("no GPU adapter available, skipping");
        return;
    };
    let oversize = gpu.ctx.max_texture_dimension() + 100;
    let src = Owned::solid(oversize, 4, [0, 255, 0, 255]);
    let buf = render(
        src.image(),
        &View::default(),
        16,
        8,
        FilterMethod::Nearest,
        Color::TRANSPARENT,
        &mut gpu.ctx,
    );
    assert_eq!(argb_at(&buf, 16, 8, 3), (0, 255, 0, 255));
    assert_eq!(argb_at(&buf, 16, 8, 0).3, 0);
}

#[test]
fn renders_minified_image() {
    let Some(mut gpu) = gpu() else {
        eprintln!("no GPU adapter available, skipping");
        return;
    };
    let src = Owned::solid(256, 256, [0, 0, 255, 255]);
    let vp = View {
        scale: 0.05,
        ..Default::default()
    };
    let buf = render(
        src.image(),
        &vp,
        32,
        32,
        FilterMethod::Lanczos3,
        Color::BLACK,
        &mut gpu.ctx,
    );
    assert_eq!(argb_at(&buf, 32, 16, 16), (0, 0, 255, 255));
    assert_eq!(argb_at(&buf, 32, 0, 0), (0, 0, 0, 255));
}

use super::*;

/// An image the test owns.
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
    // stored as [B, G, R, A]
    (buf[i + 2], buf[i + 1], buf[i], buf[i + 3])
}

#[cfg(not(any(feature = "gpu-vulkan", feature = "gpu-gles")))]
mod cpu {
    use super::*;

    use crate::renderer::cpu::{Region, resample_region, rotate};

    /// The renderer before visible-region rendering: resize the whole image,
    /// rotate it, then blit. The fast path must produce the same pixels. (The
    /// whole-image resize matched `imageops::resize` exactly, for every filter,
    /// when the renderer left libimgvwr: docs/PLAN.md step 1.4.)
    fn reference_render(
        src: &Owned,
        viewport: &View,
        dst_w: u32,
        dst_h: u32,
        filter: FilterMethod,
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
        let mut buf = vec![0u8; (dst_w * dst_h * 4) as usize];
        for sy in 0..rotated.height {
            for sx in 0..rotated.width {
                let (dx, dy) = (blit_x + sx as i32, blit_y + sy as i32);
                if dx < 0 || dy < 0 || dx >= dst_w as i32 || dy >= dst_h as i32 {
                    continue;
                }
                let s = (sy * rotated.width + sx) as usize * 4;
                let [r, g, b, a] = rotated.data[s..s + 4] else {
                    unreachable!()
                };
                let i = (dy as u32 * dst_w + dx as u32) as usize * 4;
                buf[i..i + 4].copy_from_slice(&[b, g, r, a]);
            }
        }
        buf
    }

    /// A deterministic, non-uniform test image.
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
        // 2 × 1: a b  →  90°: a over b (2 × 1 becomes 1 × 2).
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
                        let got = render(src.image(), &vp, 64, 48, filter);
                        let want = reference_render(&src, &vp, 64, 48, filter);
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
        // 4000 × 3000 at 100× would be a 480 GB buffer if scaled in full.
        let src = Owned::solid(4000, 3000, [10, 200, 30, 255]);
        let vp = View {
            scale: 100.0,
            offset: (0.0, 0.0),
            rotation: 90,
        };
        let buf = render(src.image(), &vp, 320, 200, FilterMethod::Lanczos3);
        assert_eq!(argb_at(&buf, 320, 160, 100), (10, 200, 30, 255));
        assert_eq!(argb_at(&buf, 320, 0, 0), (10, 200, 30, 255));
    }

    #[test]
    fn panning_reuses_the_zoomed_out_image() {
        let src = noise(300, 200);
        let mut vp = View {
            scale: 0.5,
            offset: (0.0, 0.0),
            rotation: 0,
        };
        let first = render(src.image(), &vp, 100, 80, FilterMethod::Triangle);
        vp.offset = (vp.offset.0 + 7.0, vp.offset.1 - 3.0);
        let panned = render(src.image(), &vp, 100, 80, FilterMethod::Triangle);
        assert_ne!(first, panned);
        assert_eq!(
            panned,
            reference_render(&src, &vp, 100, 80, FilterMethod::Triangle)
        );
    }

    #[test]
    fn centre_pixels_are_red_argb() {
        let src = red_4x4();
        let vp = View::default();
        let buf = render(src.image(), &vp, 8, 8, FilterMethod::Nearest);

        // 4×4 image centred in 8×8 → blit_x = 2, blit_y = 2
        // pixels (2,2) through (5,5) should be red: R=255 G=0 B=0 A=255
        for y in 2..6 {
            for x in 2..6 {
                let (r, g, b, a) = argb_at(&buf, 8, x, y);
                assert_eq!((r, g, b, a), (255, 0, 0, 255), "pixel ({x},{y}) not red");
            }
        }
    }

    #[test]
    fn corners_are_black() {
        let src = red_4x4();
        let vp = View::default();
        let buf = render(src.image(), &vp, 8, 8, FilterMethod::Nearest);

        for (x, y) in [(0, 0), (7, 0), (0, 7), (7, 7)] {
            let (r, g, b, a) = argb_at(&buf, 8, x, y);
            assert_eq!((r, g, b, a), (0, 0, 0, 0), "corner ({x},{y}) not black");
        }
    }

    #[test]
    fn output_buffer_size_matches_dst() {
        let src = red_4x4();
        let vp = View::default();
        let buf = render(src.image(), &vp, 16, 12, FilterMethod::Nearest);
        assert_eq!(buf.len(), 16 * 12 * 4);
    }

    #[test]
    fn rotation_90_swaps_dimensions() {
        let src = Owned::solid(2, 4, [255, 0, 0, 255]);
        let vp = View {
            rotation: 90,
            ..View::default()
        };
        // After 90° rotation a 2×4 image becomes 4×2; still fits in 8×8
        let buf = render(src.image(), &vp, 8, 8, FilterMethod::Nearest);
        assert_eq!(buf.len(), 8 * 8 * 4);
    }
}

#[cfg(any(feature = "gpu-vulkan", feature = "gpu-gles"))]
mod gpu {
    use super::*;
    use std::fs::File;

    use crate::renderer::gpu::*;
    use vello::kurbo::Point;

    fn viewport(scale: f32, rotation: u16, offset: (f32, f32)) -> View {
        View {
            scale,
            offset,
            rotation,
        }
    }

    fn assert_point(actual: Point, expected: (f64, f64)) {
        assert!(
            (actual.x - expected.0).abs() < 1e-9 && (actual.y - expected.1).abs() < 1e-9,
            "{actual:?} != {expected:?}"
        );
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
        // Odd sides round up; flooring them made the level and the size the
        // transform assumed disagree (and tripped a debug assertion).
        let (mut w, mut h) = (6001u32, 3999u32);
        let mut data = vec![0u8; (w * h * 4) as usize];
        for level in 1..=4 {
            let next = halve(&data, w, h, FilterMethod::Triangle);
            (w, h) = (next.width, next.height);
            assert_eq!(level_size(6001, 3999, level), (w, h), "level {level}");
            data = next.data;
        }
    }

    fn px_at(p: &crate::renderer::pixels::Pixels, x: u32, y: u32) -> [u8; 4] {
        let i = (y * p.width + x) as usize * 4;
        p.data[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn halve_averages_blocks_and_repeats_odd_edges() {
        // 3×1: [0, 100, 200] → [avg(0,100), 200]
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
    fn identity_transform_centres_image() {
        let t = image_transform(4, 4, &viewport(1.0, 0, (0.0, 0.0)), 8, 8);
        assert_point(t * Point::new(0.0, 0.0), (2.0, 2.0));
        assert_point(t * Point::new(4.0, 4.0), (6.0, 6.0));
    }

    #[test]
    fn transform_applies_scale_and_offset() {
        let t = image_transform(4, 4, &viewport(2.0, 0, (3.0, -1.0)), 16, 16);
        assert_point(t * Point::new(0.0, 0.0), (7.0, 3.0));
        assert_point(t * Point::new(4.0, 4.0), (15.0, 11.0));
    }

    #[test]
    fn transform_rotates_clockwise() {
        // 4×2 image rotated 90° becomes 2×4, centred in 8×8 at (3, 2).
        let t = image_transform(4, 2, &viewport(1.0, 90, (0.0, 0.0)), 8, 8);
        // Source top-left lands on the top-right of the rotated box.
        assert_point(t * Point::new(0.0, 0.0), (5.0, 2.0));
        // Source bottom-left lands on the top-left.
        assert_point(t * Point::new(0.0, 2.0), (3.0, 2.0));

        let t = image_transform(4, 2, &viewport(1.0, 270, (0.0, 0.0)), 8, 8);
        // Source top-left lands on the bottom-left.
        assert_point(t * Point::new(0.0, 0.0), (3.0, 6.0));
    }

    #[test]
    fn transform_snaps_to_pixel_grid() {
        // 3×3 image in 8×8: unsnapped left edge would be 2.5.
        let t = image_transform(3, 3, &viewport(1.0, 0, (0.0, 0.0)), 8, 8);
        let p = t * Point::new(0.0, 0.0);
        assert_eq!(p.x.fract(), 0.0);
        assert_eq!(p.y.fract(), 0.0);
    }

    #[test]
    fn visible_crop_covers_whole_image_when_it_fits() {
        let t = image_transform(4, 4, &viewport(1.0, 0, (0.0, 0.0)), 8, 8);
        assert_eq!(visible_crop(t, 4, 4, 8, 8), Some((0, 0, 4, 4)));
    }

    #[test]
    fn visible_crop_limits_zoomed_in_region() {
        // 1000×1000 at 10× in a 100×100 window shows the central 10×10 pixels.
        let t = image_transform(1000, 1000, &viewport(10.0, 0, (0.0, 0.0)), 100, 100);
        assert_eq!(
            visible_crop(t, 1000, 1000, 100, 100),
            Some((493, 493, 14, 14))
        );
    }

    #[test]
    fn visible_crop_follows_rotation() {
        // Pan so only the right half of the window shows the image, rotated 180°:
        // the visible part is then the image's left side.
        let t = image_transform(100, 100, &viewport(1.0, 180, (50.0, 0.0)), 100, 100);
        let (x, _, w, _) = visible_crop(t, 100, 100, 100, 100).unwrap();
        assert!(x >= 48, "x = {x}");
        assert_eq!(x + w, 100);
    }

    #[test]
    fn visible_crop_none_when_off_screen() {
        let t = image_transform(4, 4, &viewport(1.0, 0, (100.0, 0.0)), 8, 8);
        assert_eq!(visible_crop(t, 4, 4, 8, 8), None);
    }

    #[test]
    fn filter_maps_to_vello_quality() {
        use vello::peniko::ImageQuality;
        assert_eq!(image_quality(FilterMethod::Nearest), ImageQuality::Low);
        assert_eq!(image_quality(FilterMethod::Triangle), ImageQuality::Medium);
        assert_eq!(image_quality(FilterMethod::Lanczos3), ImageQuality::High);
    }

    /// A GPU context, held while no other test process renders: every test binary runs
    /// at once under `scripts/stress.sh`, and a context per test ran the GPU out of
    /// memory. The context is dropped before the lock is released.
    struct Gpu {
        ctx: GpuContext,
        _turn: File,
    }

    /// The GPU, once it is this test's turn; `None` when the machine has no usable
    /// adapter (CI runners without a GPU).
    fn gpu() -> Option<Gpu> {
        let path = std::env::temp_dir().join("imgvwr-gui-ui-gpu-tests.lock");
        let turn = File::create(&path).expect("the GPU tests' lock file");
        turn.lock().expect("lock the GPU tests' lock file");
        Some(Gpu {
            ctx: GpuContext::new().ok()?,
            _turn: turn,
        })
    }

    /// End-to-end render through vello. Skipped when the machine has no
    /// usable GPU adapter (e.g. CI runners without a GPU).
    #[test]
    fn renders_centred_image() {
        let Some(mut gpu) = gpu() else {
            eprintln!("no GPU adapter available, skipping");
            return;
        };
        let src = red_4x4();
        let buf = render(
            src.image(),
            &View::default(),
            8,
            8,
            FilterMethod::Nearest,
            &mut gpu.ctx,
        );
        assert_eq!(buf.len(), 8 * 8 * 4);
        assert_eq!(argb_at(&buf, 8, 3, 3), (255, 0, 0, 255));
        assert_eq!(
            argb_at(&buf, 8, 0, 0).3,
            0,
            "background should be transparent"
        );
    }

    /// Images wider than vello's atlas are cropped to the visible region.
    #[test]
    fn renders_image_larger_than_atlas() {
        let Some(mut gpu) = gpu() else {
            eprintln!("no GPU adapter available, skipping");
            return;
        };
        let src = Owned::solid(MAX_ATLAS_SIDE + 100, 4, [0, 255, 0, 255]);
        let buf = render(
            src.image(),
            &View::default(),
            16,
            8,
            FilterMethod::Nearest,
            &mut gpu.ctx,
        );
        assert_eq!(argb_at(&buf, 16, 8, 3), (0, 255, 0, 255));
        assert_eq!(argb_at(&buf, 16, 8, 0).3, 0);
    }

    /// Strong minification goes through the pre-scaled levels.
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
            &mut gpu.ctx,
        );
        assert_eq!(argb_at(&buf, 32, 16, 16), (0, 0, 255, 255));
        assert_eq!(argb_at(&buf, 32, 0, 0).3, 0);
    }
}

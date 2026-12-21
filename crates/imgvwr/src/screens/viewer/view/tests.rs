use imgvwr_core::clock::ManualClock;
use imgvwr_render::{Color, FilterMethod, Image, View};

use super::*;
use crate::testing::{Drawn, FakeRenderer, FakeWindow};

#[test]
fn draw_hands_the_view_model_to_the_renderer() {
    let clock = ManualClock::new();
    let mut window = FakeWindow::new([], &clock);
    let mut renderer = FakeRenderer::default();
    let pixels = [0u8; 8];
    let vm = FrameVm {
        image: Image {
            width: 2,
            height: 1,
            pixels: &pixels,
        },
        view: View::default(),
        filter: FilterMethod::Gaussian,
        background: Color::BLACK,
        size: (30, 20),
    };
    draw(&vm, &mut renderer, &mut window).unwrap();
    assert_eq!(
        renderer.frames,
        [Drawn {
            image: (2, 1),
            view: View::default(),
            filter: FilterMethod::Gaussian,
            size: (30, 20),
        }]
    );
    assert_eq!(window.presented, [(30, 20)]);
}

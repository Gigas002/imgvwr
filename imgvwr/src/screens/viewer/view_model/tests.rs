use std::path::PathBuf;

use libimgvwr::loader::Bitmap;
use libimgvwr::navigator::Navigator;
use libimgvwr::viewport::ViewportState;

use super::*;
use crate::screens::viewer::ImageHolder;
use crate::testing::options;

fn screen(antialiasing: bool) -> ViewerScreen {
    ViewerScreen {
        options: crate::screens::viewer::Options {
            antialiasing,
            filter: FilterMethod::CatmullRom,
            ..options()
        },
        navigator: Navigator {
            paths: vec![PathBuf::from("a.png")],
            current: 0,
        },
        image: ImageHolder::Static(Bitmap {
            width: 3,
            height: 2,
            pixels: (0..24).collect(),
        }),
        viewport: ViewportState {
            scale: 2.5,
            offset: (4.0, -1.0),
            rotation: 270,
        },
        fitted: false,
    }
}

#[test]
fn the_frame_is_the_image_as_placed() {
    let screen = screen(true);
    let vm = build(&screen, (640, 480));
    assert_eq!((vm.image.width, vm.image.height), (3, 2));
    assert_eq!(vm.image.pixels, screen.image.current().pixels.as_slice());
    assert_eq!(
        vm.view,
        View {
            scale: 2.5,
            offset: (4.0, -1.0),
            rotation: 270
        }
    );
    assert_eq!(vm.size, (640, 480));
}

#[test]
fn the_filter_is_the_configured_one_only_with_antialiasing() {
    assert_eq!(
        build(&screen(true), (1, 1)).filter,
        FilterMethod::CatmullRom
    );
    assert_eq!(build(&screen(false), (1, 1)).filter, FilterMethod::Nearest);
}

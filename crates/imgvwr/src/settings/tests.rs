use clap::Parser;

use super::*;

fn resolve(args: &[&str], config: &Config) -> (AppSettings, Vec<String>) {
    let cli = Cli::parse_from(std::iter::once("imgvwr").chain(args.iter().copied()));
    let mut problems = Vec::new();
    let settings = AppSettings::resolve(&cli, config, &mut problems);
    (settings, problems)
}

#[test]
fn defaults_resolve_without_problems() {
    let (s, problems) = resolve(&[], &Config::default());
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!((s.min_scale, s.max_scale), (0.1, 100.0));
    assert_eq!(s.scale_step, 0.08);
    assert_eq!(s.log_level, "warn");
    assert_eq!(s.background, renderer::Color::BLACK);
    assert_eq!(s.renderer, RendererChoice::Auto);
    assert!(s.prefetch);
}

#[test]
fn prefetch_can_be_disabled_via_config_or_cli() {
    let mut cfg = Config::default();
    cfg.viewer.as_mut().unwrap().prefetch = Some(false);
    let (s, problems) = resolve(&[], &cfg);
    assert!(problems.is_empty(), "{problems:?}");
    assert!(!s.prefetch);

    let (s, problems) = resolve(&["--prefetch=true"], &cfg);
    assert!(problems.is_empty(), "{problems:?}");
    assert!(s.prefetch);

    let (s, problems) = resolve(&["--prefetch=false"], &Config::default());
    assert!(problems.is_empty(), "{problems:?}");
    assert!(!s.prefetch);
}

#[test]
fn renderer_choice_resolves_from_cli_and_config() {
    let mut cfg = Config::default();
    cfg.window.as_mut().unwrap().renderer = Some(RendererChoice::Sw);
    let (s, problems) = resolve(&[], &cfg);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(s.renderer, RendererChoice::Sw);

    let (s, problems) = resolve(&["--renderer", "vello-cpu"], &cfg);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(s.renderer, RendererChoice::VelloCpu);

    let (s, problems) = resolve(&["--renderer", "vulkan"], &cfg);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(s.renderer, RendererChoice::Vulkan);

    let (s, problems) = resolve(&["--renderer", "egl"], &cfg);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(s.renderer, RendererChoice::Egl);
}

#[test]
fn background_parses_and_invalid_falls_back_to_black() {
    let (s, problems) = resolve(&["--background", "transparent"], &Config::default());
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(s.background, renderer::Color::TRANSPARENT);

    let (s, problems) = resolve(&["--background", "#1e2a3b80"], &Config::default());
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(s.background, renderer::Color::rgba(0x1e, 0x2a, 0x3b, 0x80));

    let (s, problems) = resolve(&["--background", "not-a-color"], &Config::default());
    assert_eq!(s.background, renderer::Color::BLACK);
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("not-a-color"), "{problems:?}");
}

#[test]
fn cli_overrides_config() {
    let (s, problems) = resolve(
        &["--min-scale", "0.5", "--scale-step", "0.2"],
        &Config::default(),
    );
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(s.min_scale, 0.5);
    assert_eq!(s.scale_step, 0.2);
}

#[test]
fn inverted_scale_limits_fall_back_instead_of_panicking() {
    // f32::clamp panics when min > max; this used to crash on the first frame.
    let (s, problems) = resolve(
        &["--min-scale", "5", "--max-scale", "1"],
        &Config::default(),
    );
    assert_eq!((s.min_scale, s.max_scale), (0.1, 100.0));
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("min_scale"), "{problems:?}");
}

#[test]
fn non_positive_or_nan_scales_are_rejected() {
    for bad in ["0", "-2", "nan", "inf"] {
        let (s, problems) = resolve(&[&format!("--min-scale={bad}")], &Config::default());
        assert_eq!(s.min_scale, 0.1, "{bad}");
        assert_eq!(problems.len(), 1, "{bad}: {problems:?}");
    }
}

#[test]
fn scale_step_must_be_a_fraction() {
    for bad in ["0", "1", "1.5", "-0.1", "nan"] {
        let (s, problems) = resolve(&[&format!("--scale-step={bad}")], &Config::default());
        assert_eq!(s.scale_step, 0.08, "{bad}");
        assert_eq!(problems.len(), 1, "{bad}: {problems:?}");
    }
}

#[test]
fn log_levels_are_checked() {
    let (s, problems) = resolve(&["--log-level", "DEBUG"], &Config::default());
    assert!(problems.is_empty());
    assert_eq!(s.log_level, "debug");
    let (s, problems) = resolve(&["--log-level", "verbose"], &Config::default());
    assert_eq!(s.log_level, "warn");
    assert_eq!(problems.len(), 1);
}

#[cfg(feature = "keybinds")]
#[test]
fn unknown_key_names_are_reported_and_fall_back() {
    let config = Config {
        keybindings: Some(Keybindings {
            quit: Some("NotAKey".into()),
            rotate_left: Some("[".into()),
            rotate_right: Some("]".into()),
            delete: Some("Delete".into()),
        }),
        ..Config::default()
    };
    let (s, problems) = resolve(&[], &config);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("keybindings.quit"), "{problems:?}");
    let q = Key(keysym_from_str("q").unwrap());
    assert_eq!(
        s.keybind_map.lookup(q),
        Some(imgvwr_core::keybinds::Action::Quit)
    );
}

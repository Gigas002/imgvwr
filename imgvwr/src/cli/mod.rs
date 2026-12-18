#[cfg(test)]
mod tests;

use std::path::PathBuf;

use clap::Parser;

use crate::config::{FilterMethod, RendererChoice};

#[derive(Parser, Debug)]
#[command(about = "Minimal Wayland image viewer")]
pub struct Cli {
    /// Print a shell completion script to stdout and exit.
    ///
    /// Supported shells: bash, zsh, fish, nushell.
    /// Redirect the output to the appropriate location for your shell.
    #[cfg(feature = "completions")]
    #[arg(long, value_name = "SHELL")]
    pub completions: Option<crate::completions::CompletionShell>,

    pub paths: Vec<PathBuf>,

    #[arg(long, value_name = "PATH")]
    pub config: Option<PathBuf>,

    #[arg(short = 'd', long, num_args = 0..=1, default_missing_value = "true")]
    pub decorations: Option<bool>,

    #[arg(short = 'a', long, num_args = 0..=1, default_missing_value = "true")]
    pub antialiasing: Option<bool>,

    /// Window background color: `#RRGGBB`, `#RRGGBBAA`, or `transparent`.
    #[arg(long, value_name = "COLOR")]
    pub background: Option<String>,

    /// Rasterizer backend: `auto`, `sw`, `vello-cpu`, `vulkan`, or `egl`.
    #[arg(long, value_name = "BACKEND")]
    pub renderer: Option<RendererChoice>,

    #[arg(long)]
    pub min_scale: Option<f32>,

    #[arg(long)]
    pub max_scale: Option<f32>,

    #[arg(long)]
    pub scale_step: Option<f32>,

    #[arg(long)]
    pub filter_method: Option<FilterMethod>,

    /// Speculatively decode previous and next images in the background.
    #[arg(long, num_args = 0..=1, default_missing_value = "true")]
    pub prefetch: Option<bool>,

    #[arg(long)]
    pub log_level: Option<String>,
}

# imgvwr

The imgvwr binary: the command line, the config file and the settings resolved from both,
logging, shell completions, and the viewer's window and loop. Decoding, navigating and
the viewport's maths are `libimgvwr`'s.

May depend on: `libimgvwr`, `imgvwr-wayland`, `imgvwr-gui-ui`; restricted libraries:
`clap`, `toml`, `tracing-subscriber` ([docs/CRATES.md](../docs/CRATES.md)).

| Module | What |
| ------ | ---- |
| `cli`, `config`, `settings` | The flags, the config file, and the settings resolved from both |
| `logger`, `completions` | Logging setup; completion scripts (`completions` feature) |
| `app` | The window (`imgvwr-wayland`), the GPU context (`imgvwr-gui-ui`) and the loop |

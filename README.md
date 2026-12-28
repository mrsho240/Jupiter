# Jupiter

A desktop model viewer for Warcraft III map makers. Browse your `.mdx` and `.mdl` files as pictures, play their animations, and get them ready to import into World Editor.

![Library](docs/library.png)

![Model viewer](docs/viewer.png)

## Features

- **Picture library:** browse a whole folder, including subfolders, with search, sorting, favorites and tags
- **Animations:** play, pause, step frame by frame, loop and change speed
- **Skill timing:** copy an animation's index, the exact time of a hit, or ready-made JASS
- **Effect preview:** attach effect models to a character's attachment points
- **Prepare for import:** copy a model and its textures into one folder, with texture paths already set to `war3mapImported\`
- **Checks:** warns about missing textures, missing `Stand` or `Death` animations, heavy models and Reforged-only files
- **Game textures and team colors:** reads textures from your own game's MPQ files and previews 12 player colors
- **Viewport background:** choose a preset or any custom color

## Getting started

1. Run Jupiter and click **Open folder** to choose where you keep your models. You can also drop a model or a folder on the window.
2. Click **Game files** and choose your Warcraft III folder, the one with `war3.mpq`. This is optional, but models that use the game's own textures need it.
3. Click a picture to open the model.

### Import a model into your map

1. Open the model and click **Prepare for import**, then choose where to save the folder.
2. In World Editor, open the Import Manager (`F12`) and import every file in that folder except `READ ME FIRST.txt`.
3. Save the map and choose the model in the Object Editor.

Your original files are never changed. For `.mdl` files, texture paths have to be set by hand; `READ ME FIRST.txt` lists them.

## Shortcuts

| Key | Action |
|---|---|
| Left drag | Rotate |
| Right drag, or Shift + left drag | Move |
| Mouse wheel | Zoom |
| `F` | Fit the model in view |
| `Space` | Play or pause |
| `,` and `.` | Back or forward one frame |
| `Up` / `Down` | Previous or next animation |
| `Left` / `Right` | Previous or next model |
| `Esc` | Back to the library |

## Build from source

You need [Rust](https://rustup.rs/) 1.95 or newer. On Windows, also install the Visual Studio C++ Build Tools.

```bash
cargo build --release
```

The program is then in `target/release`. The first build takes a while because it compiles the Bevy engine.

## Limitations

- Game textures are read from MPQ files, so Warcraft III 1.30 and newer, including Reforged, are not supported as a texture source.
- Particle effects may not rewind exactly when you drag the timeline backwards.

## Credits

- Inspired by [WC3 Model Explorer](https://github.com/Jaccouille/wc3-model-explorer) by Jaccouille
- [wc3 and bevy-wc3](https://github.com/jonathanvdc/wc3) for reading and drawing Warcraft III models
- [Bevy](https://github.com/bevyengine/bevy), [egui](https://github.com/emilk/egui), [bevy_egui](https://github.com/vladbat00/bevy_egui) and [rfd](https://github.com/PolyMeilex/rfd)

## License

Jupiter's source code is available under the [MIT License](LICENSE).

This is a fan-made tool and is not affiliated with or endorsed by Blizzard Entertainment. Warcraft III is a trademark of Blizzard Entertainment. No game files or models are included.

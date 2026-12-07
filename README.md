<div align="center">

<img src="crates/openrage-ui/ui/logo.svg" alt="OpenRAGE logo" width="72">

# OpenRAGE

**The open-source successor to OpenIV — mod GTA V and Red Dead Redemption 2, and explore GTA VI, on Linux, Windows and macOS.**

### 🌴 New: GTA VI works!

**Browse and search its RPF9 archives, view the whole map in 3D, models, textures and animations, play sounds and videos.**<br>
[What works in GTA VI](https://openrage.dev/gta-vi/) (read-only preview, with your own copy of the game)

Browse and search every archive, preview textures, models, sounds and animations, read metadata as XML,<br>
edit game text and install `.oiv` packages — compatible with OpenIV's `mods` folder, with undo.

**[Website](https://openrage.dev/)** · **[Download](https://github.com/Two-Play/openrage/releases/latest)** · [Getting started](https://openrage.dev/getting-started/) · [Documentation](https://openrage.dev/guide/) · [Command line](https://openrage.dev/cli/)

[![Website](https://img.shields.io/badge/website-openrage.dev-c2410c.svg)](https://openrage.dev/)
[![CI](https://github.com/Two-Play/openrage/actions/workflows/ci.yml/badge.svg)](https://github.com/Two-Play/openrage/actions/workflows/ci.yml)
[![Code quality](https://app.codacy.com/project/badge/Grade/b51832dcb1464119ab0f48db6835ecbf)](https://app.codacy.com/gh/Two-Play/openRAGE/dashboard?utm_source=gh&utm_medium=referral&utm_content=&utm_campaign=Badge_grade)
[![Coverage](https://app.codacy.com/project/badge/Coverage/b51832dcb1464119ab0f48db6835ecbf)](https://app.codacy.com/gh/Two-Play/openRAGE/dashboard?utm_source=gh&utm_medium=referral&utm_content=&utm_campaign=Badge_coverage)
[![Dev environment](https://github.com/Two-Play/openrage/actions/workflows/dev-env.yml/badge.svg)](https://github.com/Two-Play/openrage/actions/workflows/dev-env.yml)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue.svg)](LICENSE)
[![Rust 1.99](https://img.shields.io/badge/rust-1.99-orange.svg?logo=rust)](rust-toolchain.toml)
[![Platforms](https://img.shields.io/badge/platform-Linux%20%7C%20Windows%20%7C%20macOS-lightgrey.svg)](#installation)
[![GUI: Slint](https://img.shields.io/badge/GUI-Slint-2379F4.svg)](https://slint.dev)
[![GPU: wgpu](https://img.shields.io/badge/GPU-wgpu-8A2BE2.svg)](https://wgpu.rs)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/overview-dark.png">
  <img alt="OpenRAGE explorer showing a vehicles archive of GTA V with a 3D preview of a car" src="docs/images/overview-light.png" width="900">
</picture>

</div>

> [!NOTE]
> OpenRAGE is an independent community project. It is not affiliated with or endorsed by Rockstar Games or Take-Two Interactive, nor made by the OpenIV team. It contains **no game files and no encryption keys**: keys are taken from your own copy of the game at runtime.

## Highlights

OpenIV's last release was in January 2022. OpenRAGE picks up where it left off and stays compatible with it.

- **GTA VI explorer (preview):** browse and extract RPF9 archives, with folders, names and nested archives; see the whole map in 3D; preview models with their materials, collisions, navigation meshes, textures, metadata and text tables, play sounds and videos, search names and text, list clip dictionaries and play them on vehicles, weapons, props and parts of people.
- **Explorer and search:** archives, even nested ones, open like folders, as a list or as icons; names, hashes and full text of the whole game in milliseconds.
- **Every major format:** textures, models, audio, videos (Bink 1 and 2, with a player), animations, metadata as XML, collisions, paths, nav meshes, cutscenes, scripts, game text.
- **Coming from OpenIV?** Your `mods` folder and `.oiv` packages work as they are ([how to switch](https://openrage.dev/getting-started/#coming-from-openiv)).
- **Mods, safely:** changes go to OpenIV's `mods` folder, never into your game files; every change and every `.oiv` package can be undone.
- **Models in:** replace props and vehicle bodies of GTA V Enhanced with your own OBJ models; doors and bonnets keep moving (preview).
- **ASI mods:** see and switch GTA V's ASI mods, and on Linux let Proton load the ASI loader with one click.
- **Tested on the whole game:** every format is checked against every file of GTA V ([details](https://openrage.dev/#status)).

<table>
  <tr>
    <td width="50%"><img alt="A sports car painted orange in the model viewer, with its parts list" src="docs/images/model-viewer.png"></td>
    <td width="50%"><img alt="A pedestrian in a suit playing a walking animation" src="docs/images/ped-animation.png"></td>
  </tr>
  <tr>
    <td width="50%"><img alt="A nav mesh shown in 3D, coloured by kind of ground" src="docs/images/nav-mesh.png"></td>
    <td width="50%"><img alt="A texture dictionary with a preview of its textures" src="docs/images/textures.png"></td>
  </tr>
</table>

More screenshots and all features: **[openrage.dev](https://openrage.dev/)**

## Status

| Game | Archives | Formats |
|---|---|---|
| **GTA V** (Legacy & Enhanced) | ✅ read and edit (mods folder, with undo) | ✅ textures (also inside models) · models · audio · animations · audio data (`.rel`) · metadata · text · collisions · paths · maps in 3D · cutscenes · scripts · ASI mods (manager, Proton fix on Linux) · ◐ model import from OBJ with compressed textures and detail levels (Enhanced `.ydr` and vehicle bodies `.yft`, preview; explorer via the OBJ tools plugin) |
| **GTA VI** (Scarlett build, preview) | ◐ read-only RPF9: the table of contents is read with the game's own executable (one build); without it, a recovery view. Names of models and clips are known, of some other types not | ◐ models with skeletons (their ray-tracing structures, `.#bdr`, `.#bft` and `.#bdd`, open the model they belong to) · clip dictionaries (`.#cd`) and animation dictionaries (`.#ad`) · texture pools (`.ttpf`) and dictionaries (`.#td`; no volumes) · collisions (`.#bn`) · navigation meshes (`.#nv`) · maps in 3D · metadata, maps and text tables as XML (`.#mt`, `.#map`, `.#typ`, `.#ldbmt`, `.#ascd` and others) · height map and mask tiles as pictures (`.#hdat`, `.#msk`) · lists of what motion, rig, filter and particle dictionaries and scripts hold (`.#pm`, `.#mmd`, `.#rd`, `.#fd`, `.#pt`, `.#script` and others) · scripts with their code listing, and as C-like code with the GTA VI script decompiler plugin · audio · videos |
| **Red Dead Redemption 2** | ✅ read, with keys from your own game · ◐ edit (Lenny's Mod Loader `lml/replace` folder, with undo; nested archives rewritten; not yet tried in the game) | ◐ textures (replace same-shape) · models with moving parts and cloth · texts · metadata · audio · animations on fitting models · ped outfits (read-only) |
| **GTA IV** (Complete Edition) | ✅ read (IMG3, RPF2, RPF3), key from your own `GTAIV.exe` | ◐ textures · models · collisions · animations · text · scripts · maps in 3D · cutscenes (played with their cast, camera, subtitles and particle effects) · particle effect lists (`.wpfl`) · editing `.img`, `.rpf`, placement files, loose files and textures (`.wtd`, inside `.wdr`) (update folder, or the game files with originals kept) |

**Plugins** (API 0.3, preview): sandboxed WebAssembly plugins add file types, previews (text, tree, table, image, 3D model), tool windows of their own (Tools menu), export and batch actions with access to the game's models and textures, and changes to game files through the `mods` folder (with undo), for every game. ✅ explorer (file list, preview, context menu, Settings → Plugins) and command line (`openrage plugin`), four example plugins included (OBJ export and import, a number and hash converter among them) · plugins in their own repository, [openrage-plugins](https://github.com/openRAGE-org/openrage-plugins), among them a GTA VI script decompiler (preview, a window that switches between the C-like code and OpenRAGE's own listing, export of whole archives) · plugin packages (`.orp`) with install/uninstall in the explorer and the CLI · models into game formats (`build-model`) · ✅ openFormats: OpenIV's text formats (`.odr`, `.oft`, `.odd`, `.otd` with `.mesh`, `.skel`, DDS) exported and imported back (preview). [Writing plugins](https://openrage.dev/plugins/)

## Installation

Download the [latest release](https://github.com/Two-Play/openrage/releases/latest) for Linux (AppImage, Flatpak or `.tar.gz`), Windows (`.zip`) or macOS (Apple silicon, `.tar.gz`, preview) and start `openrage-gui`. On first start it finds your game and sets up the keys. Step by step: **[Getting started](https://openrage.dev/getting-started/)**.

**Texture and audio windows:** a double-click opens texture dictionaries and audio containers in a window of their own, as in OpenIV: the textures listed with size, format and mip maps, a search, the picked one large (fitted or at its own size, over a checkerboard for transparency) or all of them side by side, and export as DDS or PNG; the tracks of an audio container in a small player with play, pause, stop, previous and next, position, volume and export as WAV. Turn it off under Settings → Behaviour to list what they hold in the file list instead (the context menu offers the other way too).

**Updates:** at start OpenRAGE asks GitHub for a new version (at most once a day; turn it off under Settings → Behaviour) and shows a notice when there is one. The AppImage and the `.tar.gz`/`.zip` folders update themselves with "Update now": the download is checked against the release's SHA-256 sums and replaces the installed files, then "Restart now" starts the new version. The Flatpak and builds from source are only told. On the command line: `openrage update` (or `openrage update --check` to only look; `--pre` includes pre-releases).

For the GTA VI preview, choose the folder containing `game_scarlett_master.exe` or RPF9 archives. With the supported executable beside the archives, OpenRAGE reads their tables of contents with the keys in it (the keys are not stored), so archives open at once. Names are matched to the hashes in the tables; files without a match are listed under `entries/`. Without the executable, or with another build, the explorer indexes the archives in the background and caches the results, which can take several minutes for large archives; recovered entries are then grouped by file type and offset, with model names recovered from their data where possible. Editing RPF9 archives is not supported.

The CLI also supports browsing, extraction and verification, for example `openrage --game <DIR> ls common.rpf` and `openrage --game <DIR> verify common.rpf` (or a folder or file inside it). Running `verify` without a path checks all RPF9 archives below the game folder. Verification decodes the entries with checksum, size and bounds checks and returns an error on a failed entry; in the recovery view, unread data is outside its coverage. Nested archives are checked when their path is given. `verify --animations <path>` reads the clip dictionaries below a path, nested archives included; other format-specific verification and `--rebuild` are not supported for GTA VI yet.

**Linux, dropping files into the window:** in a Wayland session OpenRAGE opens its window on Wayland, where files dragged from a file manager do not arrive yet (the window library, winit 0.30, has no file drops on Wayland). To drop files, turn on Settings → Behaviour → "Open the window on X11 instead of Wayland" and restart, or start with `OPENRAGE_X11=1`: the window then runs through XWayland, which can look less sharp with fractional scaling. In an X11 session, on Windows and on macOS drops work as they are.

To build from source (Rust, pinned in `rust-toolchain.toml`; on Linux also the fontconfig, xkbcommon, Wayland and ALSA development packages):

```sh
git clone https://github.com/Two-Play/openrage.git && cd openrage
cargo build --release      # target/release/openrage-gui and target/release/openrage
```

## Documentation

- [Getting started](https://openrage.dev/getting-started/): download, setting up your game, coming from OpenIV
- [Explorer and search](https://openrage.dev/guide/): the window, keyboard, search, settings
- [Viewing files](https://openrage.dev/viewers/): what each format shows and exports
- [Modding](https://openrage.dev/modding/): edit mode, editing archives, undo, `.oiv` packages, the `mods` folder
- [GTA VI](https://openrage.dev/gta-vi/), [GTA IV](https://openrage.dev/gta-iv/) and [Red Dead Redemption 2](https://openrage.dev/rdr2/): setup and what works per game
- [Command line](https://openrage.dev/cli/): every `openrage` command
- [Writing plugins](https://openrage.dev/plugins/): sandboxed WebAssembly plugins, SDK and API
- [Development](https://openrage.dev/development/): building from source, build environment, releases, project layout

When reporting a problem with the explorer, attach its log (**Help → Open log**); [docs/logging.md](docs/logging.md) says where it is kept and what it contains.

The website has its own repository, [openRAGE-org/website](https://github.com/openRAGE-org/website), and is built from Markdown.

## Community

Questions, ideas, or want to show what you made? Join us on **Matrix**: **[#openRAGE:nope.chat](https://matrix.to/#/#openRAGE:nope.chat)**

New to Matrix? Open the link and pick a client, for example [Element](https://element.io/download); creating an account is free.

Found a bug or have a feature request? [Open an issue](https://github.com/Two-Play/openrage/issues/new/choose). Want to contribute code? See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

GPL-3.0-only, except `crates/rage-tfit2` (the RDR2 archive cipher, ported from an AGPL-3.0 project), which is AGPL-3.0-only, and the plugin interface and SDK (`crates/openrage-plugins/wit`, `plugins/`), which are MIT OR Apache-2.0 so that plugins may use any licence. See [LICENSE](LICENSE) and [NOTICE.md](NOTICE.md) for third-party attributions, and [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) for the licenses of all third-party crates in the programs (generated from `Cargo.lock`, checked in CI). The same is in the app under **Help → About OpenRAGE**, via `openrage licenses` and on the [licenses page](https://openrage.dev/licenses/).

Grand Theft Auto, Red Dead Redemption, RAGE and Rockstar Games are trademarks of Take-Two Interactive Software, Inc.

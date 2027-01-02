# Red Dead Redemption 2: what works per format

Every file type of all games in one table: [formats.md](formats.md).

State of the code, read from it; counts come from running the checks over a
full PC installation. "Works" below means: written, read back, compared. Some
of it has also been loaded in the running game, but only on a RedM test server,
see [Tried in the game](#tried-in-the-game). **Nothing has been tried through
Lenny's Mod Loader in single player yet.**

- **Read**: OpenRAGE understands the content and shows it.
- **Edit**: content changed in OpenRAGE and written back.
- **Import**: content of a common file type (DDS, XML, OBJ, WAV …) taken in.
- **Create**: a new file of this format without one to start from.

Edits go into Lenny's Mod Loader's `lml/replace` folder and can be undone.
The mod loader finds a file by its path, or by the path of the archive around it.
Of the sounds (`.awc`), particles (`.ypt`) and most animation scenes (`.yas`, all but
387 of 12,894) this path is not known: their changes only go into the game's own files
(Settings, or `openrage write-target game`), whose originals are kept.
Any file can also be extracted and replaced as a whole, whatever its format (GUI
Import or drag and drop, `openrage extract` and `put`); resources must be `RSC8`
files. That is not repeated in the table.

Files and folders can be copied and pasted in the file list (GUI), also out of
and into nested archives. Cut works for what the game's archive does not have
itself, and inside nested archives: the mod loader cannot hide a file of the
game. The same goes for renaming and deleting folders. An empty folder can only be
made beside the game's own files, not in a nested archive, whose folders are only
parts of the files' names. Files whose name is not known (`hash/…`) are only pasted into folders on
disk.

| Format | Read | Edit | Import | Create |
|---|---|---|---|---|
| Archives `.rpf` (RPF8) | yes: GUI, CLI | yes: replace, add and remove files, nested archives too (GUI, CLI); nested archives in `lml/replace` can be defragmented (GUI, CLI `defragment`) | – | an empty one inside an archive (GUI); whether the mod loader hands a new one to the game is not tested |
| Textures `.ytd` | yes: GUI, CLI | yes: any size and format of the game, add, remove, rename (GUI; CLI `textures --set`, `--set-all`, `--remove`, `--rename`) | pictures (PNG, JPEG, TGA, BMP, WebP) and DDS (GUI, CLI) | empty: GUI, CLI `new-ytd`; from a folder of pictures: CLI |
| Metadata as `PSO` (`.ymt`, `.ymf`) | yes, as XML: GUI, CLI | yes: GUI (XML window, Edit as text), CLI `xml --set` | XML (GUI Import XML…, CLI) | new files: CLI `xml-write` (schemas of template files, also several, e.g. stock `_manifest.ymf` files for new names) |
| Metadata as resource (`.ymap`, `.ytyp`, some `.ymt`) | yes, as XML: GUI, CLI; maps also in 3D | yes: GUI (XML window, Edit as text), CLI `xml --set` | XML (GUI Import XML…, CLI) | new files: CLI `xml-write` (structures from template files, also several; for a stream folder) |
| Text and XML files (`.meta`, `.xml`, `.dat` …) | yes: GUI | yes: GUI editor | as whole file | as whole file |
| Text tables `.yldb` | yes: GUI, CLI (`text`) | yes: change, add and remove strings (GUI editor; CLI `text --import`) | text (GUI Import text…, CLI) | library only (`ldb_write::write`) |
| Models `.ydr` | yes: GUI, CLI; export glTF, OBJ, XML | materials: numbers, texture names, when they are drawn (GUI, CLI `materials`) | new meshes from OBJ or glTF, up to four detail levels (GUI, CLI `replace-model`) | from `.ydr.xml`: shaders, parameters, textures by name or embedded (DDS files), detail levels, collision from `Bounds` (GUI, CLI `replace-model … model.ydr.xml`) |
| Models `.ydd` | yes: GUI, CLI; export glTF, OBJ, XML | materials: numbers, texture names, when they are drawn (GUI, CLI `materials`) | new meshes from OBJ or glTF for one drawable (GUI, CLI `replace-model`) | from `.ydd.xml`, also with skinned models with a part's own skeleton (GUI, CLI `replace-model … model.ydd.xml`) |
| Models `.yft`, ped outfits | yes: GUI, CLI; export glTF, OBJ (`.yft`), and XML of a `.yft`'s main drawable | materials: numbers, texture names, when they are drawn (GUI, CLI `materials`) | new meshes from OBJ or glTF for the main drawable of a `.yft`, not its cloth (GUI, CLI `replace-model`) | the main drawable from `.yft.xml` into an existing `.yft` without cloth or child meshes, keeping its embedded textures (GUI, CLI `replace-model … model.yft.xml`) |
| Textures inside models | yes: GUI, CLI; also exported as DDS with the XML | replace, any size and format of the game; rename if the new name is not longer; not add or remove (GUI; CLI `textures --set`, `--rename`) | pictures and DDS (GUI, CLI) | no |
| Collisions `.ybn` | yes: GUI, CLI (`model`); a few rare shapes left out | no | new triangle mesh from OBJ or glTF, layers from XML (GUI, CLI `replace-model`) | no |
| Animations `.ycd` | yes: GUI, CLI; a cutscene plays as a whole (people with their faces, objects, camera; not its sound, light or place in the world), its animations are read from the `.yad` files beside it; some motion approximated; export XML: clips, timing and frames (GUI, CLI `xml`) | new frames and clip timing from that XML: GUI (Import XML…, Replace…), CLI `xml --set`; a changed value leaves the others as they are; refused are single values and another number of frames where a curve can only be read at every 64th frame, rotations whose squares do not add up to 1, and changes too small to be stored | XML (GUI, CLI) | new files: CLI `ycd-write` from the same XML (tracks, tags and clip layout of a template) |
| Expressions `.yed` | yes, as XML: GUI, CLI (`text`, `xml`); six files with steps whose size is unknown are refused | yes: constants, springs, weights (GUI Edit as XML, CLI `xml --set`); steps and tracks stay | XML (GUI Import XML…, CLI) | no |
| Animation dictionaries `.yad` | yes, played on a model like `.ycd` (each animation is a clip of its own), and the same XML | new frames: GUI (Edit as XML), CLI `xml --set`; a changed value leaves the others as they are; refused are single values and another number of frames where a curve can only be read at every 64th frame, rotations whose squares do not add up to 1, and changes too small to be stored | XML (GUI Import XML…, CLI) | no |
| Frame filters `.yfd`, pose matchers `.ypmd` | yes, as XML: GUI, CLI (`text`, `xml`) | yes: GUI (Edit as XML), CLI `xml --set`; tracks and samples added and removed; points of a pose stay, as their hash is not known | XML (GUI Import XML…, CLI) | no |
| Move networks `.mrf` | yes, as XML: GUI, CLI (`text`, `xml`); nine files (five names) that are not fully understood are refused | yes: weights, rates, durations, conditions, names of clips (GUI Edit as XML, CLI `xml --set`); nodes and links stay | XML (GUI Import XML…, CLI) | no |
| Parametrised motions `.ypm` | as files only: a graph of calculation nodes of ten types, whose fields are not understood | no | the whole file | no |
| Character cloth `.yld` | yes, as XML, without the bounds | vertices, weights, edges: GUI (Edit as XML), CLI `xml --set`; nothing added or removed | XML (GUI Import XML…, CLI) | no |
| Navigation meshes `.ynv` | yes, in 3D (water in its own colour; what the other flags of a polygon mean is not known) and as XML: GUI, CLI (`model`, `text`, `xml`) | values: GUI (Edit as XML), CLI `xml --set`; nothing added or removed | XML (GUI Import XML…, CLI) | no |
| Audio `.awc` | yes: GUI, CLI; export WAV | replace sounds, not add or remove; no streams (music, long speech) (GUI, CLI `audio --replace`); only in the game's own files, [see below](#audio) | WAV (GUI, CLI) | no |
| Particles `.ypt` | effects, rules and keyframes: GUI, CLI `particles`, `ypt show` and `ypt export`, [see below](#particle-dictionaries) | keyframe values and copies of effects (GUI, also inside archives, there only in the game's own files); also names and behaviours, on loose files (CLI `ypt apply`) | as whole file | no |
| Videos `.bk2` | yes: GUI, CLI | no | no | no |
| Scaleform movies `.gfx` | facts: GUI, CLI (`media`) | no | `.swf` (GUI Replace…, CLI `put`, `media --import-swf`) | no |
| Animation scenes `.yas`, occlusion `.ych` (`PSO`) | yes, as XML: GUI, CLI `xml` | yes: GUI (Edit as XML), CLI `xml --set` | XML (GUI Import XML…, CLI) | no |
| Vehicle records `.yvr`, waypoints `.ywr` | yes, in 3D and as XML: GUI, CLI (`model`, `text`, `xml`) | yes: GUI (Edit as XML), CLI `xml --set`, points added and removed too | XML (GUI Import XML…, CLI) | no |
| Text `.xml`, `.meta`, `.txt`, shader presets `.sps` | yes: GUI, CLI (`extract`) | yes: GUI | the whole file (GUI, CLI `put`) | – |
| Files of which only the hash of the name is known | listed as `hash/XXXXXXXX` with the extension their contents give them, and handled like other files of that type; those of no known type as files only | as their type; not in `lml/replace` if the file lies directly in one of the game's archives, as the loader needs its path | as their type | – |
| Scripts `.ysc` and the rest | as files only | no | no | no |

## Tried in the game

All on a RedM test server, with the files streamed from a resource:

| What | Result |
|---|---|
| Models `.ydr` | new meshes, three detail levels, skinned models at rest and a model grown past 64 KB load and are shown; so do drawables built from XML |
| Collisions `.ybn` | a slab of up to 3,200 triangles is hit where it should be by rays; walking and driving on it were not tried |
| Metadata | an interior and a manifest from new XML, and a `.ymap` with 2,000 objects, load and are there |
| Animations `.ycd` | new dictionaries load and play on peds, mover motion included; a single-animation clip was only loaded and timed on a ped |
| Textures `.ytd` | shown, but written by an earlier version of the writer; not repeated since |

Not tried: `lml/replace` and single player, text tables, metadata edited in place,
skinned models whose bones move and skinned `.ydr` built from XML.

## Drawables as XML

`openrage xml <file or path> --out name.ydr.xml` and `openrage extract <path> --as xml` write a `.ydr`, `.ydd` or `.yft` as the
`RDR2Drawable`, `RDR2DrawableDictionary` or `RDR2Fragment` XML of Blender's
Sollumz add-on:
shaders with their parameters, textures and samplers, detail levels, vertex
layouts, skeleton and skin weights. Textures the model carries go as DDS files
into a folder of the same name, where the add-on looks for them. Shader and
parameter names the files only hold as hashes come from the add-on's shader
list; others are written as `unk_0x<hash>`. Embedded collision is written as
`Bounds`. Of a fragment only the main drawable is written: its physics, the parts
with meshes of their own and the cloth are left out, and the command says so.

Values are written as the game has them. In `Formats`, `7` and `8` are two and
four half floats. Some models have a binormal (`B` in `Semantics`), which the
add-on cannot import. Some clothes have blend indices past their
`BoneMapping`, and some cloth has weights without `HasSkin`: both are read back
as they are, and `replace-model` only warns about them.

Check it on your own game (in memory only, nothing is written):

```bash
openrage rpf8 "<game folder>" --models --rebuild
```

## Colours of models

Many textures hold shades and masks instead of colours; the viewer computes what the game does with them.

| What | From the game's files | Chosen by OpenRAGE |
| --- | --- | --- |
| Vehicles | paint and worn rows of each slot, liveries and their rows (`carvariations.ymt`); all variations can be chosen, the first is shown | vehicles without an entry look like the one named most alike; no dirt |
| Props, houses, plants (`…_pal`) | the vertex says the place in the palette's row, whose colour the texture is multiplied with | the first row; the map's own row for an object is not used |
| Second layers (`…_2lyr`) | how much each vertex shows, how soft the edge is | the control texture counts as half grey |
| People and animals | palette and rows of each part (outfits) | a part opened on its own looks as most outfits wear it |
| Weapons | the palette of the wood | its first row; bare metal is shown as steel |

A texture that several dictionaries hold is taken from the newest patch or update.

## Texture dictionaries

Details of the layout are in the module documentation of
`crates/rage-formats/src/texture/ytd_rdr2.rs`. A same-shape replacement only
overwrites pixels; everything else writes the dictionary anew, laid out like the
game's own.

Refused with a message: pixel formats no texture of the game has, block-compressed
textures whose sides are not multiples of 4, cube maps without six sides, volume
textures with mip levels, two names the game cannot tell apart, dictionaries with
unreadable textures, and the few in GTA V's older layout.

Check it on your own game (in memory only, nothing is written):

```bash
openrage rpf8 "<game folder>" --textures --rebuild
```

Measured: 88,377 dictionaries with 417,028 textures. Each was written with its own
pixels (same bytes), with changed pixels, anew (same textures, same fields besides
addresses) and with one texture added, one removed and one given another size and
format; each read back as written. One dictionary in GTA V's layout was left out.

Up to 0.9.0 some textures came out skewed, and were written skewed, mainly those with sides
that are no multiple of 32 pixels (972×540 interface pictures), the smallest mip levels
of uncompressed textures, and some arrays.

## Metadata

In the GUI: Edit as XML in the file's menu, then Edit as text in the window that opens. On the command line:
`openrage xml <path> --out file.xml`, edit the file, then
`openrage xml <path> --set file.xml`. Fields and types come from the original
file; XML that does not fit them is refused, and so are files OpenRAGE can read
only in part.

```bash
openrage rpf8 "<game folder>" --meta --rebuild
```

**PSO files.** Measured: 69,246. 52,656 come out byte for byte the same, 16,588 with
other bytes but the same XML, and 2 are readable only in part, so they are refused. In
each of the 69,244 a changed number (where there is one) reads back as written.

**Resources** (`.ymap`, `.ytyp`, some `.ymt`). Measured: 36,127 files. 36,122 were written
from their XML unchanged, with a changed number and (maps) with an object added, each read
back as written. 5 are refused because their XML does not show all they hold: 4 `.ymt`
whose map pairs lie beyond their block, and 1 with a value in the unused fourth number of a
3D vector that is neither 0 nor `x`.

A map can list the full 16-byte ids of its objects (root `0x50`: count, then the ids).
The first 8 bytes are the object's `id` in the XML, the rest is stored nowhere else.
Objects that stay keep theirs, removed ones are taken out of the list, and a new object
gets one made from its `id`, so give each new object an `id` no other has.
An `id` of 0 means none and is not listed.

The root's `0x40` is not the file name GTA V has there, but a block of checksums or a
signature: a header, a length, and data that looks random. How it is made is not known,
so written files get an empty one (zeros), as a few of the game's own files have it.
Maps and types written by `xml-write` for a stream folder load in RedM; a file of the
game edited in place has not been tried there yet.

## Text tables

`openrage text <path>.yldb --out file.oxt`, edit it, then
`openrage text <path>.yldb --import file.oxt`; or the GUI's text editor. The layout is in
the module documentation of `crates/rage-formats/src/text/ldb_write.rs`. The whole table
is written anew. Refused: a label that is there twice, and NUL characters in a string.

```bash
openrage rpf8 "<game folder>" --text --rebuild
```

Measured: all 55,237 tables of the game, with 5,404,020 strings. Each was written
unchanged and with strings changed, added and removed, and read back as written.

## Models

`openrage replace-model <path>.ydr model.obj --mods` puts the meshes of an OBJ or glTF file into a
drawable of the game, in `lml/replace` (in the window: **Import glTF…** or **Import OBJ…** in the
context menu); with `--out new.ydr` it writes a file instead.
`--lod` adds up to three further detail levels. The layout is in the module documentation
of `crates/rage-formats/src/model/ydr_write/rdr2.rs`.

- The drawable keeps its shaders, textures, skeleton and collision. Materials named
  after a shader (`name#2`, as an export writes them) go to it, others in order (`--shader`:
  all to one); the file's pictures are not used.
- The vertices of a skinned drawable keep the weights of a glTF whose joints are named like
  the bones; others take the bones and weights of the original's nearest vertex. A mesh
  whose weights are those of the export keeps the original's, also where a glTF cannot say
  them (more than four per vertex, bones only the part has, as in hair). If they were
  changed, the whole mesh gets the file's four per vertex.
- A ped's part (`uppertorso_mr1_018.ydd`) is exported on the skeleton of the people it fits, which
  its name says. A file can also bind vertices to bones the part did not use before, up to 255 for
  one model: a whole character in place of a shirt, say (the ped's other parts are still worn over
  it). Cloth the game simulates (coat tails, skirts, ponchos) follows the nearest body bones in the
  viewer and in exports, as the simulation itself is not played; it keeps the original's values as
  long as the file's weights are those of the export. None of this was tried in the game.
- A glTF of a model coloured from a palette has a material for every colour. They go back
  to their shader, and the vertices to the palette rows of the original's nearest ones.
- What the file does not say (second texture coordinates, tangents, masks) comes from the
  original's vertex at the same place, if there is one.
- The old meshes stay in the file, unused. `--mods` always starts from the original in the
  game's archive, so running it again does not add to an earlier result.

An XML model with a filled `<Lights>` block is refused. A prop's lights are not in the
model: they are a `CExtensionDefLightEffect` extension of its archetype in a `.ytyp`. Put
them there (`openrage xml` shows the game's own) and write it with `openrage xml-write`,
with a `.ytyp` of the game that has a light as a template.
A light holds some values twice: the field `hash_30ECA388` repeats `posn` and
`hash_F48DB3A6` repeats `cullingPlane`. Change both of each pair. For a light without a
bone (`boneTag` 0) the game places it at `hash_30ECA388`, relative to the object; neither
`posn` nor the extension's `offsetPosition` moves it. `xml-write` and `xml --set` warn
about such a light. With a bone the two positions of the game's own lights often differ;
which one the game reads then is not known.

### Materials

The Materials window ("Change materials in the file…" in the viewer's
Materials tab) and `openrage materials` change the numbers and texture names
of a model's shaders and when they are drawn. The models keep no preset. The
four copies a shader has of its parameters are all changed.

## Collisions

`openrage replace-model <path>.ybn model.obj --mods` (or `--out new.ybn`) replaces the whole collision
with one triangle mesh. An OBJ material named by a number (`12`) gives its triangles that
collision material, others get the original's first. A file without a triangle mesh needs
another one to take the structure from (`--donor`). Faces are solid from one side only:
the counter-clockwise one of the OBJ has to point outwards.

`openrage xml <path>.ybn -o file.ybn.xml` writes a collision as this XML.

A collision XML (`<RDR2Bounds type="Composite">`, as Sollumz writes it) in place of the OBJ
writes a composite with one bound per layer. Each layer has its own type and include flags
(names like `CF_MAP_TYPE_MOVER`, `0x…` or decimal numbers; other names are refused) and its
own materials, by name or by number, with room, procedural id, ped density and flags. Material
names are hashed as written, so `ROCK` and `rock` are different materials. `Vertices` are
relative to the centre of the box and a line that is not three numbers is an error. `Polygons`
holds triangles (`Tri material a b c`), spheres (`Sph material centre radius`), capsules and
cylinders (`Cap`/`Cyl material a b radius`) and boxes (`Box material a b c d`, four alternating
corners). The file that is replaced must already have a composite as its
collision (or `--donor` lends one).

Tapered capsules are shown as plain ones. Triangle, plane, ring, cloth and morph bounds are
left out, and the materials have no names yet.

```bash
openrage rpf8 "<game folder>" --collisions --rebuild
```

Measured: all 26,078 files are read, and the hierarchy of each triangle mesh is as
expected. 9,188 files were written anew from their own triangles and read back with the
same number. The others hold no triangle mesh, hold other shapes as well, or are too large
(more than 32,767 triangles or vertices).

## Particle dictionaries

`crates/rage-formats/src/world/ypt_model.rs` reads effects, emitter rules,
particle rules and the links between them. Not read:

- keyframes of behaviour classes other than Colour, Size, Acceleration, Velocity,
  Dampening and Rotation;
- the radius of Velocity and the speeds of Rotation, which were not found where
  the layout would put them;
- keys of a curve after the 256th;
- a keyframe list with a key time outside 0 to 1: it is left out without a
  message.

A dictionary that leads to more than 1,000,000 items (shared pointers count each
time) is refused.

`openrage ypt apply` changes values where they are and appends what grows to the
end of its segment. The result has one page per segment (see below).

## Working on the pages with other tools

`openrage resource unpack FILE --out RAW` writes the decompressed pages of a loose
resource file (virtual, then physical) and `RAW.json` with its header words
(`version`, `virtualFlags`, `physicalFlags`). `openrage resource pack RAW --out FILE`
makes a resource file of them again, with the pages in Oodle "stored" blocks. A tool
that changes the length of the pages has to set the flags and the page counts below.

## Page counts of a resource

Worked out for the dictionaries, and the same in all 97,387 resources measured
(every `.ytd`, and every resource of `data_0.rpf`). The block that the second
pointer of a resource's root (`0x08`) leads to holds the number of system pages in
byte 8 and of graphics pages in byte 9. A segment of 0 bytes has 0 pages, one
smaller than 64 KB has 1; any other has 1, plus 1 if its size is no multiple of
64 KB. Any writer that changes the size of a segment has to set them.

While loading, the game writes the address of each page behind the first 16 bytes of that
block, 8 bytes each. Many of the game's files have no room for more pages than they count:
a model that grew to two pages stopped the game. So every writer leaves that room and fills
a system segment above 64 KB up to a multiple of it, which keeps it one page.

## Audio

Nearly all sounds are Vorbis, which OpenRAGE cannot encode. A replaced sound is stored in a form some of the game's
own sounds have: 16-bit PCM, or IMA ADPCM in the containers whose chunks are packed sound by sound. It takes more room
than before. Its loop point (if it still lies in the sound) and headroom stay, as do chunks OpenRAGE does not know.
Whether the game plays such a sound in a container that otherwise holds Vorbis was not tried. Most containers have no
known name, without which Lenny's Mod Loader does not find a replacement: `audio --replace … --save FILE` writes the
new container to a file.

## Shader databases

The game keeps its compiled shaders in `shaders_x64.rpf/shaders/fxdb/` (`.fxdb`). Extract one
and `openrage shaders FILE` lists the shaders in it, `--name` picks some (a part of the name or
the number in the list) and `--out DIR` writes their code: DXBC from the Direct3D 12 databases,
SPIR-V from the Vulkan ones. Disassembling it is left to the usual tools (`D3DDisassemble`,
`spirv-dis`). Reading only: a database cannot be changed.

## What is missing, by value for modding

1. Streamed audio `.awc`.
2. The cloth and the child meshes of `.yft`.
3. Particles `.ypt`: what `ypt_model` leaves out, textures and models (the window plays effects in 3D with soft spots).

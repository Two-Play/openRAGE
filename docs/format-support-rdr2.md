# Red Dead Redemption 2: what works per format

State of the code, read from it; counts come from running the checks over a
full PC installation. "Works" below means: written, read back, compared. Some
of it has also been loaded in the running game, but only on a RedM test server,
see [Tried in the game](#tried-in-the-game). **Nothing has been tried through
Lenny's Mod Loader in single player yet.**

- **Read**: OpenRAGE understands the content and shows it.
- **Edit**: content changed in OpenRAGE and written back.
- **Import**: content of a common file type (DDS, XML, OBJ, WAV …) taken in.
- **Create**: a new file of this format without one to start from.

Edits go into Lenny's Mod Loader's `lml/replace` folder and can be undone, except
new collisions: those are written to a file (`--out`) to put there yourself.
Any file can also be extracted and replaced as a whole, whatever its format (GUI
Import or drag and drop, `openrage extract` and `put`); resources must be `RSC8`
files. That is not repeated in the table.

| Format | Read | Edit | Import | Create |
|---|---|---|---|---|
| Archives `.rpf` (RPF8) | yes: GUI, CLI | yes: replace, add and remove files, nested archives too (GUI, CLI) | – | no |
| Textures `.ytd` | yes: GUI, CLI | yes: any size and format of the game, add, remove (GUI; CLI `textures --set`, `--remove`) | pictures (PNG, JPEG, TGA, BMP, WebP) and DDS (GUI, CLI) | library only (`ytd_rdr2::create`) |
| Metadata as `PSO` (`.ymt`, `.ymf`) | yes, as XML: GUI, CLI | yes: GUI (XML window, Edit as text), CLI `xml --set` | XML (CLI) | new files: CLI `xml-write` (schemas of template files, also several, e.g. stock `_manifest.ymf` files for new names) |
| Metadata as resource (`.ymap`, `.ytyp`, some `.ymt`) | yes, as XML: GUI, CLI; maps also in 3D | yes: GUI (XML window, Edit as text), CLI `xml --set` | XML (CLI) | new files: CLI `xml-write` (structures from template files, also several; for a stream folder) |
| Text and XML files (`.meta`, `.xml`, `.dat` …) | yes: GUI | yes: GUI editor | as whole file | as whole file |
| Text tables `.yldb` | yes: GUI, CLI (`text`) | yes: change, add and remove strings (GUI editor; CLI `text --import`) | `.oxt` text (CLI) | library only (`ldb_write::write`) |
| Models `.ydr` | yes: GUI, CLI; export glTF and XML | no | new meshes from OBJ, up to four detail levels (CLI `replace-model`) | from `.ydr.xml`: shaders, parameters, textures by name or embedded (DDS files), detail levels, collision from `Bounds` (CLI `replace-model … model.ydr.xml --out`) |
| Models `.ydd` | yes: GUI, CLI; export glTF and XML | no | new meshes from OBJ for one drawable (CLI `replace-model`) | from `.ydd.xml`, also with skinned models with a part's own skeleton (CLI `replace-model … model.ydd.xml --out`) |
| Models `.yft`, ped outfits | yes: GUI, CLI; export glTF, and XML of a `.yft`'s main drawable | no | new meshes from OBJ for the main drawable of a `.yft`, not its cloth (CLI `replace-model`) | the main drawable from `.yft.xml` into an existing `.yft` without cloth or child meshes, keeping its embedded textures (CLI `replace-model … model.yft.xml --out`) |
| Textures inside models | shown on the model; exported as DDS with the XML | no | no | no |
| Collisions `.ybn` | yes: GUI, CLI (`model`); a few rare shapes left out | no | new triangle mesh from OBJ (CLI `replace-model`) | no |
| Animations `.ycd` | yes: GUI, CLI; some motion approximated | new frames from XML, CLI `ycd-write` | XML: clips, timing and frames, CLI `xml`; `ycd-write` reads it back | new files: CLI `ycd-write` (tracks, tags and clip layout of a template) |
| Facial expressions `.yed` | used for peds | no | no | no |
| Audio `.awc` | yes: GUI, CLI; export WAV | no | no | no |
| Particles `.ypt` | names of effects and rules: GUI, CLI `particles`; keyframes: GUI, CLI `ypt show` and `ypt export`, [see below](#particle-dictionaries) | keyframe values, names, behaviours and copies of rules and effects, on loose files (GUI, also as text; CLI `ypt apply`) | as whole file | no |
| Videos `.bk2` | yes: GUI, CLI | no | no | no |
| Scripts `.ysc`, navigation, vehicle records and the rest | as files only | no | no | no |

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

In the GUI: open the file, then Edit as text. On the command line:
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

`openrage replace-model <path>.ydr model.obj --mods` puts the meshes of an OBJ into a
drawable of the game, in `lml/replace`; with `--out new.ydr` it writes a file instead.
`--lod` adds up to three further detail levels. The layout is in the module documentation
of `crates/rage-formats/src/model/ydr_write/rdr2.rs`.

- The drawable keeps its shaders, textures, skeleton and collision. OBJ materials go to
  its shaders in order (`--shader`: all to one); textures the OBJ names are not used.
- The new vertices of a skinned drawable take the bones and weights of the original's
  nearest vertex.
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

## Collisions

`openrage replace-model <path>.ybn model.obj --out new.ybn` replaces the whole collision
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

## Shader databases

The game keeps its compiled shaders in `shaders_x64.rpf/shaders/fxdb/` (`.fxdb`). Extract one
and `openrage shaders FILE` lists the shaders in it, `--name` picks some (a part of the name or
the number in the list) and `--out DIR` writes their code: DXBC from the Direct3D 12 databases,
SPIR-V from the Vulkan ones. Disassembling it is left to the usual tools (`D3DDisassemble`,
`spirv-dis`). Reading only: a database cannot be changed.

## What is missing, by value for modding

1. Audio `.awc`.
2. Textures inside models, then the cloth and the child meshes of `.yft`.
3. Particles `.ypt`: what `ypt_model` leaves out, textures, models and a view of them.

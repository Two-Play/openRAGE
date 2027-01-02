# GTA V: what each format can do

Every file type of all games in one table: [formats.md](formats.md).

This is the state of the code for GTA V Legacy and Enhanced: what OpenRAGE
reads, what it can change, and where. It was checked in the code, not copied
from other documents; the numbers are measured on the files of both games.

**Nothing written here has been tried in the running game unless a line says
so.** "Written back" means: the file is read, written anew, read again, and
holds the same.

## Words

- **Read:** shown or exported.
- **Edit:** change a part of the file in OpenRAGE (a texture, a sound, a line of text).
- **Import:** build the file from another format (OBJ, openFormats, XML, WAV, DDS).
  The game file is always the template: what the other format does not carry stays.
- **Create:** make a file without a template.
- **GUI** is the explorer, **CLI** the `openrage` command. Every change goes into
  the `mods` folder (or where you chose) and can be undone.
- Files and folders of any format can be copied, cut and pasted in the file list
  (GUI). Models and textures of Legacy and Enhanced differ, so those are refused
  in the other edition, as are scripts.

## Matrix

✅ both games · ◐ with limits, see below · – no

| Format | Read | Edit | Import | Create | Where |
|---|---|---|---|---|---|
| Archives `.rpf` (RPF7, nested) | ✅ | ✅ | – | ✅ | GUI, CLI (`put`, `rm`, `mv`, `mkdir`, `archive`, `defragment`) |
| DLC packs, `.oiv` packages | ✅ | – | – | ✅ | GUI, CLI (`dlc`, `oiv`) |
| Textures `.ytd` | ✅ | ✅ replace, add, remove, rename | ✅ PNG, DDS, `.otd` | ✅ also empty | GUI, CLI (`textures`, `new-ytd --for gta5` or `gta5e`, `import-openformats`) |
| Textures inside `.ydr`, `.yft`, `.ydd` | ✅ | ✅ | ✅ DDS | – | GUI, CLI (`textures`) |
| Props `.ydr` | ✅ | textures, materials | ✅ OBJ, glTF, `.odr` | – | GUI, CLI (`replace-model`, `import-openformats`) |
| Vehicles and fragments `.yft` | ✅ | textures, materials | ✅ OBJ, glTF, `.oft` | – | as `.ydr` |
| Clothing and dictionaries `.ydd` | ✅ | textures, materials | ✅ OBJ, glTF, `.odd` | – | as `.ydr` |
| Collisions `.ybn` | ✅ | ✅ as XML | ✅ XML; ◐ OBJ, glTF | – | GUI (Replace model from file…), CLI (`xml`, `replace-model`) |
| Collision dictionary `.ybd` (one file; three more are leftovers of older versions, one of them is not read) | ✅ | materials of simple shapes | ◐ XML, nothing added or resized | – | GUI (Edit as XML, Import XML…), CLI (`model`, `xml`, `import-xml`) |
| Collisions in `.ydr` | ✅ | – | ◐ OBJ, glTF | – | GUI, CLI (`replace-model --collision`) |
| Maps and types `.ymap`, `.ytyp`, `.ymt` (RSC meta) | ✅ XML | ✅ as XML | ✅ XML | – | GUI (XML window, Edit as text; Import XML…), CLI (`xml`, `import-xml`), `.oiv` packages |
| `.ymt`, `.ymf`, `.cut`, `.pso` (PSO) | ✅ XML | ✅ as XML | ✅ XML | – | as above |
| `.ymt` and others in RBF | ✅ XML | ✅ as XML | ✅ XML | – | as above |
| Text files (`.meta`, `.xml`, `.dat`, …) | ✅ | ✅ | – | ✅ | GUI editor, CLI (`put`) |
| Game text `.gxt2`, `.nametable` | ✅ | ✅ | ✅ text (`.oxt`, `.txt`) | – | GUI editor, Import text…; CLI (`text`, `put` with the text file) |
| Sounds `.awc` | ✅ | ✅ replace, add, delete | ✅ WAV, `.oac` | – | GUI; CLI: export and replace (`audio --replace`, `import-openformats`) |
| Streamed audio `.awc` (music, radio, speech in cutscenes) | ✅ | ◐ replace a channel | ✅ WAV | – | GUI, CLI (`audio --replace-channel`) |
| Audio data `.rel`, `.dat4`, `.dat10`, `.dat15`, `.dat54`, `.dat149` to `.dat151` (sounds, vehicles, radio, mixer, curves, …) | ✅ XML | ✅ as XML | ✅ XML, entries may be added | – | as `.ymap`; single entries also CLI (`audio`) |
| Streaming lists of cutscenes `.srl` | ✅ as text | ✅ | ✅ text | – | GUI (editor, Import text…), CLI (`text`) |
| Animations `.ycd` | ✅ | frames, clip timing | ◐ XML, nothing added or removed | – | GUI (Import XML…), CLI (`clips`, `xml`, `import-xml`) |
| Traffic nodes `.ynd` | ✅ | ✅ | ✅ XML | – | GUI (Edit as XML, Import XML…), CLI (`text`) |
| Navigation meshes `.ynv` | ✅ | values | ◐ XML, nothing added or removed | – | GUI (Import XML…), CLI (`text`) |
| Vehicle records, waypoints `.yvr`, `.ywr` | ✅ | ✅ | ✅ XML, points added and removed too | – | GUI (Edit as XML, Import XML…), CLI (`text`, `import-xml`) |
| Particles `.ypt` | ✅ effects played in 3D, lists, textures, models | textures; the values of curves (GUI Edit effects, or as text) | ✅ DDS and pictures, text | – | GUI, CLI (`particles`, `textures`, `text`) |
| Expressions `.yed` | ✅ | numbers | ◐ XML: constants, springs, weights; steps and tracks stay | – | GUI (Edit as XML, Import XML…), CLI (`text`, `import-xml`) |
| Frame filters `.yfd`, pose matchers `.ypdb` | ✅ | ✅ | ✅ XML, tracks and samples added and removed too | – | GUI (Edit as XML, Import XML…), CLI (`text`, `import-xml`) |
| Character cloth `.yld` | ◐ bounds not shown | numbers | ◐ XML: vertices, weights, edges; nothing added or removed | – | GUI (Edit as XML, Import XML…), CLI (`text`, `import-xml`) |
| Scripts `.ysc` | ◐ code listing | – | – | – | GUI, CLI (`script`) |
| Scaleform `.gfx` | ◐ facts, as `.swf` | – | ✅ `.swf` with the Scaleform tags still in it | – | GUI (Replace… with the `.swf`), CLI (`media --import-swf`) |
| Video `.bik` | ✅ | – | – | – | GUI, CLI (`media`) |
| Move networks `.mrf` | ✅ | numbers | ◐ XML: weights, rates, durations, conditions, curves, clip names; nodes and links stay | – | GUI (Edit as XML, Import XML…), CLI (`text`, `import-xml`) |
| Shaders `.fxc` | – | – | – | – | – |

Any file can also be replaced as a whole with one made by another program
(`openrage put`, or by dropping it on the explorer).

## Models out and in again

In the explorer: **Export to glTF…** or **Export to OBJ…**, change the model in
Blender or another program, then **Import glTF…** or **Import OBJ…** (all in the
context menu of the file). On the command line:

```sh
openrage model <path> -o model.obj          # or model.glb
openrage replace-model <path> model.obj --mods
```

- Keep the names of the materials (`name#2` is shader 2 of the model) and of the
  objects (bones, drawables of a dictionary); numbers programs add to a name
  (`.001`) do not matter. What has no such name goes to the shaders in order.
- glTF also carries bone weights: vertices keep them when the joints are named
  like the model's bones. An OBJ has none; its vertices take those of the
  original's nearest vertex. Vertex colours are in both.
- An export as OBJ keeps other files of the same names, such as an edited
  picture: the window writes into a new folder beside them, the command line
  writes nothing (`--force` overwrites them).
- An OBJ holds one detail level: the others are written beside it as
  `name_lod1.obj` and so on, the collision of a `.ydr` or `.wft` as
  `name_collision.obj`. The window picks them up with the file.
- A `.glb` is the model as the viewer shows it, in its closest detail level.
- Meshes with the same material become one mesh.
- Of a streamed ped's `.yft` the viewer shows the body, which is in `.ydd` files:
  replace those.
- glTF files may use separate buffers and pictures next to them, but no
  compressed geometry (Draco, meshopt); morph targets and animations are not read.

This works for GTA V, GTA IV and Red Dead Redemption 2. Of GTA VI's models only the
vertices can be moved ([more](format-support-gta6.md)).

## Changing materials

The Materials window ("Change materials in the file…" in the viewer's
Materials tab) and `openrage materials` change the numbers and texture names
of a model's shaders and when they are drawn: `--set MATERIAL:PARAMETER=VALUE`,
`--bucket`. GTA V Legacy also takes another preset of the same shader
(`--preset`); the models of GTA V Enhanced keep none. What an Enhanced model
has several copies of is changed in every one. New texture names need some
room in the file's pages: small models may have none left, and say so. Longer
names are not cut.

## Measured

Every file of the kind in both games, written anew and read again:

| | Legacy | Enhanced |
|---|---|---|
| Models (`.ydr`, `.yft`, `.ydd`) as openFormats and back onto themselves | 171,057 of 171,122 (65 refused with a message) | 168,714 of 168,779 (65 refused with a message) |
| Maps, types and other RSC meta as XML and back | 27,651 of 27,651 (26,523 with the same blocks, the others with the same content) | 25,146 of 25,146 (24,246 with the same blocks) |
| PSO as XML and back | 5,513 of 5,513 (4,618 byte for byte, the others with the same XML) | 4,943 of 4,943 (3,973 byte for byte) |
| RBF as XML and back | 236 of 236 byte for byte | 190 of 191 byte for byte (one with a name XML cannot hold is refused) |
| Audio data as XML and back | 511 of 511 byte for byte (277 `.rel`, 234 `.dat4` to `.dat151`); one changed item changes only itself | 515 of 515 (275 `.rel`, 240 others), likewise |
| Streaming lists (`.srl`) as text and back | 3 of 3 byte for byte, and with a step more | 3 of 3, likewise |
| Collision dictionaries (`.ybd`) as XML and back | 3 of 4 (one of an older form is not read) | 1 of 1 |
| `.ynd` and `.ynv` as XML and back | 11,868 of 11,868 | 11,347 of 11,347 |
| Collisions with triangles the writer takes | 28,696 of 28,699 | 26,606 of 26,607 |
| Collision files (`.ybn`) as XML and back with every bound, shape, material, flag and colour | 16,342 of 16,342 | 14,692 of 14,692 |

The refused models have a vertex on a bone their skeleton lacks (bone 255 in
most) or no meshes at all. In Legacy 85 files could not be read to begin with
(broken compressed data, resource version 160); in Enhanced one volume texture
(`cloudnoisevolume` in `graphics.ytd`) does not come back from `.otd`.

Another 4,109 and 3,695 collisions have no triangles or too many for the
writer. The one that differs in both games (`ch1_roadsb_0.ybn`) loses 228 of
3,840 tiny triangles to rounding, see below; two in Legacy
(`des_ranchsafe001_start.ydr`, `_end.ydr`) cannot be read in full and are
refused. The Legacy folder also held `forest_n`, a pack that does not look like
one of the game's own: the models leave it and the car mod `rmodlp770` out, the other rows include it
except for 22 collisions whose own hierarchy is broken.

Run it yourself (a path after the options checks one archive):

```sh
openrage verify --models --openformats   # models as text and back, then written back
openrage verify --collisions --rebuild
openrage verify --meta --rebuild         # metadata to XML and back
openrage verify --textures --rebuild     # also in models and particle dictionaries
openrage verify --paths                  # reads them, and .ynd and .ynv as XML and back
```

## Limits

**Models.** The shaders, the skeleton and the physics stay those of the game
file. A model needs a shader of the template for each of its materials; the
text formats can name other parameter values, but these are not taken over yet
(the import says so). In fragments the distances of the detail levels stay. A
`.ydd` takes the drawables named in the import, the others stay; no drawable can
be added. Meshes whose bones the skeleton does not have are refused.

**Defragment.** Editing an archive appends and leaves the replaced data in the
file. "Defragment" in the context menu of an archive in the `mods` folder, or
`openrage defragment update/update.rpf`, writes it anew without that, also the archives
inside it that were edited. `.oiv` packages can ask for it. Every entry
is compared with the old archive before the new one takes its place. The old one
is kept for undo, so its disk space is only free once that change is no longer in
the history. The game's own archives are never written this way.

**Collisions.** One mesh with at most 32,767 triangles. It replaces the whole
collision, boxes, spheres and capsules included. The corners are rounded to a
grid over the size of the whole collision, so triangles smaller than its step
vanish without a message.

A `.ybn` can also go out as XML and back in: `openrage xml PATH.ybn -o name.ybn.xml`, change it, then `openrage
replace-model PATH.ybn name.ybn.xml --mods` or **Replace model from file…**. That keeps all bounds with their flags,
boxes, spheres, capsules and cylinders, materials (type, room, ped density, flags) and the colours of vertices and
materials. It is the `<BoundsFile>` XML other tools for the game use. Boxes, spheres and search trees around the
polygons are worked out anew. Not taken: bounds that are a single shape instead of a mesh with polygons, and bounds
moved by a transform. Not tried in the running game yet.

**Metadata.** Only structures the original file describes can be used: a
`.ytyp` without interiors cannot get one. Use a file that has what you need as
the template. Fields left out of the XML become zero; XML with an `<error>` in it,
which marks what could not be exported, is refused. A file holding something
its XML does not show is refused before anything is written. The encrypted list
the game's files carry at the end of their header is left out when the data
changes; CodeWalker's files do not have it either.

**Particles.** Textures are replaced, added and removed; one the particles use cannot be removed. The file's memory
pages can only grow as far as the game's page sizes allow, so a much larger texture may not fit (the message says how
much room there is).

"Edit effects" in the context menu shows each effect with its parts and curves and plays it in 3D. The values and times
of a curve's points can change; points cannot be added or removed, and effects cannot be copied. "Export to text…" and
"Import text…" do the same for a whole file. The picture is an approximation: models, trails and textures that are
neither in the file nor in `core.ypt` beside it are soft spots, and where the game decides how many particles there
are, a few are shown.

**Traffic nodes and navigation meshes.** A `.ynd` is written anew from its XML, so nodes and links can be added and
removed. In a `.ynv` only values change: flags, positions, portals. Moving a corner into another part of the file's
search grid is refused.

**Animations.** An animation takes new frames, more or fewer of them, for the tracks (bones) it has; a clip takes new
start, end and speed. Animations have no name in the file and go by their hash. New clips, animations and tracks are
refused, and so is an animation that does not fit into the pages the file can still get: in 307 of the 24,941
files of the Legacy edition there is no room for even their first animation written anew. A full file gets a
larger memory page, of up to 512 KB: that size is common in the game's other resources, but its own clip
dictionaries stop at 256 KB, and this was not tried in the game. A clip's tags and properties are not in the
XML; they stay as they are.

**Flash.** An editor that drops the tags only Scaleform knows (from 1000 on) would break the movie; such a `.swf` is
refused.

**Sounds.** In containers of single sounds they are replaced, added and deleted; in streamed ones (ADPCM) the
channels can be replaced, and others are refused.

## What is missing, by value for modding

1. **Creating `.ymap` and `.ytyp`** from nothing, with structures of our own
   (needed to add entities or interiors to a file that describes none).
2. **Streamed audio** in `.awc` (radio, music): adding and deleting, and codecs other than ADPCM.
3. **Animations `.ycd`** with new clips and tracks.
4. **Navigation meshes** `.ynv` with new polygons: needed by every new interior.
5. **Shader parameters** from openFormats, and models with shaders the template lacks.
6. **Particles `.ypt`:** new points of curves, and new effects.
7. **Audio data:** every entry can be changed, but many fields have no name yet (`Unnamed24`).
8. `.yld`, `.yed`: small demand.

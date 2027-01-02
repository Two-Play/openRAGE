# GTA IV: what OpenRAGE can do with each format

Every file type of all games in one table: [formats.md](formats.md).

Taken from the code, with file counts of the Complete Edition (its `.img` and
`.rpf` archives).

**Nothing written by OpenRAGE has been tried in the running game unless the
last column says so.** "Measured" means: every file of the game was written
again and read back, and the result compared with the original.

- **Read**: OpenRAGE understands the contents, not only the bytes.
- **Edit**: values of an existing file can be changed.
- **Import**: contents come from a common format (PNG, DDS, OBJ, text).
- **Create**: a file can be made without one of the game as a template.

Whatever the format, any file can be taken out, replaced, renamed, added and
removed: in the window, or with `openrage put`, `rm`, `mv`. Changes go to the
update folder, or to the game's files with the originals kept; both can be
undone. In the file list they can also be copied, cut and pasted, folders too
(an `.img` has none).

## Archives

| Format | Read | Edit | Create | Where | Measured |
|---|---|---|---|---|---|
| `.img` (IMG3) | ✅ | ✅ | ✅ empty or from a folder; the game opens one that `common/data/images.txt` names | window, `put`, `rm`, `mv`, `defragment`, `archive` | all 254 tables rebuilt as the game has them (46,654 resources: type, flags, padding and the resource bit) |
| `.rpf` (RPF2, RPF3) | ✅ | ✅ | ◐ empty RPF2, when a package asks for one | window, `put`, `rm`, `mv`, `defragment` | all 49 tables rebuilt byte for byte |

**Defragment.** Editing an archive appends and leaves the replaced data in the
file. "Defragment" in the context menu of an archive in the `update` folder, or
`openrage defragment pc/models/cdimages/vehicles.img`, writes it anew without that. Every entry
is compared with the old archive before the new one takes its place. The old one
is kept for undo, so its disk space is only free once that change is no longer in
the history. The game's own archives are never written this way.

**OpenIV packages.** `.oiv` packages for GTA IV and Episodes from Liberty City
(formats 1.x and 2.x) are installed into the `update` folder and undone as a
whole, in the window or with `openrage oiv install`. A 1.x package can hold
several contents to choose from (`--content`). `openrage oiv export` and `pack`,
and the window, make packages in format 2.2 or 1.1 (`--package-format`). One that
only changes `TLAD` and `TBoGT` is marked as made for the episodes. Not
possible: new RPF3 sound archives, archives inside archives, folders inside an `.img`.

## Contents

| Format | Files | Read | Edit | Import | Create | Where | Measured |
|---|---|---|---|---|---|---|---|
| `.wdr` drawables | 22,603 | ✅ | ✅ meshes, textures inside, materials | ✅ OBJ, glTF, PNG, DDS, `.odr` | – | look: window, `model`; textures: window; meshes: window, `replace-model`, `import-openformats` | all models: 47,046 drawables read back the same, none refused, 83 not compared (see below) |
| `.wdd` drawable dictionaries | 2,280 | ✅ | ✅ meshes of every drawable, materials | ✅ OBJ, glTF, `.odd` | – | look: window, `model`; meshes: window, `replace-model` | see `.wdr` |
| `.wft` fragments (vehicles, breakable objects) | 1,828 | ✅ | ✅ meshes of the body, of its pieces and of the damaged ones, materials | ✅ OBJ, glTF, `.oft` | – | look: window, `model`; meshes: window, `replace-model` | see `.wdr` |
| `.wtd` texture dictionaries | 6,400 | ✅ | ✅ replace, add, remove, rename | ✅ PNG, DDS, `.otd` | ✅ also empty | window, `textures`, `import-openformats`, `new-ytd --for gta4` | 16,220 dictionaries with 136,125 textures (also those inside models) read back the same |
| `.wpl` placements | 1,151 | ✅ | ✅ as text | ✅ text | – | window, `text --import` | all 1,151 files (458,048 records) go to text and back byte for byte |
| `.gxt` texts | 19 | ✅ | ✅ as text | ✅ text | ✅ in code only | window, `text --import` | all 5,498 tables (671,627 texts) go to text and back unchanged |
| `.ide`, `.ipl`, `.dat`, `.cut`, `.tune`, `.sps`, `.dcl`, `.cmb`, `.ped`, `.zon` and other plain text | | ✅ | ✅ | ✅ | ✅ | window | plain text, nothing is converted |
| `.wbn` collisions of map areas | 732 | ✅ | ✅ | ✅ OBJ, glTF | – | look: window, `model`; new: window, `replace-model` | with the fixed things in `.wbd`: 3,184 collisions (25,939,767 triangles) written with their own triangles read back the same; 2 refused (`boat_house_nj.wbd`, too many triangles) |
| `.wbd` collision dictionaries | 347 | ✅ | ✅ but not round shapes alone | ✅ OBJ, glTF | – | look: window, `model`; new: window, `replace-model --drawable` | fixed things: see `.wbn`; things that move: see `.wft` |
| collisions inside `.wft` | 1,828 | ✅ | ◐ all parts but wheels | ◐ OBJ, glTF, named parts | – | look: window, `model`; new: window, `replace-model --collision` | with the things that move in `.wbd`: 14,251 vehicle parts and things (243,355 triangles) written with their own triangles read back the same; 13,056 not compared (wheels, round shapes) |
| `.wad` animations | 1,772 | ✅ | ✅ as text | ✅ text | – | look: window, `clips`; text: window (Export to text…, Import text…), `text --import` | all 1,772 dictionaries (22,866 animations, 1,085,235 tracks, 1.8 billion values) written anew read back the same |
| `.wpfl` effect lists | 5 | ✅ played in 3D | ✅ values and curves, in a window (Edit effects) or as text | ✅ text | – | `particles`, cutscenes; text: window (Export to text…, Import text…), `text --import` | 2,722 effects and rules with 274,756 values and 41,190 curves written anew read back the same |
| `.sco` scripts | 941 | ✅ disassembly | ❌ | ❌ | ❌ | window, `script` | |
| sounds (`audio/*.rpf`) | 3,286 | ✅ | ✅ replace | ✅ WAV | – | window (Replace…), `audio`, `audio --replace`; heard in cutscenes | 1,869 banks (140,254 sounds) and 1,360 of 1,417 streams written anew byte for byte; 57 streams (PCM, or channels that differ) are refused |
| `.wnv` navigation meshes | 10,839 | ✅ as text | ◐ vertices, flags, neighbours, links | ✅ text | – | window, `text --import` | all 10,839 meshes (5,650,934 polygons, 9,383,402 vertices) go to text and back unchanged; their boxes, centres and search trees are worked out as the game has them |
| `.nod` path nodes | 192 | ✅ as text | ✅ as text | ✅ text | – | window, `text --import` | all 192 files (95,137 nodes) written anew byte for byte |
| `.rrr` vehicle recordings | 5,338 | ✅ as text | ✅ as text | ✅ text | ✅ a text is a whole file | window, `text --import` | all files written anew byte for byte |
| `.whm` web pages of the in-game internet | 726 | ✅ as HTML | ◐ texts, links, names of pictures, colours, sizes | ✅ HTML | – | window, `text --import` | all pages go to HTML and back unchanged; every one changed in each text, link and colour reads back the same |
| `.wbs` facial shapes of cutscene heads | 88 | ✅ as text | ✅ offsets of vertices | ✅ text | – | window (Export to text…, Import text…), `text --import` | all files go to text and back unchanged; every one with more and with fewer vertices reads back the same |
| `.rbs` vehicle scripts | 6 | ✅ | ✅ as text | ✅ text | – | window, `text --import` | plain text padded with zeros; the padding is kept |
| `.srl` streaming lists of cutscenes | 5 | ✅ as text | ✅ as text | ✅ text | ✅ a text is a whole file | window, `text --import` | all files written anew byte for byte |
| `.dat11`, `.dat12`, `.dat15`, `.dat16` audio configuration | 16 | ◐ entries and names; values as bytes, of curves as numbers | ✅ as text | ✅ text | ✅ a text is a whole file | window (Export to text…, Import text…), `text --import` | all files (31,832 entries) written anew byte for byte |
| `speech.dat` and other binary `.dat` of the audio | 5 | ❌ | ❌ | ❌ | ❌ | – | no header and no table that says where an entry starts |
| `.fxc` compiled shaders | 612 | ❌ | ❌ | ❌ | ❌ | – | compiled programs for the graphics card; the file as a whole can be taken out and replaced |
| `.art` ragdolls (NaturalMotion) | 2 | ❌ | ❌ | ❌ | ❌ | – | a format of NaturalMotion's own library, only two files |
| `default0.cfg` to `default2.cfg` control maps | 3 | ✅ as text | ✅ as text | ✅ text | ✅ | window, `text --import` | which action a line stands for is only known to the program |
| `.tag` pictures of clips recorded in the video editor | 3 | ✅ | ✅ | ✅ PNG | ✅ any picture | window ("Replace…") | a JPEG picture with a checksum, worked out anew |
| `.cli` clips recorded in the video editor | 3 | ❌ | ❌ | ❌ | ❌ | – | a recording of the game's own memory, frame by frame, which only the game can play |
| `.xls` tables | 4 | ❌ | ❌ | ❌ | ❌ | – | Excel workbooks: take the file out, change it with a spreadsheet program and replace it |
| `.anim` (`ANI8`) | 4 | ❌ | ❌ | ❌ | ❌ | – | animations of one character in another form than `.wad`: length, tracks and still values can be read, but the moving values are bit streams whose coding is not known |
| `title.rgl` | 1 | ❌ | ❌ | ❌ | ❌ | – | an encrypted file of Rockstar's start program |

## Replacing a model

```
openrage replace-model pc/models/cdimages/vehicles.img/turismo.wft car.obj --mods
```

- In the window: **Import glTF…** or **Import OBJ…** in the context menu of the file;
  **Export to OBJ…** and **Export to glTF…** write files that can be read
  again ([more](format-support-gta5.md#models-out-and-in-again)).
- The model keeps its shaders. Materials named after one (`name#2`) go to it,
  others in order (`--shader` puts all on one); a material with a texture of its own gets a copy of its
  shader that shows it.
- What the file does not say (an OBJ has no bone weights, no file has the
  further texture coordinates) comes from the nearest vertex of the original.
- Parts named after a bone move with it, as in GTA V. In a `.wdd`, parts named
  after a drawable replace it.
- Textures of a `.wdr` are put into it. No `.wdd` or `.wft` of the game has
  textures inside; theirs go into the texture dictionary the model uses.
  Where several models share that dictionary, they all see the change.
- Every detail level gets the mesh; `--lod` gives further ones their own.

Measured (`openrage verify --models --rebuild`): every one of the 26,711 files
written anew with its own meshes. 47,046 drawables with 181,067 meshes read
back the same, none was refused, 83 were not compared because the game's own
normals or texture coordinates are not numbers, 0 errors. With the vertices in
another order, as an import has them, 3.1 % of 81.6 million get another
colour, tangent or further texture coordinate than the original: several
vertices at one place cannot always be told apart.

Refused with a message, because it cannot be written yet:

- more detail levels than the model has,
- vertex components of an unknown kind.

Models of several rigid pieces (a scaffold's planks, gulls over a dock) keep
each piece on its bone: parts are named after the bones, others go to the
first piece. Pieces that are not given are gone. What a thing looks like once
damaged is a model of its own, `<bone>_damaged` (in the window under Parts,
hidden at first).

Not changed: skeletons, collisions (unless given, see below) and how a
fragment breaks.

## Changing materials

The Materials window ("Change materials in the file…" in the viewer's
Materials tab) and `openrage materials` change the numbers and texture names
of a model's shaders, their preset and when they are drawn. The change goes
to the update folder and can be undone.

```sh
openrage materials pc/models/cdimages/weapons.img/w_uzi.wdr
openrage materials pc/models/cdimages/weapons.img/w_uzi.wdr --set "0:texturesampler=my_uzi" --preset 0=gta_normal_spec_alpha
```

A preset can be any of the game's `.sps` files with the same shader: another
shader has other parameters. A texture is found by its name in the model, its
dictionary or the parent of that; nothing checks that it is there.

## openFormats

```
openrage export-openformats pc/data/maps/props/roadside/lamps.img/lamp.wdr --out lamp
openrage import-openformats pc/data/maps/props/roadside/lamps.img/lamp.wdr lamp/lamp.odr --mods
```

`.wdr` ↔ `.odr`, `.wft` ↔ `.oft`, `.wdd` ↔ `.odd`, `.wtd` ↔ `.otd`, laid out as
OpenIV writes them. `.odr` and `.oft` of props were compared with published
exports; of `.odd`, `.otd` and skinned meshes none was found, their layout is
from one public description. In the window it is "Export to openFormats…" in the
export menu and "Import openFormats…".

Taken over from the files: meshes and detail levels with their distances,
the numbers of the shaders, embedded textures. Files that were not changed
give no new file, and numbers the text rounded keep the game's exact value.

Kept from the game file, with a note when the files differ: skeleton, lights,
collision and the physics of a fragment. The files hold one vertex colour, up
to six texture coordinates (two on skinned meshes); a second colour is taken
from the nearest vertex of the original. Models, shaders and drawables the
game file does not have cannot be added.

Measured (`openrage verify --models --openformats`): all 33,111 models and
texture dictionaries go to text and read back as the game has them. 26,632
models were written anew from the text and are the same again (shaders,
vertices, triangles, bones); the other 79 have normals or texture coordinates
that are not numbers and are refused.

## Replacing a collision

```
openrage replace-model pc/data/maps/east/bronx_e.img/bronx_e_1.wbn area.obj --mods
openrage replace-model pc/data/maps/props/roadside/rubbish.img/rubbish.wbd box.obj --drawable NAME --mods
```

- The OBJ becomes the whole collision of the `.wbn`. In a `.wbd`, objects named
  after its collisions (as an export names them) replace theirs; others go to
  the one that `--drawable` names (model name, `0x` hash or index).
- OBJ materials named like one of `common/data/materials/materials.dat` get
  it. The others get the material of the original's nearest surface.
- Map areas are written in pieces of up to 8,000 triangles, as the game does.
- Things that move (the game has them in `.wbd` without a hierarchy): every
  OBJ object becomes a shape of its own, of up to 1,088 triangles. The game's
  own are closed and nearly convex; model them like that. An OBJ export has
  one object per shape (`name`, `name#2` …), a GLB joins them.
- Four-sided polygons become two triangles.

A vehicle or another fragment gets its collision together with its model:

```
openrage replace-model pc/models/cdimages/vehicles.img/turismo.wft car.obj --collision car_col.obj --mods
```

- The objects of the collision are named after the original's parts
  (`chassis`, `door_dside_f`, `bonnet`; the second part on a bone is
  `name#2`). A wrong name is refused with the list of the right ones. Parts
  that are not given stay.
- A part keeps its mass, its centre of gravity and its inertia.

Refused, because it cannot be written yet: wheels, and dictionaries that have
nothing but spheres and capsules.

## Files with a text form

These have a text form that is taken out, edited and put back:

```
openrage text pc/anim/anim.img/gun@ak47.wad --out ak47.txt
openrage text pc/anim/anim.img/gun@ak47.wad --import ak47.txt
```

With `--out FILE` next to `--import`, the new file goes there and the game
stays as it is. A text that changes nothing writes nothing. The window's text
editor opens most of them the same way; the texts of `.wad`, `.wpfl`, `.wbs` and
the audio configuration are too long for it. All of them can be taken out and put back in the window with
"Export to text…" and "Import text…" in the context menu. Every text starts
with a short description of its lines.

- `.wad`: the values of every track and frame. Animations can be changed,
  removed and added; a new one needs the tracks of one that is there. Changed
  tracks are stored without loss, so the file grows.
- `.wpfl`: numbers, colours and curves of effects, emitters and particles.
  What is left out of the text stays.
- `.nod`: nodes and links can be changed and added. Other areas name nodes by
  number, so the numbers of existing nodes have to stay. Most flags have no
  known meaning and are shown as hexadecimal digits.
- `.wnv`: moving vertices (the boxes, centres and search tree follow), flags
  and neighbours of polygons, and links such as ladders. Polygons cannot be
  added or removed: neighbouring meshes name them by number, so several files
  would have to change together. Cover points are kept but not shown. Where
  two meshes meet, their vertices have to be moved in both.

- `.rrr`: a line per moment with time, position, velocity, direction and
  controls. Moments can be added and removed. The unit of the velocity is
  measured (about 270 for one metre per second), not known.
- `.whm`: the page as HTML. Tags cannot be added, removed or moved. The style
  every node has in the file is written like in a web page: only what differs
  from the usual or from the node around it.
- `.wbs`: how far every expression moves which vertices of the head, with
  normals and tangents. Vertices can be added and removed, expressions not. The
  unit of the offsets is not known.
- `.srl`: what a cutscene loads and lets go of at each step.
- `.dat11` to `.dat16`: entries can be changed, added and removed; the tables
  of names and places are worked out. What most of their bytes mean is not known.
- `default0.cfg` to `default2.cfg`: the key, button or axis of every action
  before a player changes them. Lines cannot be added, removed or moved.

An exported text put in with "Replace…" is turned back too, if it still has the
name it was exported with (`carrec1.rrr.txt`, `index.whm.html`).

## Replacing sounds

```
openrage audio pc/audio/sfx/resident.rpf/resident/weapons --export sounds
openrage audio pc/audio/sfx/resident.rpf/resident/weapons --replace 1a2b3c4d.wav
```

- In the window, "Replace…" on a sound file takes one or more WAV files.
- A WAV file is named after the sound it replaces, by name or hash; the sounds
  of a bank are mono. A stream (music, speech) gets one WAV with one channel or
  as many as it has.
- Refused: streams that are not ADPCM, and those whose channels differ.
- New audio is IMA ADPCM like the game's, up to 48 kHz.
- The game loads banks into memory of a fixed size (`waveslots.xml`); a note
  is printed when a bank grows.

## What is missing, in order of value

1. Polygons of navigation meshes: adding and removing them, and a view in 3D.
2. The two effect lists of the other kind.
3. Scripts (`.sco`): only worth it with an assembler whose output matches the
   game's files byte for byte.

# GTA VI: changing its files, and what more would take

Every file type of all games in one table: [formats.md](formats.md).

GTA VI's archives stay read-only in OpenRAGE. Changed files are kept one by one
in a mods folder and shown in place of the game's; see
[Changing files](#changing-files). **No mod loader for the game is known, so the
game does not load these files**, and no edited file was ever tried in it.

The rest of this page is the study this was built from.
It covers one build, the Xbox Series build 1.0.2.1 described in
[rpf9-scarlett.md](rpf9-scarlett.md). No game content and no keys are included.

Each statement is marked:

- **[F] Fact:** in the code or in the existing notes, or counted on the local
  files for this study (marked *measured*, see [Method](#method)).
- **[R] Reported:** stated in [rage9-meshlets.md](rage9-meshlets.md), an
  outside contribution, and not reproduced by us.
- **[C] Conclusion** drawn from facts.
- **[Q] Open question.**

## Changing files

### The mods folder

A changed file is kept as a single file below `mods/` in the game folder, by its
full path: `data.rpf/data/example.#mt` becomes `mods/data.rpf/data/example.#mt`,
where `data.rpf` is a folder. Nothing else in the game folder is written. Export,
replace, import, delete (of the changed copy; the game's own files are never
removed), undo, history and the "Mods" view work on these files, in the window
and with `put`, `rm`, `undo`, `history` and `mods`. In the file list files can be
copied and pasted; only files that are not the game's own can be cut.

Every way to change an archive itself is refused before anything is copied, for
plugins and packages too.

```bash
openrage extract "data.rpf/data/example.#mt" -o out
openrage put "out/example.#mt" "data.rpf/data/"
openrage mods --changes
openrage mods --export my-mod.zip     # or a folder
openrage mods --install my-mod.zip    # one step to undo
openrage undo
```

A file in the form OpenRAGE exports it is turned back into the game's format on
the way in, with the file as it is now as the template: `x.#mt.xml`,
`x.#dr.obj`, `x.#fd.txt`, `x.swf` for `x.gfx`, and a picture or DDS file for a `.#td`. This is the same for Import,
Replace and dropping files in the window, and for `put`.

### What can be changed

| Files | How | Changed | Refused |
| --- | --- | --- | --- |
| Metadata (`#mt`, `#map`, `#typ`, …) as resources | editor in the window, "Export to XML…", "Import XML…", `xml` and `import-xml` | values, texts of any length, more or fewer entries in lists | see [Longer lists and texts](#longer-lists-and-texts) |
| Metadata as PSIN or RBF | the same | values; RBF texts of any length | other entries |
| Texts (`#ldbmt`) | the same | texts of any length | new labels |
| Texture dictionaries (`#td`) | Replace in the texture list, `textures --set` | a texture by one of the same size, format and mip levels, from PNG, JPEG, TGA, BMP, WebP or DDS | other sizes, adding, removing, renaming; arrays of cube maps, volumes |
| Texture pools (`.ttpf`) | the same | the same, as a single file beside the pool | textures whose largest level cannot be read |
| Models (`#dr`, `#dd`, `#ft`) | "Export to OBJ" in the window, `model -o x.obj`, `replace-model` | positions and texture coordinates of the most detailed level | other vertices or triangles |
| Scaleform movies (`.gfx`) | "Export to SWF…", import the `.swf` | anything Flash tools keep | Flash files packed with LZMA |
| Height map tiles (`#hdat`) | editor in the window, "Export to text…", "Import text…", `text` and `text --import` | the heights and the two corners | holes in a row, other sizes |
| Mask tiles (`#msk`) | the same | the values, 0 to 512, also of cells that had none | other sizes |
| Animation filters (`#fd`) | the same | tracks and weights; more or fewer tracks | other filters |
| Joint limits (`#jd`) | the same | the angles; 1 to 8 swings of a joint that has some | other sets and joints |
| Collisions (`#bn`) | "Export to" and "Import" as OBJ, glTF or XML, `model -o x.obj`, `replace-model`, `xml` and `import-xml` | the triangles of its bounds and their materials, also more or fewer; as XML also groups and flags | other bounds than there were, moved bounds, spheres, boxes and capsules that stand alone; see [Collisions](#collisions) |
| Sounds (`.awc`) | the sounds window, `audio --replace` | single sounds, from WAV (65,559 of the 71,676 files) | streams, and files with a number for each sound that is not understood; see [Sounds](#sounds) |
| Clip dictionaries (`#cd`), animation dictionaries (`#ad`) | "Export to XML", "Import XML…", `xml` and `import-xml` | the frames, length and duration of animations; start, end and speed of the layers of a clip | other tracks, clips or layers, names; see [Clips](#clips) |
| All others (scripts, …) | extract, replace | the whole file, by one of the same type | a file of another type |

Pictures are compressed as the replaced texture is. Where the picture did not
change, the texture's stored blocks are kept, so an exported and imported picture
gives the same bytes.

A changed pool texture is kept as `mods/pool_textures/<key>.dds`. Models name
textures by the same key, so OpenRAGE shows it on each of them. The pool, up to
several GB, is neither copied nor written: what its tables say about each texture
is not fully known (see [Textures](#textures)). Thumbnails that were made before
keep the old look.

<a id="collisions"></a>
**Collisions.** An OBJ or glTF has an object for the triangles of every bound
(`bound_0`, `bound_1`, …); an object keeps its name, as that says which bound its triangles
go into. A triangle that is still there keeps everything it had. A new or moved one gets
the group of the nearest triangle of its bound, and the other values of its material from
the nearest of that material. Bounds that are not in the file stay. Capsules and cylinders
are objects of their own (`bound_0_shapes`), only there to look at: they are not read back.

The XML is that of Red Dead Redemption 2 with the root `GTA6Bounds`.
Flags are numbers in it, as what they mean was measured in the other game only.
Each polygon belongs to a group whose name is a 64-bit hash; what the groups are for is
not known, so a new face needs one of those there are, given in `PolygonGroups` in the
order of `Polygons`. In a few files the groups are for a few more polygons than the
mesh has: `PolygonGroups` then says `fits="false"`, and such a mesh is only changed when
the XML gives it a list that fits. Mass, inertia and the parts' places stay. A changed mesh is written with a new search tree at the end of the
file, and the boxes around it are fitted; every other bound stays the same to the byte.
Before it is given out, the new tree is read again and must hold all its polygons.
The ray-tracing files (`#bdr`, `#bdd`, `#bft`) are no collisions in this sense but
compiled for the graphics chip, and can only be replaced whole.

<a id="sounds"></a>
**Sounds.** The new audio is stored as the game's is: Opus, one channel, 48,000
samples a second, in packets of 20 ms at a constant size (64 kbit/s). The encoder
is [opus-rs](https://crates.io/crates/opus-rs) (BSD licence), which OpenRAGE plays the
sounds with too. The table for seeking, the peaks and the loudness over time are
worked out anew; the level is set against the other sounds as the old audio's was.
Every other sound of the file stays the same to the byte. Lip movement and markers
stay those of the old sound, so speech of another length will not match them.
Nearly all of the game's 1.84 million sounds are Opus; about 2,000 in two older codecs
and 19 uncompressed ones are all in files that cannot be written yet. Those are 3,781
streams (music, long speech) and 2,332 other files, some with stereo sounds: a table of
theirs has a number for every sound whose meaning is not known and which may have to
fit the audio. Four files are laid out in another way.

<a id="clips"></a>
**Clips.** The XML is that of the other games with the root `GTA6ClipDictionary`; bones
and what a track moves are hashes of names. In a changed animation all tracks without a
change keep their bytes, and a changed one keeps the stored numbers of its other frames;
where its steps are too coarse for the new value they are halved until they are not. A
curve that is packed is stored unpacked with the same steps, which takes more room. A
new value is stored to 0.00005 or a hundredth of its change, whichever is less, a
rotation finer the closer its derived component is to zero (it reads back within 0.06
degrees in all files). Refused are rotations whose squares do not add up to 1, more
values than frames, and changes too small to be stored. With another number of frames
everything is stored anew in steps of a millionth. A longer animation gets as many
blocks of up to 96 KB as the old one had at the most, as each has a hash whose meaning
is not known; one that would need more room is refused. Tags and properties of clips
(sounds, footsteps, …) are not in the XML and stay as they were, also when the timing
changes.

Moving the vertices of a model makes the boxes and spheres that enclose them
larger by as much, and switches off culling clusters by the direction of their
triangles where they moved. Normals and tangents, the other levels of detail, the
collision and the shape for ray tracing (another file) stay as they were and no
longer fit a strongly changed shape.

### Materials of a model

The Materials window ("Change materials in the file…" in the viewer's
Materials tab) and `openrage materials` change the numbers and texture names
of a model's shaders and when they are drawn, within the size the model has.
A texture is named by its key, 16 hexadecimal digits; an empty slot or a
texture that several slots share cannot get another one, and the models keep
no preset. As with every change to GTA VI, the file goes to the mods folder,
which no loader reads yet.

### Longer lists and texts

A list or text of another length has no room in its place. It is written as new
data at the end of the file, and only its pointer and count change; nothing that
was there moves or goes away. A new entry starts as a copy of its neighbour, so
bytes that the XML does not show are those of an entry of the same kind.

Refused are entries added to or removed from:

- maps, which are sorted by their keys (the labels of text tables are one), and
  lists inside lists;
- files with a list of object ids, such as `#typ` and most `#map`: the file has
  16 random bytes for each object, stored in no other place, so which object has
  which is not known. Values and texts of these files can be changed;
- PSIN and RBF files.

[F] What the file says about itself is kept right. The system part is one memory
page of any size up to 64 KB, or of a multiple of 64 KB; a grown file is one page.
Root `+0x4E` is how many 4 KB pages must stay in memory after loading, which
leaves out the description of the types at the end, or 0 for all: a grown file has
0, as its new data is at the end. [Q] The record at root `+0x40` is not
understood. It stays as it is and is neither computed nor removed, so the game
may refuse a changed file.

### Checked

Read-only runs over the local copy, each file changed in memory only, samples
spread evenly over all archives; counts only:

| Files | Unchanged | Changed and read again |
| --- | --- | --- |
| Textures in `#td`: all 2,612 dictionaries, 6,618 textures | 6,617 | 6,617 changed and back; 1 array of cube maps refused; 120 volumes are not read |
| Models `#dr` 5,088, `#dd` 1,519, `#ft` 1,542 | 5,087, all, all | moved and back: 5,087, 1,516, 1,542; the others refused |
| Text tables `#ldbmt`: 3,621 | - | 27,128 texts longer or shorter, and back |
| Metadata `#mt` of `data.rpf`: all 1,286 | - | 2,638 lists longer or shorter, and back |
| Movies `.gfx`: all 87 | 87 as SWF and back | - |
| Height tiles `#hdat`: all 1,476 | all | 2,223 changes, and back |
| Mask tiles `#msk`: all 1,476 | all | 2,424 changes, and back |
| Animation filters `#fd`: all 11 | all | 33 changes, and back |
| Joint limits `#jd`: all 3 | all | changed and back |
| Collisions `#bn`: all 92,199 | all | a vertex moved in 1,844: 1,843, 1 refused as its groups do not fit |
| Clips `#cd`, `#ad`: all 87,992 with 290,787 animations | all, and each of the 413,548 blocks taken apart and put together | every animation stored anew, and 922,402 single changed values; 2,769 more, in 1,105 files, refused because the block would get larger than 96 KB |

Then through the functions of the window, in a folder of links to the game with a
mods folder of its own: extract, change, import, read back and compare, undo:

- whole files: 54 types, up to 20 of each;
- models as OBJ: 60 each of `#dr`, `#dd` and `#ft`, stretched;
- metadata as XML: 150 each of `#as`, `#ascd`, `#cov`, `#kit`, `#ldbmt`, `#map`,
  `#mt` and `#typ`, a value or text changed, and an entry added to a list where
  that is allowed. `#fc` (150) and `#lfc` (80) were put back unchanged, and one of
  each with a changed value;
- textures: 200 dictionaries, and 6 textures of each pool (342), from DDS and PNG.
  HDR textures take DDS only. 2 of the pools' were refused: only a smaller level
  can be read.

Everything else came back as it was wanted. All other files are only known to be read. **Nothing was tried in the
game.**

"Unchanged" means every byte is the same.

### Exported, but not read back

| Export | Why there is no way back |
| --- | --- |
| Models as glTF (`.glb`) | made for other programs: materials and textures are resolved, and the vertices are not in the file's order. Use OBJ |
| Navigation meshes (in a glTF or picture of the map) | most fields of `#nv` are not read |
| Height and mask tiles as pictures (`#hdat`, `#msk`) | the picture has shades, not the values. Use the text |
| The interface's height map (`.mhiu`) | a word of its header looks like a checksum and is not understood |
| Streams as WAV (`.awc`) | a table of their container has a value for each sound whose meaning is not known |
| Scripts as code (`#script`) | not all instructions and tables are known |
| Lists of facts as text (`#pm`, `#pt`, `#rd`, `#sm`, …) | only a part of the file is read |
| Videos as pictures and WAV (`.bk2`) | there is no Bink 2 encoder |

All of these can be exchanged as a whole file, in the game's own format.

## Short answer

1. **Rewriting archives is blocked.** The table of contents is encrypted, the
   code only has the decrypting direction, and every archive checked has a
   256-byte-sized, signature-like record in its header that we neither
   understand nor can create. This is a limit, not a task. [C]
2. **Single files outside the archive are feasible now:** extract without loss,
   edit, write, read again, compare. The first step is a file form that keeps a
   resource's two parts, which today's extraction loses. [C]
3. **Good first writers:** text tables and metadata (`#ldbmt`, `#mt`, `#map`,
   `#typ`, PSIN, RBF), changed within a template file. Then textures, then
   collisions and models whose layout stays the same. [C]
4. **Nothing can be proven to work in the game here.** A file that passes every
   check below is "consistent", not "accepted by the game". [F]
5. **Archives and an overlay should wait for a PC version,** whose build, keys,
   texture layout and mod loader are all unknown. [C]

## 1. Formats

"Understood" is about the bytes, not the display: a reader that shows a model
can skip most of its structure. "Faithful writer" means: unchanged input gives
the same content back, and a change alters only what was meant.

Counts are index entries of the local copy, nested archives included (measured).

Ratings for a writer:

- **A** realistic now, by changing values in the original file
- **B** realistic for changes that keep the layout; more needs research first
- **C** not realistic yet, as essential parts are unknown

### Text and metadata

| Format | Files | Read today | Understood | Writer | What blocks or limits it |
| --- | ---: | --- | --- | --- | --- |
| Plain text (`xml`, `meta`, `txt`) | 546 | as text | fully | **A** | nothing, outside the archive |
| `#ldbmt` text tables | 30,511 | texts by label hash | container and map layout known | **A** for texts | new labels need the slot rule of the hash map (control byte is known from `secondary6`, group choice is not) |
| `#map`, `#typ`, `#mt`, `#as`, `#ascd`, `#cov`, `#kit` (meta resources) | about 259,800 as resources | XML, with the schema in the file | well | **A** for values of fixed size, **B** for lists, strings and maps | a list in place of the file name in the root is not read; 16-byte values of unknown layout are shown as bytes |
| PSIN and RBF (`#mt`, `#fc`, `#lfc`, …) | up to 20,577 | XML | well | **A** for PSIN values and for RBF; **B** for a PSIN rebuild | sections other than `LSCH`, `LENM`, `LRSC` are skipped: copy them unchanged. Whether one of them is a checksum over the data, like `CHKS` in GTA V, is open |

- [F] The GTA V PSO writer (`meta/pso/write.rs`) already uses the original file
  as a template and keeps its schema. It is the model to follow, not code to
  call: GTA VI has other pointers (block in the low 20 bits, offset above),
  other array and map kinds and another section layout.
- [F] Names are hashes. XML shows `hash_…` where the name is unknown, so a
  writer must accept that form and return the same hash.

### Textures

| Format | Files | Read today | Understood | Writer | What blocks or limits it |
| --- | ---: | --- | --- | --- | --- |
| `.ttpf` pools | 57 (62 GB) | 2D, arrays, cube maps | mostly | **B** for replacing a texture by one of the same size, format and mips; **C** for adding or resizing | see below |
| `#td` dictionaries | 2,612 | all levels, no volumes | partly | done for the same shape | parts of the 80-byte record are not read |
| `#tdup` alias tables | few | fully, as far as the engine reads | pairs fully | **A** | the large table has 687,056 bytes after its pairs; the engine's loader does not read them. Copy them |

The pools are **loose files, outside the archives, and not encrypted** [F]. That
makes them the best place for a visible change without touching RPF9. What a
pool writer meets:

- [F] Tiling must be applied in reverse. OpenRAGE does so for `#td`, whose
  textures are tiled the same way.
- [F] *Measured:* 918,223 of 1,026,833 chunks are zlib (49.7 GB), 108,605 use
  BCPack (12.5 GB) and 5 are stored. The reader knows both zlib and stored. [C] So a
  writer needs no BCPack encoder if the engine takes any codec for any chunk. [Q]
  Not shown that it does.
- [F] *Measured:* 267,867 of 357,115 texture records have bits set that our
  reader ignores (the high bits of the third word, and the fourth). [C] They
  probably refer to the block behind the keys. Unknown, so an edit must not
  move allocations or change the mip count.
- [F] *Measured:* behind the keys follow the rest of the block whose size the
  header gives and then **24 bytes per texture that OpenRAGE does not read**. In a
  pool of 17,773 textures all 24 byte columns take all 256 values; of 48 keys
  found in several pools none has the same 24 bytes twice.
- [C] This looks like a digest or an identifier per texture. [Q] If it is a
  digest of the content and the engine checks it, every changed texture needs a
  new one. A few common hashes of the one chunk of the smallest pool did not
  match, which proves little.
- [F] All 57 pools have sorted keys, shards follow `key & mask`. A new texture
  must go to the right shard and place.

### Geometry

| Format | Files | Read today | Understood | Writer | What blocks or limits it |
| --- | ---: | --- | --- | --- | --- |
| `#dr`, `#dd`, `#ft` models | 271,969 | mesh, skeleton, shaders | display part well, rest partly | **B** for replacing within the same buffers; **C** for free import | normals are computed, not read; other vertex parts and the lower LODs are not read; fragment physics unknown; meshlet bounds needed (see below) |
| `#bdr`, `#bft`, `#bdd` ray-tracing data | 295,256 | not itself, opens the model | not | **C** | the acceleration structure. A changed model no longer matches it |
| `#bn` collisions | 92,199 | triangles, capsules, cylinders | partly | **A** for triangle meshes | what the groups of the polygons are for; names of materials and flags |
| `#nv` navigation meshes | 27,644 | polygons | partly | **C** | 44-byte polygons: only corner count and first index known; links and surface kinds unknown |
| `#vert`, `#tsl` | 616 | vertices; numbers | partly | **C** | owner model, other vertex parts, meaning |

- [R] `rage9-meshlets.md` gives the meshlet index buffer, its dispatch record,
  the second vertex offset table and the fields to update in a changed `#dr` and
  in a `#bn` with 16-byte BVH nodes. It fills many of the gaps above and says
  that such models were rendered by the game. We have not checked it against our
  files. Doing so is cheap and decides whether models can move towards **A**.

### Audio, video, animation, scripts and the rest

| Format | Files | Read today | Understood | Writer | What blocks or limits it |
| --- | ---: | --- | --- | --- | --- |
| `awc` sounds | 71,676 | single sounds and streams (Opus) | well | **A** for single sounds, **C** for streams | what the extra table of the streams and of 2,332 other files (flag `0x20`) has for each sound; the lip movement and markers of a sound stay those of the old one |
| `bk2` videos | 797 | picture and sound | well for playing | swap whole file only | no Bink 2 encoder here |
| `gfx` Scaleform | 87 | export as SWF | container | done as SWF | Flash tools can drop Scaleform's own tags |
| `#cd`, `#ad` clips | 87,992 | playback | channels well | **A** for frames and timing | tags and properties of clips and dictionaries |
| `#script` | 746 | listing | header and code partly | **C** | 545 opcodes, not all named; natives scrambled per script; several header tables unknown; stamps shared between scripts |
| `#hdat` height tiles | 1,476 | fully | fully | done as text | nothing known |
| `#msk` terrain masks | 1,476 | values | nearly | done as text | meaning of values, four header bytes: keep |
| `mhiu` height map of the interface | 2 | heights, as a picture | nearly | none | the last word of the header, which looks like a checksum |
| `#pt` particles | 226 | names only | little | **C** | all of a rule but its name |
| `#fd` filters | 11 | entries | well | done as text | meaning of mode 2. The number that was unknown is a CRC-32 over the entries and is worked out anew |
| `#jd` joint limits | 3 | angles | well | done as text | a word per joint and a hash per set: keep |
| `#asd`, `#pmd`, `#datb` | 4 | not | not | swap whole file only | one or two files each, all with a layout of their own: too few to tell a rule from chance |
| `#pm`, `#mmd`, `#rd`, `#cps`, `#cg`, `#cgc`, `#fid`, `#sm`, `#smam`, `#sp`, `mrf` | 84,434 | a list of facts | little | **C** | the payload itself is unknown, see the header of each parser |

[F] `text/ldb.rs` is RDR2's `.yldb`, not a GTA VI format. GTA VI's texts are
meta resources (`#ldbmt`) and are read by `Meta::label_texts`.

### What every resource writer needs first

- [F] Where the system part ends and the graphics part starts is only in the
  archive's record. Extraction therefore adds this record to the file, see
  [extracted resources](#extracted-resources). Files extracted with version
  0.9.0 or older lack it and cannot be read back alone.
- [F] The 16 clear bytes in front of a stored resource hold no header to use:
  they were zero in all 36 resources of ten types sampled (measured).
- [F] The record's flag words are read as sizes; their low four bits and the top
  bit of the system word are masked off. [Q] Their meaning is unknown: keep them.
- [F] `rage-resource`'s builder makes RSC7 pages. GTA VI's sizes are direct
  multiples of 16, not page classes. [Q] The page counts the root points to
  (offset 8) are not interpreted, so a resource must not grow until they are.

## 2. Archives

### What a changed RPF9 needs

| Part | Reading | Writing | State |
| --- | --- | --- | --- |
| Tables (records, hashes, index matrices) | parsed, with checks | serializer missing | feasible [C]; a few header words are unknown (`0x0c`, eight bytes at `0x10` that differ in every archive, `0x18`, `0x28`) [F] |
| Names | hashes only | hash functions known and tested | feasible; a new file needs only its path [C] |
| Chunk lists | three formats | feasible | stored and zlib are enough [C] |
| Compression | zlib, raw DEFLATE | available (`flate2`) | feasible |
| Member encryption | counter mode, parts of a member | the same operation both ways | with the material of the user's own executable, as for reading [F]; not all members are encrypted |
| Table encryption | two chained spans, keys from one executable build | **only the decrypting direction exists** | **limit** [F] |
| Header records | four: types 1, 5, 6 and 9; only type 1 is used | unknown | **limit**, see next |
| Checksums | none known over members besides zlib's own | [Q] | the eight bytes at `0x10` could be one |

**Signature-like record.** [F] *Measured* in seven archives, with headers from
608 bytes to 110 KB: the directory always lists the same four records of 24, 24, 272
and 16 bytes. The first two have the shape of a key record (key, algorithm,
start value). The record of type 6 has 272 bytes with dense content. [C] That is
256 bytes and a 16-byte head, the size of an RSA-2048 signature. Nothing in our
notes shows that or when the engine checks it. [Q]

If it is a signature, only its owner can make a valid one. **We record this as a
limit and do not look for a way around it**, nor for a way around the table
encryption. Whether a selector of zero in the header, which the loader code
skips the transform for, would be accepted was not examined for the same reason.

### Changing a member in place

[R] `rage9-meshlets.md`, section 5: a zlib stream replaced by one that is not
longer, padded with zeros, with header and table untouched, is said to load in
the retail build. [C] This fits what we know: the table describes places and
sizes, and no per-member checksum has been found. Limits:

- [F] The size of every decoded chunk is fixed by the table, so the file keeps
  its exact size. It suits values in metadata, vertices and pixels, not
  growing files.
- [F] Our own reader would **reject** the result: it requires a stream to end
  where the table says (`inflate_exact` in `rpf9/native.rs`). A writer would have
  to hit the exact stored length, or the reader would have to accept padding.
- [F] The report is about unencrypted members only.
- [C] It changes the game's own archive, or a full copy of it (up to 76 GB).

Technically possible as a patch of a copy, verified by reading. Not recommended
now: no loader would use the copy, and the effect cannot be tested here.

### Loose files and overlay

- [F] Texture pools are loose already. Content packs are folders below `pack/`,
  each with an archive that has its own `setup2.xml` and `content.xml`, and these
  can list files and whole archives.
- [F] The engine's resource opener reads files without the `RDS5` magic as plain
  files (`scarlett-engine-notes.md`). [C] So the code has a path for loose
  resources. [Q] Nothing shows that a loose file wins over one in an archive.
- [F] Paths such as `platform:/data/ui/loose/…` are names inside the game's file
  system. They are no sign of an override folder.
- [Q] How the engine finds packs is open (`dlclist.xml` was not found). A new
  pack would also need an archive of its own, with all limits above.
- [C] For GTA V, the `mods` folder works because of a third-party loader, not the
  game. The same is to be expected for a PC version of GTA VI. No such loader
  exists for this console build, so an overlay folder would have no effect.

### Write protection

[F] Every way to change files refuses an RPF9 archive before anything is copied
and names the mods folder instead; no archive is created in a GTA VI folder
(`gta6/install.rs`, `tests/gta6_read_only.rs`).

## 3. Testing

| Can be checked without the game | Cannot |
| --- | --- |
| Unchanged: read → write → read gives the same content; best case the same bytes | whether the game loads the file |
| Changed: exactly the meant values differ, everything else byte for byte | whether it checks a signature, digest or size, and when |
| Every pointer lies in its part, blocks do not overlap, counts agree, maps find each key | whether unread fields must change too |
| Geometry: limits of meshlets, every index valid, bounds contain all vertices | culling, ray tracing, physics, streaming |
| Textures: tile and untile are inverse, for all formats and sizes in the pools | whether the GPU shows it the same way |
| The same rule over all files of a type, not a sample | memory budgets, load order, behaviour online |

Rules for the steps below:

1. **Unchanged first.** A writer is released for a type only when all its files
   come back unchanged; those that do not are refused with a reason.
2. **Never drop unknown bytes.** Copy them from the template. If a change makes
   an unknown field doubtful, refuse the change.
3. **An independent check.** Reading with the same wrong idea hides the error.
   Compare the raw bytes outside the changed ranges as well.
4. Tests in the repository use made-up files only. Runs over the game's files
   stay local and report counts.
5. The window calls the result "not tested in the game".

## 4. Recommended order

Steps 0 to 5 are done as far as [Changing files](#changing-files) says, and of
step 9 the part that needs no new triangles. In place of step 7, changed pool
textures are kept beside the pools. Step 6 is open.

Effort: S = one small pull request, M = several, L = a project of its own with
research. Risk is the chance that the step fails or has to be redone.

### Useful now, without archives

| # | Step | Value | Effort | Risk | Check |
| ---: | --- | --- | --- | --- | --- |
| 0 | Refuse GTA VI archives at the start of `apply_on` | prevents a 76 GB copy that then fails | S | low | test with a small made-up archive: error, nothing created in `mods/` |
| 1 | Lossless extraction: a resource file that keeps both parts, the flag words, type and name hash; all converters read it | base for everything else; extracted files become usable alone | S–M | low | all resources: archive → file → read equals reading from the archive |
| 2 | "Compare two files" for this form, and a round-trip run in `verify` | makes every later step provable | S–M | low | finds a planted change of one byte |
| 3 | Change values in metadata: meta resources, PSIN, RBF; same layout | map placements, object types and game data; largest use | M | low | all files unchanged; one changed value changes only its bytes |
| 4 | Texts: `#ldbmt` with longer strings | translations, visible and simple | M | medium: first growing resource, needs the page counts | all 30,511 files; every label found again |
| 5 | Lists, strings and maps in metadata (rebuild from a template) | add entities and entries | M–L | medium | as 3, plus adding and removing again gives the original content |
| 6 | Work out the unread part of `.ttpf` (record bits, block, 24 bytes per texture) | decides whether step 7 is sound | M, research | high: may stay open | a rule that holds for all 357,115 textures |
| 7 | Replace a texture in a *copy* of a pool, same size, format and mips | liveries and looks, without RPF9 | M | medium, high if 6 stays open | tile/untile inverse; all other textures unchanged |
| 8 | Check `rage9-meshlets.md` against all models and collisions | turns a report into facts; also better reading (real normals, LODs) | M | low | counts and bounds agree in all files, or the exceptions are listed |
| 9 | Replace geometry in `#dr`/`#bn` within existing buffers | edited models from glTF/OBJ | L | high: ray-tracing data goes stale | structure checks, then view both in OpenRAGE |

Steps 0 to 3 were the recommended first package. They need no keys beyond today's
reading, and the file form and comparison would serve a PC version too. The
small formats (`#hdat`, `#msk`, `#fd`, `#jd`), single sounds (Opus) and the frames of clips are
written too.

For users the result of these steps is a set of edited single files, which the
game does not load. The window says so.

### Depends on a released PC version

| Step | What has to be known first |
| --- | --- |
| Reading its archives | executable, keys and table layout of that build. Today's reader accepts one executable by its checksum |
| Textures | a PC pool probably has no console tiling or BCPack [C]; step 7 keeps its idea, not its code |
| Models and collisions | whether vertex, meshlet and ray-tracing data are the same on PC [Q] |
| Overlay folder and installing packages | an existing mod loader and its folder rules |
| Writing archives | whether the PC build asks for signatures, and what its publisher and loaders allow. Not before that is clear |

## 5. Extracted resources and values

### Extracted resources

`extract` writes a resource as before, system part and then graphics part, and
adds 64 bytes at the end (`crates/rage-rpf/src/rpf9/loose.rs`). They hold the
16 clear bytes in front of the stored resource, both flag words, the type, the
name's hashes and the magic `ORG6RES1`. This is OpenRAGE's own form, not one of
the game's. Tools that read from the front are not disturbed. `info`, `xml`,
`compare` and the converters read such a file like one in the archive.

### Commands

```bash
openrage extract "data.rpf/data/example.#mt" -o out
openrage xml "data.rpf/data/example.#mt" -o example.xml
# change values in example.xml
openrage import-xml "data.rpf/data/example.#mt" example.xml --out "changed.#mt"
openrage import-xml "data.rpf/data/example.#mt" example.xml --mods
openrage compare "/full/path/out/example.#mt" "/full/path/changed.#mt"
openrage verify data.rpf --meta --rebuild
openrage verify levels.rpf --rebuild --sample 1000
```

### Changing values

The import compares the XML with that of the file, encodes only the values that
differ, writes them in their place and reads the result again. It refuses the
change when the result does not show exactly the edited XML, or when any other
value has other bytes.

Can be changed: numbers, booleans, vectors, hashes, enums, flags and texts
stored inside their structure in meta resources, PSIN and RBF; texts in RBF may
get longer or shorter.

Is refused:

- map keys, names and types;
- files in GTA V's PSO layout;
- files whose XML exceeds the output limit;
- values whose text does not give the stored bytes again, such as texts with
  Windows line ends, which XML does not keep.

### Checked on the local copy

Read-only runs of `verify` (2026-12-18), counts only:

| Run | Files | Result |
| --- | ---: | --- |
| `data.rpf --meta --rebuild`, all | 19,803 metadata files | unchanged XML gives the same bytes; 23,712,042 values would be written as stored, 13 not (texts with Windows line ends, refused); 56 files of another layout left out; 1 file too large for the XML limit (refused) |
| `levels.rpf --meta --rebuild --sample 1500` | 1,500 of 195,442 | all 37,531,143 values written as stored, no errors |
| `--rebuild --sample …` of `levels.rpf`, `anim.rpf`, `packs.rpf`, `pack` | 4,000 / 1,500 / 1,500 / 1,500 resources | all keep data, flags and name hashes in the extracted form |
| `--rebuild` of `data.rpf`, `textures.rpf`, `script.rpf`, all | 18,911 / 1,365 / 1 resources | the same, no errors |

Samples are spread evenly over the archive. They say nothing about the files
not in them: `levels.rpf` as a whole was not checked, as a full run takes hours.
By hand, on one meta resource and one RBF file: extract, XML back unchanged
gives the identical file; one changed value changes only its 2 or 4 bytes.
Nothing was tried in the game.

## Method

Read: the documents named above, `crates/rage-rpf/src/rpf9/`, the GTA VI parsers
in `crates/rage-formats/src/`, and the write paths of `openrage-app`. Nothing of
the game was run or changed. *Measured* values come from small throw-away
scripts that only read:

- file counts from OpenRAGE's existing index of the local copy; the counts per
  type depend on which nested archives and names it knows;
- clear header fields of all 22 archives; types, sizes and the number of distinct
  byte values of the header records in seven of them, decoded as OpenRAGE's
  reader does. No contents were kept;
- tables of all 57 texture pools;
- the 16-byte prefix of 36 resources.

Not checked: the engine's code for signatures and texture digests, all statements
marked [R], and how many members are encrypted.

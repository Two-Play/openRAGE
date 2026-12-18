# GTA VI: what writing its formats would take

Status: steps 0 to 3 of the [recommended order](#4-recommended-order) are
built, for the command line only; the rest is a study. GTA VI's archives stay
read-only in OpenRAGE, and no edited file was ever tried in the game.
It covers one build, the Xbox Series build 1.0.2.1 described in
[rpf9-scarlett.md](rpf9-scarlett.md). No game content and no keys are included.

Each statement is marked:

- **[F] Fact:** in the code or in the existing notes, or counted on the local
  files for this study (marked *measured*, see [Method](#method)).
- **[R] Reported:** stated in [rage9-meshlets.md](rage9-meshlets.md), an
  outside contribution, and not reproduced by us.
- **[C] Conclusion** drawn from facts.
- **[Q] Open question.**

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
- [F] There is no writer for RSC meta resources in `rage-formats`, for any game.
- [F] Names are hashes. XML shows `hash_…` where the name is unknown, so a
  writer must accept that form and return the same hash.

### Textures

| Format | Files | Read today | Understood | Writer | What blocks or limits it |
| --- | ---: | --- | --- | --- | --- |
| `.ttpf` pools | 57 (62 GB) | 2D, arrays, cube maps | mostly | **B** for replacing a texture by one of the same size, format and mips; **C** for adding or resizing | see below |
| `#td` dictionaries | 2,612 | largest level, no volumes | partly | **B** for the same shape | only the largest level is read; parts of the 80-byte record are not read |
| `#tdup` alias tables | few | fully, as far as the engine reads | pairs fully | **A** | the large table has 687,056 bytes after its pairs; the engine's loader does not read them. Copy them |

The pools are **loose files, outside the archives, and not encrypted** [F]. That
makes them the best place for a visible change without touching RPF9. What a
pool writer meets:

- [F] Tiling must be applied in reverse. The patterns are known and public; only
  the direction from tiles to rows exists today.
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
| `#bn` collisions | 92,199 | triangles, capsules, cylinders | partly | **B** within existing counts | two bound kinds known; other polygon kinds and the BVH are not read; material names unknown |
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
| `awc` sounds | 71,676 | single sounds and streams (Opus) | well | **B** | an Opus encoder; seek tables; the two extra tables (flags `0x20`, `0x40`) are skipped; our AWC writer is for GTA V's single sounds only |
| `bk2` videos | 797 | picture and sound | well for playing | swap whole file only | no Bink 2 encoder here |
| `gfx` Scaleform | 87 | export as SWF | container | **B** | not looked at for this study |
| `#cd`, `#ad` clips | 87,992 | playback | channels well | **B** | tags and properties of clips and dictionaries, data behind some blocks, hashes of movers; needs a channel encoder |
| `#script` | 746 | listing | header and code partly | **C** | 545 opcodes, not all named; natives scrambled per script; several header tables unknown; stamps shared between scripts |
| `#hdat` height tiles | 1,476 | fully | fully | **A** | nothing known |
| `#msk` terrain masks | 1,476 | values | nearly | **A** for values | meaning of values, four header bytes: keep |
| `#pt` particles | 226 | names only | little | **C** | all of a rule but its name |
| `#fd` filters | 11 | entries | well | **A** for weights | mode 2, one number: keep |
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

[F] `install.rs` refuses an RPF9 archive before anything is copied, and creates
no archive in a GTA VI folder (`tests/gta6_read_only.rs`). Before step 0 the
command line and plugins would have copied the whole archive into `mods/`
(`levels.rpf`: 76 GB) and failed only then.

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

Steps 0 to 3 are done, see [What steps 0 to 3 can do](#5-what-steps-0-to-3-can-do).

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
reading, and the file form and comparison would serve a PC version too. Small
formats (`#hdat`, `#msk`, `#fd`) fit beside step 3 if someone wants them. Sounds
(Opus) and clips come after that, each M to L.

For users the result of these steps is a set of edited single files. They cannot
be put into the game with OpenRAGE. The window must say so before editing starts.

### Depends on a released PC version

| Step | What has to be known first |
| --- | --- |
| Reading its archives | executable, keys and table layout of that build. Today's reader accepts one executable by its checksum |
| Textures | a PC pool probably has no console tiling or BCPack [C]; step 7 keeps its idea, not its code |
| Models and collisions | whether vertex, meshlet and ray-tracing data are the same on PC [Q] |
| Overlay folder and installing packages | an existing mod loader and its folder rules |
| Writing archives | whether the PC build asks for signatures, and what its publisher and loaders allow. Not before that is clear |

## 5. What steps 0 to 3 can do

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
openrage xml "/full/path/out/example.#mt" -o example.xml
# change values in example.xml
openrage xml "/full/path/out/example.#mt" --import example.xml -o "changed.#mt"
openrage compare "/full/path/out/example.#mt" "/full/path/changed.#mt"
openrage verify data.rpf --meta --rebuild
openrage verify levels.rpf --rebuild --sample 1000
```

### Changing values

`--import` compares the XML with that of the file, encodes only the values that
differ, writes them in their place and reads the result again. It refuses the
change when the result does not show exactly the edited XML, or when any other
value has other bytes. The output must lie outside the game folder.

Can be changed: numbers, booleans, vectors, hashes, enums, flags and texts
stored inside their structure in meta resources, PSIN and RBF; texts in RBF may
get longer or shorter.

Is refused:

- adding or removing entries, map keys, names and types;
- texts stored outside their structure (behind a pointer);
- files in GTA V's PSO layout or plain XML text;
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

## 6. Decisions needed

1. May edited files be offered in the window although no one can use them in the
   game yet? Recommendation: yes, marked as not tested in the game.
2. Invest in textures (6, 7) or models (8, 9) before a PC version?
   Recommendation: only step 8, as it improves reading as well.
3. Leave archives alone, in-place patching included? Recommendation: yes, until
   a PC version and its loader exist.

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

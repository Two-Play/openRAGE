# Scarlett engine notes: textures, names, map tiles

Static observations of the executable identified in
[rpf9-scarlett.md](rpf9-scarlett.md) (same SHA-256), made with Ghidra 12.2
(import without auto-analysis, functions decompiled one by one from the
`.pdata` bounds) and checked against the game's own data files. Nothing was
run. Addresses are virtual addresses of this build. No game code, bytes or
keys are included.

"Checked" below means: the rule was applied to the local game files and the
stated number of entries matched. Everything else is what the decompiled code
does, not an observation of the running game.

## Name hashes

- The 64-bit wrapper `0x144f66800(namespace, text)` picks a function from a
  registry of 16 namespaces (`registry + namespace * 0x58 + 0x28`). The
  initialisation at `0x145c35461` sets namespaces 0, 10, 11 and 12 to the raw
  leaf and all others (1–9, 13–15) to the normalized leaf. So the namespaces
  only separate tables; there are two hash functions, both already in
  `rage_rpf::rpf9_names`.
- Texture names, drawable names and map tile names are hashed in namespaces 2
  and 5: the normalized MurmurHash3 leaf (`hash64`).
- A name reference in a resource is a chain of tagged pointers: tag 5 holds a
  ready 64-bit hash at `+8`, tag 0 holds the text at `+8` (hashed on use);
  the other tags link to the next element (`0x144f668f0`, `0x1400b7ed0`).
- Metadata field names: `name64` (`0x8BFB6095`), `parents` (`0x75D16ADF`),
  `parents64` (`0x86AAB4BF`) and `parent64` (`0xE5CDB664`) are the Jenkins
  hashes of the map file fields shown as `hash_…` today. A map file thus
  carries its own 64-bit name and those of its parents, next to the 32-bit
  ones.

## Resource stores

Each store is constructed with its name and the type number of the files it
holds (`0x1419ca0b0`; `TxdStore` inline at `0x141dc8660`):

| Type | Store | Type | Store |
| ---: | --- | ---: | --- |
| 5 | TxdStore | 86 | FrameFilterStore |
| 14 | fwdbStore | 89 | ScriptStore |
| 15 | BvhDrawableStore | 95 | ComputeGraphStore |
| 16 | BvhDwdStore | 96 | AnimScriptDataStore |
| 17 | BvhFragmentStore | 99 | ComputeSchemeStore |
| 18 | StreamVertex | 101 | FacialTangentSpaceLutStore |
| 64 | NetworkDefStore | 102 | MotionMatcherStore |
| 66 | ScaleformStore | 103 | FacialIdentityStore |
| 67 | ClipStore | 104 | ImageMaskStore |
| 69 | PoseMatcherStore | 105 | HeightMapStore |
| 70 | MotionStore | 109 | RigStore |
| 72 | PtFxAssetStore | 110 | SecMotionAssetMapStore |
| 73 | MapDataStore | 114 | ComputeGraphConstantsStore |
| 74 | MapTypesStore | | |
| 77 | JointLimitDictStore | | |
| 78 | AnimStore | | |

A content pack `<name>` is mounted from `<name>.rpf` and needs a `<name>.zmt`
beside it (`0x143339340`); `z` is the platform-neutral spelling of the `#`
family.

## How a model gets its textures

A shader names a texture by the 64-bit hash of the texture's name. The lookup
(`0x144f66ac0`, inlined copy in `0x144f66960`) has two steps:

1. **Alias tables.** Up to 255 tables of `(key, target)` pairs, sorted by
   key. If the key is in one of them, it is replaced by the target. One level
   only; the first table that has the key wins.
2. **Pools.** The pools are searched in the order they were registered. A
   pool is skipped unless `key & mask == shard`. In a pool the keys are
   sorted; pools with 2,049 to 65,535 textures get an index of 1,024 buckets
   over the top ten bits of the key (`key >> 54`), then a binary search.

A second, merged index (4,096 buckets over `key & 0xfff`) is built later and
gives the same answer.

### Pool files (`.ttpf`)

- The outer `RDS5` file is a general chunked container (`0x140f435f0`): chunk
  count at 4, size at 8 (the engine keeps the low 40 bits), chunk words from
  16. Files without the magic are read as plain files.
- `ETPF` header (`0x143bdd340`): magic, version (634; bit 1 of byte 5 must be
  set), texture count at 8, size of a trailing block at 12; then 16 bytes per
  texture, then the 64-bit keys.
- **Shards.** A pool named `<name>_<n>_<m>.ttpf` holds exactly the textures
  with `key & m == n`; `m + 1` must be a power of two and `n <= m`.
  Checked: all 36 such pools (`ttdb_maps_*_7`, `ttdb_terrain_*_7`,
  `ttdb_props_*_3`, …), 352,461 textures in 46 pools, no exception.

### Alias tables (`.#tdup`, magic `EDUP`)

Loaded by `0x141acd830` from `<name>.ztdup` (`0x14582c370`):

| Offset | Content |
| --- | --- |
| 0 | `EDUP` |
| 4 | u32 number of pairs |
| 8 | pairs of u64 key and u64 target, sorted by key |

The engine reads no further. In the game files the entry with the name hash
`21e7013df19fb4fa` is such a table: one in `textures.rpf` (17,431 pairs) and
one in each pack (0 to 33 pairs). Checked for the large one: no key is in
any pool, every target is (6,845 different targets). After the pairs it has a
u32 length and that many bytes more (687,056: evenly spread bytes, no order,
no pool key or alias key among them as 64-bit or 32-bit values). The loader
closes the file after the pairs, so a reader can skip them.

In memory the keys and the targets become two arrays, and a table of more
than 1,024 pairs gets an index of 1,024 starts by the key's top 10 bits. Up
to 255 tables can be loaded.

OpenRAGE's texture catalog does not read these tables yet, so a model whose
shader names an alias gets no picture.

### Texture names

The key is `hash64(name)`. Names follow the model or material they belong to
with a suffix. Checked against the pool keys with the names OpenRAGE already
knows as stems:

| Suffix | Hits | Meaning (by position in the shader) |
| --- | ---: | --- |
| `_ab` | 6,223 | colour |
| `_nm` | 5,905 | normal map |
| `_ma` | 5,636 | material, first |
| `_mb` | 1,387 | material, second |
| `_em` | 944 | emissive |
| `_tint` | 690 | tint |
| (none) | 648 | |

21,457 of 352,417 keys get a name this way (a third of the prop pools; none
of the ped, vehicle and UI pools, whose stems are not model names).

## Map tiles

The world is cut into cells of 512 m (`0x140ac04e0` multiplies by 1/512 and
rounds down). A cell is named `<n|s><row>_<e|w><column>`, two digits each:
a non-negative index `i` is written as `n`/`e` and `i + 1`, a negative one as
`s`/`w` and `-i` (`0x1400b7ed0`, `0x1400b82d0`). So `n01_e01` starts at the
origin and `s01_w01` ends there.

A cell has 8 × 8 parts of 64 m, numbered `x + 1 + y * 8` from the cell's low
corner (`0x1400b83f0`): 1 to 64, three digits.

| Name | What | Checked |
| --- | --- | --- |
| `<cell>_<part>_hd` | terrain model, near (level 0 or 5 of the entity) | 111 `.#dr`, 93 `.#bdr` newly named |
| `<cell>_<part>_lod` | terrain model, level 1 | format string only |
| `<cell>_<part>_slod_children` | dictionary of the far models' children | 11,904 `.#dd`, 11,088 `.#bdd` newly named |
| `<cell>_nm` | normal map of the cell | 683 pool keys |
| `<cell>_lod_nm` | the same, far | format string only |
| `<cell>_tint`, `<cell>_grass_mask` | | 687 and 697 pool keys |
| `<cell>_slod_<ab\|nm\|ma\|mb>` | far textures of the cell | 697 each |
| `<cell>_lod_<nnn>_<ab\|nm\|ma\|mb>` | textures of a part | 44,595 pool keys |

The texture names are built by `0x1413fa7b0` (`%s_lod_%03i_%s`, `%s_lod_mb`,
`%s_grass_mask`). With these, about 49,500 of the 76,688 keys of the terrain
pools have a name. The entity's name is compared as a hash, so the case of
`_HD`/`_LOD` in the executable's strings does not matter.

### How a terrain model gets its cell's textures

A terrain model does not name all of its textures itself. For an entity
marked as terrain (`0x1400b64e0`), the engine works out the cell from the
entity's position, checks that the model's name is the one the table above
gives for that cell and part, and goes through the model's shaders. A
shader's parameters are 16 bytes each (count in the byte at 4, list at
`0x50`): the 32-bit hash of the parameter's name at 4 and its kind at 12, 0
for a texture (`0x1400b6600`). If the texture named there is `<cell>_nm` (or
`<cell>_lod_nm` for the far model), the cell's other textures are requested
by their built names and kept in a table by slot (`0x1413fa460`). The slots
are 14 hashes of sampler names at `0x1463dd6d0`; three were found: 3
`lookup`, 4 `splatmap`, 12 `grass_mask`. Slot 11 is `<cell>_lod_mb`.

A texture that is not found leaves its slot empty; the lookup returns null
and nothing else is tried.

Checked on all far terrain models under `map/terrain`: they have one of two
shaders, and their textures are named after the model.

| Model | Its textures | `0xd76ad078` | `0x31873a26` |
| --- | --- | ---: | ---: |
| `<cell>_<part>_lod` (level 1) | `<cell>_lod_<nnn>_…` | 29,759 | 14,844 |
| `<cell>_<nnn>_slod` (level 2) | `<cell>_slod_…` | 8,016 | 3,136 |
| `<cell>_slod2` (level 3) | `<cell>_slod2_…` | 527 | 166 |
| `<cell>_<cell>_slod3`, `_slod4` (a block of cells) | the model's name and `_…` | 222 | 13 |

The first shader names `_ab` (as `DiffuseTex`), `_ma`, `_nm` and `_mb`; the
second `_ma`, `_nm`, `_mb` and four textures that have no such name. Of five
models of a block the normal map has no such name.

The near models (`_hd`) bind `tinttexture` (`0x3fb7964f`) too: `<cell>_tint`,
the colour of the cell's grass from above, or a pattern of dirt; `<cell>_grass_mask`
says where grass grows. It is not their base colour. Mixing it in where the
mask says grass brings the near colours only a little closer to the far ones
(mean error 0.185 → 0.172), so OpenRAGE leaves it out.

The near shaders colour each layer further. Names found for their numbers
(four values each, one per layer): `tintintensity` (`0xdb26e4de`),
`tintblendamount` (`0x1caef69a`), `verttintintensity` (`0x81bc5bca`),
`tintbump` (`0xb2eb6d95`); `tintbumptexture` is `0x1a016c7e` and
`grassmasktexture` `0x07bc8533`. The first three bytes of a vertex's shading
are a colour for it: on the heaps of the quarry (cell `s03_w09`) the far
picture is the layers times that colour (in linear light), orange streaks and
all, while the layers themselves are plain grey. How the numbers weigh the
vertex colour against `tinttexture` is not worked out: over all cells no
single rule fits (with `verttintintensity` 1 the vertex colour shows in some
shaders and not in others).

OpenRAGE therefore does not compute the tint. It brings the layers to the
colours of the far picture of the cell (`<cell>_slod_ab`): the mixed layers
times what that picture differs from the layers' mean colours, read no finer
than its blocks of 4 × 4 pixels (2 m). Near and far then agree by
construction, and the layers keep their detail.

The near models (`_hd`) mix four layers by their vertices. Over four cells,
the mean of that mix is within about 15 % of the mean of `<cell>_slod_ab` at
the same place, whatever the cell's `_tint` is (its mean differs by a factor
of 2.5 between those cells): the tint is no plain factor on the layers.

The second one does not name `_ab`. What it has as `DiffuseTex` is a picture
of what stands on the ground (tree tops, roofs), filled between them, without
roads; three of the unnamed ones look like its `_ma`, `_mb` and `_nm`. How
the game lays these over the ground was not looked at. OpenRAGE gives such a
shader the `_ab` named like its `_nm` as its colour: roads and lots then show
as on the near model. A `_lod` texture is shared by the four parts of a
`_slod` (each uses a quarter of it), so its number is not the model's.

Counted on the files (all terrain models in `levels.rpf`): 35,970 of 44,462
near models (`_hd`) have a texture parameter naming `<cell>_nm`, none of the
11,152 far models has one, and every shader of the model looked at has its
own base texture besides. For a viewer that shows only the base texture
nothing has to be bound by cell name; the textures requested here are the
extra ones (lookup, splat map, grass mask).

## The map in the pause menu

- The map's pictures are models, not textures:
  `levels.rpf/levels/americas/map/minimap.rpf` holds 1,204 drawable
  dictionaries and one metadata file, `minimap_maps.rpf` 2,152 more (those
  of interiors have names such as `NB23_BNK_1_GF`).
- A map layer has a grid of tiles (`0x14168bd30`): columns and rows as 16-bit
  numbers at 16 and 18 of its description, the most tiles at 20, its name at
  8 and its kind at 36. Kinds 1 and 2 name a tile
  `minimap_<tile>_<layer>` with the tile as `%c%02d%c%02d` (as a cell, without
  the underscore, counted from the layer's origin row and column;
  `0x14168c1d0`). Kind 0 names it `<layer>_<row>_<column>`. Kind 2 also reads
  `platform:/data/ui/loose/map/data/map_buildings`.
- The metadata file in `minimap.rpf` gives the bounds −13,000 to 7,000 (x),
  −9,000 to 11,000 (y), −50 to 500 (z), two sizes of 2,048 and 2,048 rows of
  a start and two counts.
- `data/ui/loose/map/data/map_data.#mt` describes the layers with 32-bit
  hashes.

The rule holds for the files. A tile is 1,024 m, named like a cell without
the underscore: `n01e01` spans 0 to 1,024 in x and y, `s01w01` ends at the
origin, `n02e03` starts at x 2,048, y 1,024 (measured on exported models; the
vertices are in world coordinates, so a tile needs no placement). Five layers
name 1,061 of the 1,205 entries of `minimap.rpf`:

| Dictionary | Tiles | Models in it (`maptile_3d01_…`) |
| --- | --- | --- |
| `minimap_<tile>_3d01_water_std` | 504 (n13 to s11, e07 to w14) | `water_std`, `water_routes_std`, `water_shallows_std` |
| `minimap_<tile>_3d01_terrain_std` | 156 (n10 to s08, e03 to w10) | `terrain_std`, `terrain_detail_std` |
| `minimap_<tile>_3d01_buildings_std` | 134 | `buildings_std`, `helipads_std` |
| `minimap_<tile>_3d01_routes_std` | 134 | `routes_cd_std`, `routes_ab_std`, `routes_aplus_std`, `routes_lanes_std`, `routes_rail_std`, `routes_runway_std`, `routes_racetrack_std`, `routes_tunnels_std` |
| `minimap_<tile>_3d01_reflections` | 133 | `reflections`, `reflections_blockers` |

144 entries of `minimap.rpf` have no name yet.

The map is drawn from geometry alone. Every model in these dictionaries has
one shader (hash `0x3d88f3f5`, material `minimap`) and no texture; what a
surface is (water, road class, building) is which model it is in, and the
colours come from the layer descriptions, not from the files. `minimap_maps.rpf`
holds the floor plans of interiors the same way (`NNNNN_building_int_std`,
`…_hdg`). To show the map, OpenRAGE can load the five dictionaries of each
tile and give each model a flat colour by its name.

## Other observations

- `levels/americas/sp_manifest.#mt` lists 1,358 32-bit name hashes with
  three flags each. Some are names of scripts, interiors and map sections
  (`ds_04_stuntman_party_ramp_vand`, `tw10_02c_jwl_1`).
- Height data: `HeightMapStore` (type 105) with
  `platform:/data/heightmapStreaming.zmt` (`0x1457f5750`) and the fallback
  `common:/data/levels/americas/fallback_heightmap.dat`.

### Colours of props and buildings

Many props and buildings bind a `tintpalettetex` (`0x2c8d7182`) whose key is
the 64-bit hash of `<model>_pal`. The blue channel of their vertex colour
(slot 24) is a small whole number (0 to about 40): which colour of that
palette a vertex takes. Their colour texture is grey or a white stand-in of
4 × 4 pixels. Their stand-ins from afar (`_lod`, `_slod`) have the colours
baked in, so they look right where the close models stay pale.

The palettes are in the model itself: the shader group (drawable + 16) points at
offset 48 to a list of pointers to texture records, ended by a 0. The key in the
record's asset is the one the shader names. The textures are one-dimensional
(shape 0) and hold sRGB pixels of 4 bytes. The width `w` also says how they are
divided: with `k = w & 7`, a row has `2^(8 − k)` colours, there are
`w >> (8 − k)` rows, and what is left behind the last row is no colour. A slot
nobody filled is `ffbbff`. Examples: a T-shirt on a hanger has 128 rows of 64
colours, the volleyball 4 of 16.

The colour is that of the texture times that of the palette. Which row counts, an
entity of a map says in `tintValue`; the first is the usual one. The instances of
a list have a `Tint` of 32 bits, whose meaning is open.

Vehicles have palettes too (rims, tyres), but only with loud stand-ins (red,
yellow): their colours come from elsewhere (see "Vehicles"), so OpenRAGE leaves
these palettes out.

The letters of road signs are flat pieces with a distance map (`distancemap`,
`0x0dbc5a4e`, and `0xcdab98a0`, name unknown): red is 0.5 on a letter's edge
and more inside. What is below is not drawn; the palette gives the colour.
They are models of their own: a board of a motorway comes without letters, and
the map puts them in front of it. On the boards (`7F04A63A`, `B9C159DA`) the
palette colours both layers, the metal and the foil over it (`7D4F12E2`).
Other shaders with two layers have a palette too, but there the second layer is
often rust. Which number says whether it is coloured was not found.

The shader number `0x4344d2cc` of terrain holds two values, how often the
layers repeat along each texture coordinate. Roads repeat a few times across
and many times along (3 and 36, for one).

### Glass

Lights (`389206D1`), bottles (`E3BA3129`, `8F4813D5`), panes that break (`6A817597`, `298C4C0F`), counters
(`18AC9863`), street lamps (`710B2E3F`), drinks (`12839CA7`, `656A1CDB`), `DB8B21BD`, `D9EC330C` and the windows of
vehicles (`FA9CC069`) bind a palette (`2F4646CF`). It holds
what the glass takes from the light: what comes through is 255 less that. The red of the second vertex colour (slot
25) is the column. The third of its four rows gives the colours one expects of thin glass; that choice is ours. For
props the number `2054B735` times the depth `0F2E7960` says how much of it counts: 500 in 2 mm, all of it, for a beer
bottle, next to nothing for a table; for lights it is always 1. `1C250A16` seems to be how much the glass scatters. In lights a red of 0 is no
glass at all (reflector, socket), 255 a part of the case. The palette of the lights is clear in column 0, amber
in 2, red in 3. Their colour picture is no picture of a colour but the normal map of the ribs.

The alpha of the colour picture says how dense the glass is: 64 of 255 for clear glass, up to 255 for lamps of salt.
Plain white (`1e2c9340e14a7d07`) stands for no picture; as a palette it leaves the colour to the numbers.

Many models of glass hold a solid copy of themselves (`BCF03FC1`) in the same level of detail. Byte 52 of a model says
in which passes it is drawn, a bit for each: 0xFF for nearly all. Models that differ come in pairs, one with bit 0 and
one without (0xC1 and 0xAE, 0x81 and 0xEE, 0xD1 and 0xAE); so do fences, signs and heaps of rubbish. Bit 0 is taken for
what the camera sees. What the other bits stand for is not known.

### What glows

Lamps, screens and neon have a picture of the light they give off (`8E0D63EE`), a colour for it (`7AB0FD74`, 0 to 1 as
sRGB) and a strength (`5FCB8723`, 1 to 2.4). The emitters of lamps (`am_lights_emitters.rpf`, such as
`le_b_bottlechand_01a`) are only the part that glows, in plain white; the lamp itself is another model. The shaders of
house windows (`4DBCAECB`, `281E9287`) have the picture without a strength.

### The material map

The picture of the parameter `C6F46E79` has red for metal (249 on a can, 0 on cloth), green for roughness (249 on a
rug, 0 to 5 on a lens) and blue for how much light gets there. On clothes (`39DDB9CA`, `D5ED50F4`) green is 128 on
average in every picture looked at: there it only says what is rougher or smoother than the material. Which number of
the material says how rough that is was not found (none tells leather and rubber from cotton).

### Clothes

- A body or a garment is cut into segments; the red of the third vertex colour (slot 26) is a vertex's segment, and
  no triangle mixes two. The state of a piece names the space its numbers are in (`1D52BC91`) and, for each space, a
  set of 256 bits of segments that it hides of other pieces (`35FF19D7`; bit = number − 1). Shirts hide arms and
  chest, trousers under a shirt lose the waistband. An item can leave both out and take them from its parent.
  In a sorted map such a set follows its 4 bytes of key at once.
- `3B7601DE` has, for each space, a number (0, 1, 2, 128, …, it seems a bit for each state) and a set of up to 32 zones.
  For the space `A9E764EB` these are the greens of slot 26 (0, 1, 10, 11, 20, 21), so a second and coarser division.
  Some sets name all zones of a garment, so they do not say what is hidden; rather how a piece fits under another.
- `83698D93` lists places for prints (chest, back, …) of 418 shirts. Which print goes there was not found: the
  pictures that kits name beside it (`B70A22C1`) are wrinkles, masks of dirt and the maps of merged garments.
- Hair is a model of one triangle in a file of 2 KB (`metapeds_hair.rpf`). No kind of file with the strands was found.
- The only outfit of 15 people (`8C536DA0` for women, `E9AB3DE8` for men) lists a body, a shirt and shorts, but no head.
- Sets and materials of `pedgarmentpresets_v2.#mt` list values with a name, a layer and a slot. `F4F6BFCC` is a
  pattern that repeats over the slot, on the second texture coordinates; how it is laid and coloured is in
  `openrage-app/src/gta6/patterns.rs`. 1,084 of the 13,070 sets have one, 909 of them from a material. `B3DDEC4E` seems
  to be its strength (0.6 to 1, or 0).

### Bit sets in the metadata

A member of flags with more bits than its unit holds (kinds `63`, `64`, `65`: units of 1, 2 and 4 bytes) has the number of
bits where other members have an index. It is as large as the units these bits take.

### Sorted maps in the metadata

A sorted map (kind `71`) has no structure for its pairs. The value starts where its alignment allows, right after the
key: a pair of two hashes takes 8 bytes, one of a hash and 256 flags 36.

## How the world is put together

Checked on 74 map files and 3 type files (225 archetypes), not on all.

1. A map file (`.#map`, `CMapData`) lists entities. An entity has
   `archetypeName`, the same name as a 64-bit hash (field `0xC8A7B90A`,
   `hash64` of the name), `position`, `rotation`, `scaleXY`/`scaleZ`,
   `lodDist`, `lodLevel`, `parentIndex` and `numChildren`.
2. The archetype is in a type file (`.#typ`, `CMapTypes`, store 74), usually in
   `<area>_metadata.rpf` beside the models' `<area>.rpf`. It has `name`,
   `name64` (`hash64` of the name), `lodDist`, `hdTextureDist`, the bounds
   and `assetType`.
3. The model file follows from `assetType`:

   | `assetType` | File | Checked |
   | --- | --- | --- |
   | `ASSET_TYPE_DRAWABLE` | `<assetName>.#dr` | 41 of 41 found |
   | `ASSET_TYPE_FRAGMENT` | `<assetName>.#ft` | 84 of 84 found |
   | `ASSET_TYPE_DRAWABLEDICTIONARY` | the dictionary whose 64-bit name is field `0x4101BA4D` (an unnamed `.#dd`/`.#bdd` entry); `name64` picks the model in it | 86 of 100 found |

   No archetype has a texture dictionary field.
4. The textures come from the model alone: each shader parameter holds a
   64-bit texture key, resolved as under *How a model gets its textures*
   (alias tables, then the pools by the shard rule). Terrain models take
   their cell's textures by name instead (*Map tiles*).
5. Levels of detail are entities too: `parentIndex` is −1 for 536 of the
   934 entities here and an index for the rest, `lodLevel` is 0 for 397.
   As in earlier RAGE games this reads as: the index points at the parent
   entity in the parent map file (`parent64`), and the parent is drawn while
   the viewer is too far for its children. That reading was not checked in
   the code.

So to draw a place OpenRAGE needs: the map files whose `streamingExtents`
hold the viewer, their parents, the type files for the archetype names, the
model files, and the pools.

## What a map file places (counted on the files)

Counted over all 166,072 map files:

- A map file has two lists that place things: `entities`, objects one by
  one (1.7 million), and `instancedData/PropInstanceList`, lists of
  instances (716,157 lists with 26.6 million places: rocks, trees, props).
  Only 24,263 files have objects; 98,833 have lists. `GrassInstanceList`
  (57,651 files) was not read.
- A list of instances is an entity like an object (the same fields, in a
  structure of 368 bytes) with an array of instances after them. An
  instance is 64 bytes: three rows of four floats, then a float, a 32-bit
  tint, a float and four small values. Each row is one axis of the model
  and, last, one coordinate of its place. Checked on a list of 29: every
  instance equals the matrix of one of the 29 objects the list stands for,
  to six decimal places. This is the record of 64 bytes the draw handler
  keeps per instance (see below).
- `parentIndex` counts through the objects and then the lists of the file
  it points into. Read this way the parents are found (of 1.3 million from
  level 0 all but 36, each in a list or object of level 1; of 272,000 from
  level 1 all but 3,721); counting objects only, 1.07 million point
  nowhere.
- The byte after `lodLevel` (`0x84799847`) says in which file: an index into
  the file's list of files (`0x75D16ADF`), or -1 for the file itself (63
  entities, levels 3 and 4).
- Levels: 0 (close, has a parent) and 5 (close, has none); above them 1, 2,
  3, 4 and 6, each the parent of the one before (0 to 1, 1 to 2, 2 to 3, 3
  to 4, 4 to 6). Lists of instances have levels 0, 1, 2 and 5.
- `childLodDist` is above 0 for every object that has children and 0 for
  every list. So the children of a list are each seen as far as they say
  themselves, as the attach function has it.
- `lodDist` is 0 or less for 93 % of the close objects: they take it from
  their kind. The `.#typ` files give 289,458 kinds; all but 2 have a model
  of their own name. 2,590 placed objects have no kind in any of them.
- Models in dictionaries: the dictionaries are in the map's folders and in
  the packs (`pack/<name>/...`); 4,464 models of the map are only in the
  latter.

## Which map files are loaded

- A map file (`CMapData`, `.#map`, store 73) has two boxes. `entitiesExtents`
  is the box around what it places. `streamingExtents` is that grown by how
  far each thing is drawn: of 74 files read, 65 list entities with a
  `lodDist`, and in 47 of them its low corner is the lowest
  `position − lodDist` to within a metre, in 14 more within 15 m. So a file
  is wanted while the viewer
  is about inside its `streamingExtents`; the engine tests a sphere around
  the box, see below.
- The engine does not open a map file to learn its place. When a pack is
  mounted (`0x143e5ba20`), it reads keyed sections of the pack's metadata.
  One (key `0xf07b5f1820ea0b48`, record parser `0x1423d14c0`) has a record
  per map file: five 64-bit name hashes, a 32-bit value, two flags and twelve
  floats, which are two boxes. `0x143e5cb50` finds the file's slot by its
  name hash and gives both boxes to the store's box streamer (`0x1454832e0`;
  the streamer is the store's member at `0xc8`). Another section (key
  `0x44c9f77ad4685466`, `0x1423dde00`) has a record of 160 bytes per interior:
  name hashes, a rotation, a position and a box (`0x14124d730`). The field
  keys are 64-bit hashes whose names were not found, and the sections were
  not found in the files as plain bytes.
- Which box is which: when a map file itself has been loaded, the same two
  boxes are taken from it (`0x1423cb350`), the first from its offset `0xb0`
  and the second from `0x90`. `streamingExtents` comes before
  `entitiesExtents` in the file's fields, so the first box is
  `entitiesExtents` and the second `streamingExtents` (taking the field
  order for the order in memory).
- The streamer keeps the box of each slot and, for a quick first test, a
  sphere: centre x, y, z and the squared radius in four arrays (at `0x50`,
  `0x60`, `0x70`, `0x80`). By a flag of the streamer (at `0x24`) the sphere
  is around the first box (centre its middle, radius half its diagonal) or
  around the second (centre its middle, radius its smallest half side), in
  both cases plus a distance of the slot's class (seven classes; a scale
  times a distance, at `0x11c` and `0x138`). In the second case a box
  thinner than 2 m gets radius −1 and is never chosen.
- What is wanted is asked with searches: records of 96 bytes in the
  streamer (list at `0xf8`, count at `0x100`), each with a kind, a set of
  classes and its shape. Each step (`0x1423d4a50`) the new list starts with
  the slots that are always wanted (list at `0xf0`), then every active
  search adds its slots (`0x1423d4e60`; more than one search run as parallel
  jobs):
  - kind 0, a box (`0x141099dd0`): first the slots whose sphere touches the
    box, eight at a time, then for each of those the slot's own box is
    fetched and must overlap the search box (`slot.min <= search.max` and
    `search.min <= slot.max` on x, y and z). Slots of a class the search
    does not name, or in a state that excludes them, are skipped.
  - kind 2, a segment between two points (`0x1423d41d0`, the test in
    `0x142987e60`): a slot is wanted when the distance from its centre to the
    nearest point of the segment is at most its radius.
  - kind 1, two points given to `0x1423d4650`; not read further.
  So for a viewer standing still a map file is wanted when its box, grown
  by its class's distance, holds the viewer's search box.
- Then (`0x1423d5370`) bit 0 of each slot's 16-bit state is cleared for the
  old list and set for the new, and every wanted slot that is not loaded is
  requested (`0x144da21d0`). `0x145254e50` answers a different question:
  whether a given box lies inside one of the active searches.
- Asking for a map file asks for more (`0x1423d70d0`, recursive): its parent
  (`parent64`), every file in its `parents64` list, and three further linked
  map files. A slot is a 22-bit index, `0x3fffff` is none.
- 164,108 of the 166,072 map files have no name in the archives, and their
  `name` field inside is a hash too (1 of the 74 had a readable one).

## How level-of-detail entities are linked

Read from the code; the field names are matched to the offsets by what the
code does with them, not by a name table.

- A loaded map file gets a contents object (built by `0x1407b60f0`) with a
  pointer to the map data and the array of its entities. The entities are
  made by `0x1423d1c50`, which goes over three arrays of the map data:
  pointers to definitions (at `0xd0`, count `0xd8`), definitions of 0x170
  bytes (at `0x148`) and records of 0x1a0 bytes (at `0x158`).
- From a definition an entity takes (`0x14526fd50`, `0x145290580`):

  | Definition | Entity | Taken to be |
  | --- | --- | --- |
  | float at `0x60`; if not above 0, the archetype's (`0x3c`) | u16 at `0x88` | `lodDist` |
  | float at `0x64`; above 0 also sets flag `0x10` at `0x95` | u16 at `0x8a` | `childLodDist` |
  | u16 at `0x68` | `0x8c` | `numChildren` |
  | byte at `0x7e` | low four bits of `0x96` | `lodLevel` |

  So distances are whole metres once in an entity.
- Parents are linked after that (`0x1423d1a90`, loop `0x1423d0c70`), only for
  map files with flag 8. For each definition the signed 16-bit index at
  `0x5c` (`parentIndex`) is read; −1 means no parent. Where the parent is
  looked up is chosen by `0x1453b9530` from the signed byte at `0x7f`:
  0 or more is an index into the list of map files this one is linked to;
  −1 with flag 8 at the definition's `0x48` is the parent map file; −1
  without it is the same file. The parent is that file's entity number
  `parentIndex`.
- Attaching (`0x140264080`): the child's pointer at `0x80` is set to the
  parent. If the parent has a `childLodDist`, the child's distance becomes
  that value; if not, the child keeps its own and the parent's `0x8a` is
  raised to the largest distance among its children. The parent counts
  attached children at `0x8e`. An entity of level 0 without a parent is
  given level 5.
- Each frame `0x144e69da0` goes over the list of visible entities and calls
  `0x144e69e70`, which acts only when all of a parent's children are attached
  (`0x8e` equals `0x8c`), marks the child in a bit set of the parent (at
  `0x130`) and writes an alpha value at `0x90`: a parent and its children
  are cross-faded, and a parent stays until every child is there.

### Which entities are drawn, and how they fade

- Each frame a scan fills a list of visible entities (entries of 32 bytes:
  entity, distance, alpha, flags). It runs as jobs over up to 320 entities
  each (`0x1406ed3b0`, job `0x1423e00f0`); the test is `0x144f2ea90` and the
  entry is written by `0x144f2e420`.
- The scan reads a packed word per entity, built by `0x140068c00`: the
  entity's distance (its `0x88`) in the low 16 bits, its kind in the next
  four, the low three bits of its level in the next three.
- The distance used (`0x144f2e350`): with `s` = a scale of the entity's kind
  times the scale of its level, `D = s * lodDist` when `s >= 1`, otherwise
  `D = s * (lodDist - r) + r` with a float `r` kept per entity (not
  identified).
- Each level has a fade distance (table at `0x148550ae4`; level 5 uses 5 m
  when `lodDist` is at most 20).
- An entity is dropped when it is farther than `D + fade` (plus a margin).
  Its alpha is 255 up to `D` and falls in a line to 0 at `D + fade`
  (`alpha = 0.0255 + (D + fade - clamp(dist, D, D + fade)) * 255 / fade`).
  Entries with alpha 0 are sorted out afterwards.
- The alpha an entity shows moves towards that value by 51 a frame, so a
  full fade takes five frames (`0x142628250`). The same function raises the
  parent's cross-fade byte (at `0x91`) to the largest alpha among its
  visible children in this frame.
- Parent and children (`0x144e69e70`): a parent whose children are all
  attached gets 255 minus that byte as its alpha, and alpha 0 is not drawn.
  A child that is drawn but whose model is not ready forces the parent to
  full alpha.

So no distance of the parent is compared to hide it: the parent goes
exactly as far as its children are shown, and the children are shown up to
the distance they got when attached, the parent's `childLodDist` if it has
one and their own `lodDist` otherwise. No other use of `childLodDist` was
identified (about 50 functions touch a word at that offset of some
structure; one was looked at). The values of the scale and fade tables are
filled at run time and were not read (20.0 looks like the default fade).

For openRAGE: draw an entity up to its `lodDist` (times a user scale), fade
it out over a fixed distance beyond that; give a parent the alpha 255 minus the largest alpha of its children,
and full alpha while a child's model is not loaded, the range of a child being the
parent's `childLodDist` when that is above 0 and the child's own `lodDist`
otherwise; resolve `parentIndex` in the same file, the parent file or a
linked file as above.

## How a visible entity reaches the renderer

Only the CPU side was followed, and not to its end.

- The program has passes named `visibility_buffer`, `visibilityms`,
  `visibilitydepth`, `meshlet_culling` and `InstanceCulling`, and buffers
  named "Entity batch culled meshlets": models are drawn as meshlets that
  are culled on the GPU into a visibility buffer, and shaded after that.
- About 14 functions (`0x1425f7910` to `0x142602b20`), one per pass, go over
  the list of visible entities, ask the entity's draw handler (the object at
  the entity's `0x28`, virtual call at `0x60`), skip alpha of 4 or less and
  add a record of 32 bytes to the pass's list: entity, draw handler, flags,
  distance and the handler's answer. `0x14547be70` sorts that list into 28
  buckets.
- `0x145c3bf70` makes eight entity batches on the GPU, each with a buffer of
  262,144 32-bit entries for the meshlets that pass culling and a counter.
- Textures of a shader: `0x140325270` (from `0x1451e4180`) fills one 8-byte
  slot per texture parameter with a texture pointer or a pool record with
  the top bit set; it asks the lookup of the section below through a
  function pointer (`0x1468929b0`) and falls back to the pools.

- The draw handler (one vtable is `0x14646d060`): the call at `0x60` ends
  in `0x14008fe30`, which chooses the model's levels of detail and answers
  with a mask of levels, a fade value and a "fading" bit. Other slots count
  and build the handler's draw items (`0x1400699b0`).
- Draw items are built in jobs of 30 handlers (`0x1425d8030`); the writer is
  `0x1435a3b80`. For a model it writes a block of 140 bytes (bounds, the
  range of geometries per level, the distances of the levels, the first
  instance) and 12 bytes per geometry: the index of its meshlets in one big
  meshlet buffer, flags with the number of groups of 64 meshlets, and the
  meshlet count. The geometry's shader is found through the model's table
  of 16-bit shader indices into the drawable's shader group.
- `0x144e4af00` fills a block of 92 bytes per draw with indices of buffers
  and meshlet offsets and sorts items by kind of draw; `0x1425d8590`
  uploads one 32-bit word per 64 meshlets and starts the culling, as does
  `0x1403dea00` for instances in groups of 64 (taken to be compute
  dispatches).
- A material record exists (`0x144f966a0`, last step of `0x140325270`): a
  copy of the shader's constants and one 32-bit number per texture, the
  texture's index in a global table (its address minus a base, divided by
  32), in the order the effect gives. A texture that is missing is replaced
  by the effect's default. So the GPU reaches textures by index, not by a
  binding per draw.

- The GPU calls for an opaque model (each read from code; see below for
  what is known of their order):
  1. `InstanceCulling`, a compute dispatch (`0x1425d8590`; the context's
     slot `0x160` ends in the command list's `Dispatch`).
  2. `meshlet_culling`, a compute dispatch over groups of 64 meshlets
     (`0x1403deb80`).
  3. `visibility_buffer` (`0x142495400`): a compute step, then the meshlets
     that are left are drawn with mesh shaders through an indirect call
     (`ExecuteIndirect` with a `DispatchMesh` signature, `0x1475e75f8`; the
     call is the command list's slot `0x1e8`). `DispatchMesh` is never
     called directly.
  4. `deferred_to_gbuffer_fill` (`0x14355c280`): a compute dispatch over the
     screen in tiles of 8 x 8 that writes four targets, the step that turns
     the visibility buffer into material values.
  A draw item can also be drawn the plain way with indexed draws
  (`0x14248d500`).
- Transforms: the handler of an ordinary world model keeps an array of
  records of 64 bytes, one per instance (count at `0x228`, this frame's at
  `0x298`, last frame's at `0x2a0`); `0x144f13a50` writes one each frame
  with the packer `0x144f14830`: three rows of four floats with the
  position in the fourth (48 bytes), then the inverse scale and a few small
  values. The position is the entity's own floats plus two 16-bit numbers
  times 32 for x and y, with no camera in it. Other handler classes keep two
  4 x 4 matrices instead (at `0x40` and `0x80`, this frame's and the last),
  copied from the entity's matrix at its `0x40`.
- Nothing is copied to the GPU after that: the records lie in graphics
  memory that is one Direct3D resource (base `0x1475df140`), and what is
  handed on is the record's offset from that base (`0x144da8e10`).
- A shader's material records are bound per draw as offsets into the same
  memory (`0x144da8bd0`), the last of them the record with the texture
  indices.
- `visibilityms`, `visibilitydepth` and their alpha-clip forms are names of
  groups of shader techniques (registered in `0x14374f390` with `_draw`
  added); who uses them was not found.
- Inside one batch (`0x14047e1b0`) the order is: meshlet culling, the items,
  instance culling, a second meshlet culling. The culling is registered for
  render phases `0x56` to `0x59`, the fill of the G-buffer for phase `0x4a`.

Not found: how the culling shaders reach an item's instance records, how a
sample of the visibility buffer leads to its material when the G-buffer is
filled, and the order of culling, drawing and filling within a frame (no
common caller).

## Where texture keys are resolved at run time

- `0x143e42300` takes a 64-bit key: a cache first (`0x1498d26c8`), then the
  alias tables (`0x143bdcf50`), the cache again with the new key, then the
  pools (`0x144f66960`). If nothing has the key it tries the fixed key
  `0xf98c39ca2f0cd62a`, a default texture. The terrain path described above
  has no such default.
- It is called for every key of a tree of sorted 64-bit keys
  (`0x144dabf60`, nodes of 48 bytes with up to four keys), as the first
  state of a state machine of the streaming side (`0x144dab690`). So keys
  are resolved once when things are streamed in, not for each draw.
- At bind time `0x144ec7e70` looks a key up in the current tree and returns
  the pool entry if it is loaded; `0x144ec7c90` falls back to dictionaries
  keyed by 32-bit hashes. A shader's slot then holds a pointer, or a record
  pointer with the top bit set (`0x144ee12a0`).

Not found: who builds the key tree from a model's shaders, and the path from
a visible entity to the call that hands its geometry to the GPU.
`0x140f435f0` only opens a loose resource file and reads its header.

## The terrain's virtual texture

Not a file. `terrain_virtual_texture` and `terrain_indirection_texture` are
two shaders loaded at start (`0x1432860d0`, `0x145d43620`), and the engine
makes their render targets itself: one of 240 × 135 and three of
1,320 × 1,320 (`0x143286430`; which number is the width and which the format
is read from the call, not checked further). The terrain's textures on disk
are the ones under *Map tiles*.

## Vehicles

Read from the files and checked on pictures of the finest models of all 327
vehicles.

- A vehicle has three models: `<name>.#ft` (coarse, with simple wheels),
  `<name>_mid.#ft` and `<name>_hi.#ft` (without wheels). Rims and tyres are in
  `vehicles_wheels.rpf`, their axle along X, rims with a radius of 0.5; they
  belong on the bones `wheel_lf`, `wheel_rr`, `wheel_lm1`, `wheel_lr_inr`, …
- Paint and plastic share a shader (`4AA38282`, `476AC73A`) and name a base
  colour that is in no pool (`5d7a3a87cc19967d`), a flat grey
  (`52962118499c09c2`) or a flat normal map (`791610a0630895eb`,
  `ad54f974b44dd962`). None is a colour; only the wood of `fortune` and
  `journey` is. The picture of the parameter `CC155F4B` tells them
  apart: `eec71c7e36e5f055` for paint, another for the rest. Glass is the
  shader `FA9CC069`, lights `389206D1`, rims `C5CDBDD2`. `BD71BDBF` lies where
  the wipers clear the glass. `FC34F08B`, without any picture, is a closed
  body that fills loading beds and the inside of boats; it is not to be seen.
- The alpha of a vertex's shading is the number of the part it belongs to,
  the same for all vehicles: 0 the body, 1 the bonnet, 4 the roof, 6 and 7
  wheel arches and underside, 35 the wheels, 59 to 64 wings and doors, 124 the
  trim, 255 glass and lights. It is no opacity.
- Aircraft, trailers, fire engines and armour have no part whose material is
  paint, although the game paints them. OpenRAGE then paints the parts that
  are painted on other vehicles; that is a guess from the part numbers.
- Body colours are in the vehicle's own file in `vehicle_metadata.rpf`, in
  presets of the type `FC1C7000`: `colours` lists up to 400 of them, each as
  often as it is likely. A preset without any names another in `7E8839F4`. Its
  tags (`78BFFE24`) say what it is for: `7058DFE1` for the road, `Clean`,
  `USED`, `POLICE`. A colour is linear, with red in the lowest byte. Only
  `bus2_frag` has none.
- A livery is a set of stickers laid over the paint. A preset has slots
  (`3AACE08D`) with mods to choose from (`6442E507`, with their odds); a mod
  (`0CAEF606`) lists features, and those that are stickers (`86CDF3DF`) name a
  design (`ED9CF5DF`: picture, three colours, layer) and a layout. They are in
  the vehicle's own file or in the large one that all share, the layouts in
  `data.rpf/data/sticker_layout_presets.#mt`. 279 of the 327 vehicles have a
  preset with stickers.
- A layout names the UV set, an offset, a turn in degrees, a scale and the
  panels the sticker is on. Its place in the picture is `(uv − 0.5 + offset)`,
  turned, `· scale + 0.5`. UV set 3 is the vertex slot 30, set 2 the slot 29;
  the number of the panel is the alpha of the second vertex colour (slot 25).
  Checked on 379 stickers of six vehicles: 375 lie on their panels.
- The picture of a design in an sRGB format is shown as it is. In any other
  its red, green and blue say how much there is of the design's three colours
  (linear, red in the lowest byte); a colour of 0 is none, and with none of
  them nothing is seen: such pictures are for wear and dirt.
- What a preset fixes to the vehicle (`FC1C7000`, slots as for the stickers) names a model and a bone. The slot
  `D418625E` lists the vehicle's own model and mounts of all that could be fixed, `*_overlay` models are grades of
  wear. Headlight cases, roofs, turrets and aerials are ordinary slots, most filled at 100 %.
- Some tuning patterns (`44CC9D8C`, camouflage and the like) are laid over the
  whole vehicle instead. Only four vehicles use them in a preset (`airgator`,
  `chino`, `dorado`, `woodland`), and OpenRAGE does not draw them. Rims and
  tyres are rolled from lists that are not read either.

## Not looked at

Who adds the searches (the
viewer's place), the last steps of drawing and of the level-of-detail choice (see
above), the names of the last 144 entries of `minimap.rpf`, what the 16 bytes of an `ETPF` record say
beyond what `rage_formats::ttpf` reads, and the names of the textures of
people, vehicles and the UI.

The decompilations are from Ghidra: first on single functions of a project
imported without analysis (a script of our own, then REA's command line with
`REA_GHIDRA_PROJECT_PATH`), later on a full analysis made through REA
(`rea decompile` with 24 GB for Ghidra and `REA_GHIDRA_CHECKPOINT_DIR`; the
analysis took about 50 minutes and is reused from the checkpoint, about 30 s
a query). With REA's default of 2 GB the import fails on this 120 MB file.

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
- The streamer keeps a sphere per slot, not the box: centre x, y, z and the
  squared radius in four arrays (at `0x50`, `0x60`, `0x70`, `0x80`). The
  centre is the middle of the box. The radius is, by a flag of the streamer,
  half the box's diagonal or its smallest half side, plus a distance of the
  slot's class (seven classes; a scale times a distance, at `0x11c` and
  `0x138`). A box thinner than 2 m in the second mode gets radius −1 and is
  never chosen.
- Choosing (`0x1423d41d0`, the test itself in `0x142987e60`, eight slots at
  a time): a slot is wanted when the distance from its centre to the segment
  between two given points is at most its radius. The nearest point of the
  segment is taken (the projection, held between its ends). With both points
  the same this is: the viewer is inside the sphere.
- Each step (`0x1423d5370`): the list of wanted slots is kept as the old
  list, the new one is built, bit 0 of each slot's 16-bit state is cleared
  for the old and set for the new. Then every wanted slot that is not loaded
  is requested (`0x144da21d0`). `0x145254e50` answers the opposite question:
  whether a box lies inside one of up to 65,535 active search boxes.
- Asking for a map file asks for more (`0x1423d70d0`, recursive): its parent
  (`parent64`), every file in its `parents64` list, and three further linked
  map files. A slot is a 22-bit index, `0x3fffff` is none.
- 164,108 of the 166,072 map files have no name in the archives, and their
  `name` field inside is a hash too (1 of the 74 had a readable one).

## The terrain's virtual texture

Not a file. `terrain_virtual_texture` and `terrain_indirection_texture` are
two shaders loaded at start (`0x1432860d0`, `0x145d43620`), and the engine
makes their render targets itself: one of 240 × 135 and three of
1,320 × 1,320 (`0x143286430`; which number is the width and which the format
is read from the call, not checked further). The terrain's textures on disk
are the ones under *Map tiles*.

## Not looked at

Which of a record's two boxes is which, who gives the two points of the
segment, the code that draws a model, the names of the last 144 entries of `minimap.rpf`, what the 16 bytes of an `ETPF` record say
beyond what `rage_formats::ttpf` reads, and the names of the textures of
people, vehicles and the UI.

The decompilations are from Ghidra on single functions of a project imported
without analysis: first with a script of our own, later through REA's
command line (`rea decompile`, Ghidra provider, `REA_GHIDRA_PROJECT_PATH`
set to that project), which takes about 13 s a function. REA's own import
did not get through this 120 MB file with 2 GB for Ghidra (first the start
limit of 330 s, then the memory). Cross-references are from a scan of the
code for relative addresses, not from an analysis.

# Scarlett content packs and level mount manifests

These are static observations of the `pack/` RPF9 archives and `common.rpf`
from the same Xbox Series build documented in
[rpf9-scarlett.md](rpf9-scarlett.md). Only archive headers and structural XML
schemas (setup, content, and changeset manifests) were inspected offline. No
game files, extracted assets, cipher tables, or keys are included here.

## Content-pack archive inventory

Alongside the twelve root archives in [rpf9-scarlett.md](rpf9-scarlett.md),
the build ships ten content-pack RPF9 archives under `pack/`. Every one uses
magic `0x52504639` and header transform selector `9`, matching the root
archive header layout.

| Archive | File bytes | +4 | +8 | Declared entries | Selector | Stored header SHA-256 |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `pack/core_bvh4/core_bvh4.rpf` | 8297921520 | 65024 | 52160 | 1286 | 9 | `62f1840279075062d58af72ebf729df904a1d9b9ab73dcd0aa89faa2e6225df3` |
| `pack/core_licenses/core_licenses_data.rpf` | 13536 | 816 | 768 | 4 | 9 | `48f9ed5ee1a8e8b82e437e96ad594cf31177796e621178da571b2f320bdcb6cf` |
| `pack/core_restofworld/core_restofworld.rpf` | 1295760752 | 2720 | 2368 | 39 | 9 | `ccf0831eb43a8186f15bfa870c51c0a068addd851f13cff4be120cc8df8a2661` |
| `pack/core_restofworld001/core_restofworld001.rpf` | 791984 | 944 | 880 | 6 | 9 | `4bcb6c7578b24749da30f470fc0bd4453d78da62ac2fc5142f94e7e4f837406a` |
| `pack/shared_minigame000/shared_minigame000.rpf` | 810581008 | 4016 | 3392 | 68 | 9 | `50f21285f01f2f2bc2a9aa071d6b1350c2d585f20a534ef5a0b4b92b3fe1cab1` |
| `pack/shared_minigame000_bvh4/shared_minigame000_bvh4.rpf` | 61987040 | 1264 | 1136 | 13 | 9 | `56d72da651f271a33c2dc8d8dc4f94a9d45805492cb9c28b0f22df9954401f1d` |
| `pack/story000/story000.rpf` | 20022508672 | 41248 | 33616 | 763 | 9 | `54f46f42bbd74f9a03feae75c5396e576e9e730b92fe3212b5fe9f884c5ce800` |
| `pack/story000/story000_script.rpf` | 78023728 | 688 | 640 | 4 | 9 | `133b78e8887b9c0ebd6ea8290092de6036c041348626c053c0c2e5303eafc580` |
| `pack/story000_bvh4/story000_bvh4.rpf` | 5632 | 832 | 784 | 4 | 9 | `920e6b8310f51e9e723ff578b71ca07d33857b7b8801818f2790d6d49f1ba564` |
| `pack/story000_restofworld/story000_restofworld.rpf` | 198354992 | 2624 | 2272 | 39 | 9 | `693a5828ad394533d099a04cab350503ed3c67ee8ba442173ceba2bd43982cb6` |

## Three-tier mount manifest hierarchy

Every content pack (except `story000_script.rpf`, which holds script bundles
only) and `common.rpf` itself uses a GTA V–style three-tier XML mount
hierarchy, stored as zlib-compressed UTF-8 XML:

1. **`setup2.xml` (`<SSetupData>`)** — stored at the tail of each pack archive.
   Declares `<deviceName>`, `<datFile>content.xml</datFile>`, `<nameHash>`,
   `<contentChangeSetGroups>`, `<type>EXTRACONTENT_LEVEL_PACK</type>`,
   `<order>`, `<minorOrder>`, and `<platformDataUnderRoot>`.
2. **`content.xml` (`<CDataFileMgr__ContentDef>`)** — lists inline
   `<contentSets>`, `<includedSets>` (legacy-style includes), and
   `<includedChangesets>` with `<loadPath>` entries referencing
   `$(root)/changesets/ccs_<pack>_<name>.meta` (or `$(root)/include/*.meta`).
3. **`changesets/*.meta` (`<CDataFileMgr__ContentChangeSetDef>`)** — each
   changeset carries an `<id>`, `<flags>` (`Default`, `MapChange`, `Legacy`),
   and `<fileList>` of `<Item>` entries with `<filename>`, `<fileType>`,
   `<flags>` (`Persistent`, `Locked`), and `<contents>` (`CONTENTS_DEFAULT`,
   `CONTENTS_MAP`).

Observed mount path prefixes / macros inside changesets:

| Prefix / macro | Observed usage |
| --- | --- |
| `$(root)/` | Relative to the pack's own mount root (e.g. `$(root)/changesets/ccs_*.meta`) |
| `$(target)/` | Platform-specific nested archives and TTDB references inside the pack |
| `$(common)/` | Shared data and Bink movie paths |
| `common:/` | Base `common.rpf` virtual mount |
| `platform:/` | Base platform virtual mount (`levels.rpf`, `navmeshes.rpf`, `textures.rpf`, `anim.rpf`, `data.rpf`) |

### Observed `<SSetupData>` inventory

| Archive | `deviceName` | Observed `contentChangeSetGroups` |
| --- | --- | --- |
| `common.rpf` | `core` | `GROUP_DEFAULT`, `GROUP_EARLY`, `INIT_LEVEL_WITH_MAP_UNLOADED_PRE`, `INIT_LEVEL_WITH_MAP_UNLOADED`, `INIT_SESSION`, `GROUP_SCRIPT_BASIC`, `GROUP_GAMEMODE_BASIC`, `GROUP_GAMEMODE_STORY000` |
| `pack/core_bvh4/core_bvh4.rpf` | `bvhpack` | `GROUP_BVH_RPFS` |
| `pack/core_licenses/core_licenses_data.rpf` | `core_licenses` | `GROUP_DEFAULT` |
| `pack/core_restofworld/core_restofworld.rpf` | `core_restofworld` | `GROUP_EARLY`, `GROUP_AUDIO`, `GROUP_DEFAULT`, `GROUP_TTDB` |
| `pack/core_restofworld001/core_restofworld001.rpf` | `core_restofworld001` | `GROUP_DEFAULT` |
| `pack/shared_minigame000/shared_minigame000.rpf` | `minigame000` | `GROUP_EARLY`, `GROUP_AUDIO`, `GROUP_DEFAULT` |
| `pack/shared_minigame000_bvh4/shared_minigame000_bvh4.rpf` | `minigame000_bvh` | `GROUP_DEFAULT` |
| `pack/story000/story000.rpf` | `story000` | `GROUP_AUDIO`, `GROUP_DEFAULT`, `GROUP_GAMEMODE_STORY000` |
| `pack/story000_bvh4/story000_bvh4.rpf` | `story000_bvh` | `GROUP_DEFAULT` |
| `pack/story000_restofworld/story000_restofworld.rpf` | `story000_restofworld` | `GROUP_AUDIO`, `GROUP_DEFAULT` |

## Platform-conditional changesets (`core_bvh4.rpf`)

`core_bvh4.rpf`'s `<CDataFileMgr__ContentDef>` selects BVH changesets using
`platform` and `subplatform` attributes on `<Item>` elements inside
`<includedChangesets>`:

- `platform="ps5" subplatform="original"` -> `$(root)/include/ps5_corebvh_rpfs.meta`
- `platform="ps5" subplatform="trinity"` -> `$(root)/include/ps5_bvh8_rpfs.meta`
- `platform="xbsx"` -> `$(root)/include/xbsx_corebvh_rpfs.meta`

Each of the three included changesets declares `<id>corebvhpack_rpfs</id>` with
1,276 `RPF_FILE` entries pointing to nested `*_bvh.rpf` archives.

## Map and level pack layout

### Base level (`common.rpf`)

`common.rpf` contains the master level `<CDataFileMgr__ContentDef>` (whose
`<includedSets>` mount the world sub-manifests):

| Changeset `<id>` | Entries | Typical nested targets |
| --- | ---: | --- |
| `common:/data/levels/americas/area.meta` | 265 | `platform:/levels/americas/map/environment/.../*_{merged,metadata,occl,occl_metadata}.rpf` |
| `common:/data/levels/americas/terrain_island_01.meta` | 912 | `platform:/levels/americas/map/terrain/<quad>/<quad>{,_LOD,_metadata}.rpf` |
| `common:/data/levels/americas/props.meta` | 743 | `platform:/levels/americas/props/.../*.ityp` (`PERMANENT_ITYP_FILE`), `.rpf`, `*_metadata.rpf` |
| `common:/data/levels/americas/interiors.meta` | 182 | `platform:/levels/americas/interiors/unique/*_{interiors,interiors_metadata}.rpf` |
| `common:/data/levels/americas/ip.meta` | 114 | `platform:/levels/americas/map/terrain/<quad>/*_instance_placement.rpf` |
| `common:/data/levels/americas/navmesh.meta` | 28 | `platform:/levels/americas/navmeshes/navmeshes{0..27}.rpf` |
| `common:/data/levels/americas/water/content_water.meta` | 7 | `GRIDSTREAMER_INFO_FILE` metas + waterfog/shorewave/heightmap RPFs |

### Self-contained map pack (`shared_minigame000`)

`shared_minigame000.rpf` + `shared_minigame000_bvh4.rpf` demonstrate the
minimal structure of a self-contained add-on map pack:

- **Terrain & environment (`MapChange`, `CONTENTS_MAP`, `RPF_FILE`)**:
  paired geometry/collision RPFs (`s05_w18.rpf`, `tr_frt_merged.rpf`),
  placement/archetype metadata RPFs (`*_metadata.rpf`), occlusion RPFs
  (`*_occl.rpf`, `*_occl_metadata.rpf`), instanced prop/grass placement RPFs
  (`*_instance_placement.rpf`), and merged terrain image RPFs
  (`*_terrain_images_merged.rpf`).
- **Props (`MapChange`, `CONTENTS_DEFAULT`, `RPF_FILE`)**: paired `*.rpf` +
  `*_metadata.rpf`.
- **Tiled texture stores (`TILED_TEXTURE_FILE` / `TILED_TEXTURE_DUPE_FILE`)**:
  `$(target)/ttdb/maps/ttdb_maps` and `$(target)/ttdb/terrain/ttdb_terrain_image_based`,
  mapping to the sibling `pack/shared_minigame000/data/ttdb/**/*.ttpf` files on
  disk.
- **Companion GPU BVH4 pack (`shared_minigame000_bvh4.rpf`)**: mirrors the
  environment, prop, and terrain groups as `*_bvh.rpf` (`MapChange`,
  `CONTENTS_MAP` / `CONTENTS_DEFAULT`).

## Relevance to candidate name resolution

As noted in [rpf9-name-hashes.md](rpf9-name-hashes.md), RPF9 entry tables
store typed hashes rather than strings. Scanning the `<filename>` and
`<loadPath>` entries of `common.rpf` and `pack/*/*.rpf` mount manifests yields
exact relative paths for:

- Nested map, terrain, interior, prop, occlusion, instance-placement, navmesh,
  and BVH `.rpf` archives.
- Permanent archetype files (`.ityp` -> `#typ` / `ztyp`).
- Pack-local `changesets/ccs_*.meta`, `content.xml`, and `setup2.xml` entries.

## Remaining questions

- Pack discovery: `game_scarlett_master.exe` references
  `common:/data/levels/%s/dlclist.xml` and `setup2.xml`, but no `dlclist.xml`
  entry was recovered from `common.rpf`'s zlib XML streams. Whether pack
  registration comes from `appdata0.rpf`, an encrypted/binary manifest, or GDK
  package chunk enumeration remains open.
- `common.rpf` also stores a coarse 144 × 164 (128 m cell) `PAMH` fallback
  heightmap covering `(-13312, -9728, -302)` to `(5120, 11264, 404)` m (48,588
  bytes: 44-byte header, 164 × 8-byte full-width row descriptors, and two
  23,616-byte `u8` max/min height planes), distinct from the 64 × 64 `#hdat`
  tiles handled by `rage-formats`.

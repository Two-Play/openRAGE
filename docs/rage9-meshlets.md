# RAGE 9 (Scarlett) Drawable Meshlet Descriptors & In-Place RPF9 Patching

Clean-room technical notes verified empirically against retail Scarlett builds (`1.0.2.1`) and confirmed via round-trip encoding and live GPU rendering.

## 1. Meshlet Index Buffer (`0x1380` buffer descriptor)

A static RAGE 9 `#dr` geometry pairs a quantized vertex blob (`0x1601`, graphics page `0x6xxxxxxx`) with a meshlet index buffer (`0x1380`, graphics page `0x6xxxxxxx`).

### Header (12 bytes at `+0x00`)

| Offset | Type | Field |
|---|---|---|
| `+0x00` | `u16` | `meshlet_count` (`n`) |
| `+0x02` | `u16` | flags (`0x8000` on standard static drawables) |
| `+0x04` | `u32` | `triangle_count` (`t`) |
| `+0x08` | `u32` | `remap_count` (`r`) |

### Per-Meshlet Descriptor (`16` bytes each, starting at `+0x0C`)

| Offset | Bits / Type | Field |
|---|---|---|
| `+0x00` | `u16` bits `0..6` | `vertex_count - 1` (`1..128`) |
| `+0x00` | `u16` bits `7..13` | `triangle_count - 1` (`1..128`) |
| `+0x00` | `u16` bits `14..15` | flags (`0` on standard static meshlets) |
| `+0x02` | `f16` (IEEE 754 binary16) | Bounding sphere radius in model-space metres (includes quantization margin) |
| `+0x04` | `u16` | `remap_start` (index into `u16` remap table, wraps mod `65536` in ascending meshlet order) |
| `+0x06` | `u16` | `triangle_start` (index into `u32` triangle array, wraps mod `65536`) |
| `+0x08` | `u32` bits `0..11` | Quantized bounding-sphere centre `X` (12-bit unsigned, `1/16 m` = `0.0625 m` step, midpoint `2047.5`, range `[-128, +128) m`): `q = clamp(floor(cx * 16 + 2047.5), 0, 4095)` |
| `+0x08` | `u32` bits `12..23` | Quantized bounding-sphere centre `Y` (same `1/16 m` encoding, always in unpermuted model XYZ space regardless of vertex blob `+0x6C` flat-axis permutation) |
| `+0x08` | `u32` bits `24..31` | Normal-cone / culling bits (`0` disables cone culling) |
| `+0x0C` | `u32` bits `0..11` | Quantized bounding-sphere centre `Z` (same `1/16 m` encoding) |
| `+0x0C` | `u32` bits `12..31` | Normal-cone / culling bits (`0` disables cone culling) |

### Triangle & Remap Tables

- **`+0x0C + 16 * n`**: `t × u32` packed triangles:
  - bits `0..6`: `v0_local`
  - bits `7..13`: `v1_local`
  - bits `14..20`: `v2_local`
  - bits `21..31`: `meshlet_index`
  - Front-face winding is counter-clockwise (`dot(cross(p1 - p0, p2 - p0), n) > 0`) in right-handed Z-up model space.
- **`+0x0C + 16 * n + 4 * t`**: `r × u16` global vertex indices (`global_v = remap[remap_start[ml] + v_local]`).
- Buffer length is padded to 16-byte alignment (`dwords = len / 4` stored at buffer descriptor `+0x08`).

## 2. System-Page Geometry Dispatch Record

Each geometry in the system page (`0x5xxxxxxx`) references a companion 16-byte dispatch record alongside its `0x1380` buffer descriptor:

| Offset | Type | Field |
|---|---|---|
| `+0x00` | `u64` | System pointer (`0x5xxxxxxx`) to the `0x1380` buffer descriptor |
| `+0x08` | `u16` | `meshlet_count` (must match `0x1380` header `+0x00`) |
| `+0x0A` | `u16` | `triangle_count` (low 16 bits, must match `0x1380` header `+0x04`) |
| `+0x0C` | `u32` | `remap_count << 8` (must match `0x1380` header `+0x08`) |

When replacing geometry in an existing `#dr`, updating these three counts along with the buffer descriptor dword lengths (`+0x08` on both `0x1601` and `0x1380` descriptors) and the drawable/model/geometry AABBs (`+0x20` bounding sphere, `+0x30`/`+0x40` root AABB, and model/geometry AABB array) is sufficient for clean GPU mesh-shader rendering and frustum culling.

## 3. System-Page Vertex-Stream Offset Table (`VB_desc + 0x40`)

Each `0x1601` vertex buffer descriptor in the system page contains a `u64` system pointer at `+0x40` to a 36-entry `u32` byte-offset table mirroring the Structure-of-Arrays (SoA) stream layout inside the `0x1601` graphics blob:

- Slot `0` (positions) starts at `0x80` (immediately following the 128-byte `0x1601` header); all unused table entries also hold `0x80`.
- Active non-position streams (`normal` slot 2, `tangent` slot 11, `color0` slot 1, `color1` slot 12, `uv0` slot 3, `uv1` slot 4, `uv2` slot 14, etc.) store their exact byte offsets within the `0x1601` blob.
- **Important when changing vertex count:** The GPU vertex-fetch shader reads these system-page offsets rather than the `0x1601` header alone. If a tool changes `vertex_count` and only updates the 128-byte `0x1601` header in the graphics page without updating the corresponding entries in the `+0x40` system-page table, positions will render correctly while normals, tangents, vertex colors, and UVs will be fetched from the old vertex-count offsets (typically zero padding, yielding flat unlit geometry).

## 4. Coordinate Conventions & In-Place `phBound` Composite Patching

- **Pre-rotated root bounds:** For entities with a non-identity rotation in `ymap` `CEntityDef` (which stores the inverse/conjugate quaternion), the drawable root bounding sphere/AABB (`sys + 0x20..0x40`) is stored in pre-rotated space (`world - entity_pos`), whereas model/geometry AABBs and `0x1380` meshlet centers remain in unrotated VB space.
- **Zero-relocation `phBound` composite (`type 6` -> `type 5`) patching:** Single-stream outdoor collision tiles (`phBoundComposite` wrapping a `phBoundGeometry`/`phBoundBVH` child) store quantized `s16×3` vertices, `16 B` polygons, `u8` per-polygon material indices, and `16 B` preorder BVH nodes in contiguous arrays. Replacing those arrays within their existing element capacities and updating root/child/BVH bounding headers requires zero pointer relocations and loads cleanly alongside patched `#dr` visuals.

## 5. In-Place RPF9 Zlib Slot Patching

Retail Scarlett builds do not validate an external whole-archive hash over unencrypted zlib-compressed RPF9 members:

- Replacing any zlib stream in-place with a newly compressed stream whose compressed length is `<=` the original compressed slot length (zero-padded to the original slot boundary, preserving exact uncompressed chunk size and stream start offsets) loads and renders cleanly with an unmodified RPF9 header and encrypted TOC.
- Retail archives appear to be compressed with an optimal-parsing DEFLATE encoder; re-compressing modified system/graphics chunks with `libdeflate` level 12 consistently fits within original compressed slots where stock `zlib -9` can exceed them by ~2–4 %.


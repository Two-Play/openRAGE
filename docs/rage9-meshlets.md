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

## 3. In-Place RPF9 Zlib Slot Patching

Retail Scarlett builds do not validate an external whole-archive hash over unencrypted zlib-compressed RPF9 members:

- Replacing any zlib stream in-place with a newly compressed stream whose compressed length is `<=` the original compressed slot length (zero-padded to the original slot boundary, preserving exact uncompressed chunk size and stream start offsets) loads and renders cleanly with an unmodified RPF9 header and encrypted TOC.
- Retail archives appear to be compressed with an optimal-parsing DEFLATE encoder; re-compressing modified system/graphics chunks with `libdeflate` level 12 consistently fits within original compressed slots where stock `zlib -9` can exceed them by ~2–4 %.

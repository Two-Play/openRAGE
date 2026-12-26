//! The `<Skeleton>` of a drawable: its bones as the XML lists them, and the
//! tables the game keeps with them (parents, matrices and a lookup by tag).

use rage_resource::{Resource, ResourceError};
use roxmltree::Node;

use super::build::{Out, bad, name_hash, put_f32, put_u16, put_u32, put_u64};
use super::parse::{attr_number, child, children, float_attr, vector};

type Result<T> = std::result::Result<T, String>;

/// The skeleton's own bytes and the bytes of one bone.
const HEADER: usize = 0x70;
const BONE: usize = 0x50;
const MATRIX: usize = 0x40;

/// The flags of a bone by the name the XML gives them, from the lowest bit up.
const FLAGS: [&str; 18] = [
    "RotX",
    "RotY",
    "RotZ",
    "LimitRotation",
    "TransX",
    "TransY",
    "TransZ",
    "LimitTranslation",
    "ScaleX",
    "ScaleY",
    "ScaleZ",
    "LimitScale",
    "Unk0",
    "Unk1",
    "Unk2",
    "Unk3",
    "Unk4",
    "Unk5",
];

/// The fourth column of a bone's bind matrix when the XML has no `TransformUnk`.
const DEFAULT_COLUMN: [f32; 4] = [0.0, 4.0, -3.0, 0.0];

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bone {
    pub name: String,
    pub tag: u16,
    pub flags: u32,
    pub index: i16,
    /// The parent's place in the list, `-1` for a root.
    pub parent: i16,
    pub next_sibling: i16,
    pub last_sibling: i16,
    /// Quaternion `x, y, z, w`, relative to the parent.
    pub rotation: [f32; 4],
    pub position: [f32; 3],
    pub scale: [f32; 3],
    /// The fourth column of the bind matrix (`TransformUnk`).
    pub column: [f32; 4],
}

#[derive(Debug, Clone, PartialEq)]
pub struct Skeleton {
    pub unknown_24: u32,
    /// Three hashes (`Unknown_50`, `_54`, `_58`).
    pub hashes: [u32; 3],
    pub unknown_60: u16,
    pub parent_bone_tag: u16,
    pub bones: Vec<Bone>,
}

fn attributes(node: Option<Node>, names: [&str; 4], default: [f32; 4]) -> [f32; 4] {
    node.map_or(default, |n| names.map(|a| float_attr(n, a)))
}

fn text<'a>(node: Node<'a, '_>, name: &str) -> &'a str {
    child(node, name).and_then(|n| n.text()).unwrap_or("").trim()
}

/// The whole number of the element `name`, `None` without that element. A
/// number the game's field has no room for is refused.
fn number<T: TryFrom<i64>>(node: Node, name: &str) -> Result<Option<T>> {
    let Some(element) = child(node, name) else { return Ok(None) };
    let value: i64 = attr_number(element, "value")?;
    T::try_from(value).map(Some).map_err(|_| format!("<{name}> {value} is out of range"))
}

fn whole<T: TryFrom<i64> + Default>(node: Node, name: &str) -> Result<T> {
    number(node, name).map(Option::unwrap_or_default)
}

fn parse_flags(list: &str) -> Result<u32> {
    list.split(',').map(str::trim).filter(|f| !f.is_empty() && *f != "None").try_fold(0, |bits, flag| {
        let bit = FLAGS.iter().position(|f| *f == flag).ok_or_else(|| format!("{flag:?} is not a bone flag"))?;
        Ok(bits | 1 << bit)
    })
}

/// A bone and whether the XML gives its `NextSiblingIndex`.
fn parse_bone(item: Node) -> Result<(Bone, bool)> {
    let scale = child(item, "Scale").map_or([1.0; 3], |n| vector(Some(n)));
    let next_sibling = number(item, "NextSiblingIndex")?;
    let bone = Bone {
        name: text(item, "Name").to_string(),
        tag: whole(item, "Tag")?,
        flags: parse_flags(text(item, "Flags"))?,
        index: whole(item, "Index")?,
        parent: whole(item, "ParentIndex")?,
        next_sibling: next_sibling.unwrap_or(-1),
        last_sibling: whole(item, "LastSiblingIndex")?,
        rotation: attributes(child(item, "Rotation"), ["x", "y", "z", "w"], [0.0, 0.0, 0.0, 1.0]),
        position: vector(child(item, "Position")),
        scale,
        column: attributes(child(item, "TransformUnk"), ["x", "y", "z", "w"], DEFAULT_COLUMN),
    };
    Ok((bone, next_sibling.is_some()))
}

/// The next bone with the same parent, `-1` after the last one: what the
/// game's skeletons hold.
fn next_sibling(bones: &[Bone], i: usize) -> i16 {
    let after = bones.iter().enumerate().skip(i + 1).find(|(_, b)| b.parent == bones[i].parent);
    after.and_then(|(k, _)| i16::try_from(k).ok()).unwrap_or(-1)
}

/// Refuses a bone whose links lead nowhere.
fn check_links(bones: &[Bone]) -> Result<()> {
    let count = bones.len() as i64;
    for (i, b) in bones.iter().enumerate() {
        // A parent comes before its children, which also rules out loops.
        if i64::from(b.parent) >= i as i64 {
            return Err(format!("bone {i} of the skeleton comes before its parent"));
        }
        let outside = |v: i16| v < -1 || i64::from(v) > count;
        if outside(b.parent) || outside(b.next_sibling) || outside(b.last_sibling) {
            return Err(format!("bone {i} of the skeleton points to a bone that is not there"));
        }
    }
    Ok(())
}

/// Reads a `<Skeleton>` element; `None` for one without bones.
pub(super) fn parse_skeleton(node: Node) -> Result<Option<Skeleton>> {
    let items = child(node, "Bones").map(|b| children(b, "Item").map(parse_bone).collect::<Result<Vec<_>>>());
    let (mut bones, given): (Vec<Bone>, Vec<bool>) = items.transpose()?.unwrap_or_default().into_iter().unzip();
    if bones.is_empty() {
        return Ok(None);
    }
    if bones.len() > 2048 {
        return Err(format!("a skeleton has {} bones, at most 2048 fit", bones.len()));
    }
    for i in (0..bones.len()).filter(|&i| !given[i]) {
        bones[i].next_sibling = next_sibling(&bones, i);
    }
    check_links(&bones)?;
    Ok(Some(Skeleton {
        unknown_24: whole(node, "Unknown_24")?,
        hashes: ["Unknown_50", "Unknown_54", "Unknown_58"].map(|n| name_hash(text(node, n))),
        unknown_60: whole(node, "Unknown_60")?,
        parent_bone_tag: whole(node, "ParentBoneTag")?,
        bones,
    }))
}

/// Rows of an affine transform for row vectors: three axes and the translation.
type Affine = [[f32; 3]; 4];

/// The axes of a rotation, one row each.
fn axes([x, y, z, w]: [f32; 4]) -> [[f32; 3]; 3] {
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
        [2.0 * (x * y - z * w), 1.0 - 2.0 * (z * z + x * x), 2.0 * (y * z + x * w)],
        [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (y * y + x * x)],
    ]
}

/// The bone's transform relative to its parent.
fn local(b: &Bone) -> Affine {
    let [x, y, z] = axes(b.rotation);
    let scaled = |row: [f32; 3], s: f32| row.map(|v| v * s);
    [scaled(x, b.scale[0]), scaled(y, b.scale[1]), scaled(z, b.scale[2]), b.position]
}

/// The bone's transform in the model: its own, then its parents', scales included.
fn global(bones: &[Bone], i: usize) -> Affine {
    let mut rows = local(&bones[i]);
    let mut parent = bones[i].parent;
    while let Some(p) = usize::try_from(parent).ok().and_then(|p| bones.get(p)) {
        let outer = local(p);
        rows = std::array::from_fn(|r| {
            std::array::from_fn(|c| {
                let moved = if r == 3 { outer[3][c] } else { 0.0 };
                (0..3).map(|k| rows[r][k] * outer[k][c]).sum::<f32>() + moved
            })
        });
        parent = p.parent;
    }
    rows
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// The inverse of the bone's transform in the model; all zero axes for a bone
/// scaled to nothing.
fn inverse_bind(bones: &[Bone], i: usize) -> Affine {
    let [x, y, z, p] = global(bones, i);
    let columns = [cross(y, z), cross(z, x), cross(x, y)];
    let volume: f32 = (0..3).map(|k| x[k] * columns[0][k]).sum();
    let share = if volume == 0.0 { 0.0 } else { 1.0 / volume };
    let rows: [[f32; 3]; 3] = std::array::from_fn(|r| std::array::from_fn(|c| columns[c][r] * share));
    let back = std::array::from_fn(|c| -(p[0] * rows[0][c] + p[1] * rows[1][c] + p[2] * rows[2][c]));
    [rows[0], rows[1], rows[2], back]
}

fn put_matrix(data: &mut [u8], at: usize, rows: Affine, column: [f32; 4]) {
    for (r, row) in rows.iter().enumerate() {
        for (c, v) in row.iter().chain([&column[r]]).enumerate() {
            put_f32(data, at + r * 16 + c * 4, *v);
        }
    }
}

/// The bones after their 16-byte header, which holds their number; returns
/// the address of the first one.
fn write_bones(out: &mut Out, bones: &[Bone]) -> u64 {
    let names: Vec<u64> = bones.iter().map(|b| out.string(&b.name)).collect();
    let mut data = vec![0u8; 16 + bones.len() * BONE];
    put_u64(&mut data, 0, bones.len() as u64);
    for ((b, name), d) in bones.iter().zip(names).zip(data[16..].as_chunks_mut::<BONE>().0) {
        for (k, v) in b.rotation.iter().enumerate() {
            put_f32(d, k * 4, *v);
        }
        for k in 0..3 {
            put_f32(d, 0x10 + k * 4, b.position[k]);
            put_f32(d, 0x20 + k * 4, b.scale[k]);
        }
        put_f32(d, 0x2C, 1.0);
        put_u64(d, 0x30, name);
        put_u32(d, 0x40, b.flags);
        for (at, v) in [(0x44, b.next_sibling), (0x46, b.parent), (0x48, b.index), (0x4C, b.index)] {
            put_u16(d, at, v as u16);
        }
        put_u16(d, 0x4A, b.tag);
        put_u16(d, 0x4E, b.last_sibling as u16);
    }
    out.add(&data) + 16
}

/// The number of buckets of the lookup by tag for `n` bones.
fn bucket_count(n: usize) -> usize {
    const PRIMES: [usize; 9] = [11, 29, 53, 103, 211, 409, 647, 821, 1031];
    PRIMES.into_iter().find(|&p| n < p).unwrap_or(2053)
}

/// The hash table from tag to bone: each bucket points to a chain of
/// entries (tag, index, next), the later bone first.
fn write_tags(out: &mut Out, bones: &[Bone]) -> (u64, usize) {
    let mut buckets = vec![0u64; bucket_count(bones.len())];
    let n = buckets.len();
    for (i, b) in bones.iter().enumerate() {
        let slot = &mut buckets[usize::from(b.tag) % n];
        let mut entry = [0u8; 16];
        put_u32(&mut entry, 0, u32::from(b.tag));
        put_u32(&mut entry, 4, i as u32);
        put_u64(&mut entry, 8, *slot);
        *slot = out.add(&entry);
    }
    let table: Vec<u8> = buckets.iter().flat_map(|a| a.to_le_bytes()).collect();
    (out.add(&table), n)
}

fn read_floats<const N: usize>(res: &Resource, at: u64) -> std::result::Result<[f32; N], ResourceError> {
    let mut out = [0.0; N];
    for (k, v) in out.iter_mut().enumerate() {
        *v = f32::from_bits(res.u32(at + k as u64 * 4)?);
    }
    Ok(out)
}

/// The values the inverse bind matrix at `matrix` has beside its rotation.
fn read_column(res: &Resource, matrix: u64) -> std::result::Result<[f32; 4], ResourceError> {
    let mut column = [0.0; 4];
    for (r, v) in column.iter_mut().enumerate() {
        *v = f32::from_bits(res.u32(matrix + r as u64 * 16 + 12)?);
    }
    Ok(column)
}

/// The parent, next and last sibling of the bone at `at`, and its own index.
fn read_links(res: &Resource, at: u64) -> std::result::Result<[i16; 4], ResourceError> {
    let mut links = [0; 4];
    for (v, offset) in links.iter_mut().zip([0x48, 0x46, 0x44, 0x4E]) {
        *v = res.u16(at + offset)? as i16;
    }
    Ok(links)
}

fn read_name(res: &Resource, at: u64) -> std::result::Result<String, ResourceError> {
    let name = res.u64(at + 0x30)?;
    if name == 0 { Ok(String::new()) } else { res.string(name) }
}

fn read_bone(res: &Resource, at: u64, matrix: u64) -> std::result::Result<Bone, ResourceError> {
    let [index, parent, next_sibling, last_sibling] = read_links(res, at)?;
    let mut bone = Bone { name: read_name(res, at)?, index, parent, next_sibling, last_sibling, ..Default::default() };
    bone.tag = res.u16(at + 0x4A)?;
    bone.flags = res.u32(at + 0x40)?;
    bone.rotation = read_floats(res, at)?;
    bone.position = read_floats(res, at + 0x10)?;
    bone.scale = read_floats(res, at + 0x20)?;
    bone.column = read_column(res, matrix)?;
    Ok(bone)
}

fn read_all_bones(res: &Resource, at: u64, count: u32) -> std::result::Result<Vec<Bone>, ResourceError> {
    if count > 2048 {
        return Err(bad(format!("a skeleton of {count} bones")));
    }
    let (list, bind) = (res.u64(at + 0x28)?, res.u64(at + 0x38)?);
    (0..u64::from(count)).map(|i| read_bone(res, list + i * BONE as u64, bind + i * MATRIX as u64)).collect()
}

/// What a skeleton has beside its bones.
fn read_skeleton_fields(res: &Resource, at: u64, bones: Vec<Bone>) -> std::result::Result<Skeleton, ResourceError> {
    Ok(Skeleton {
        unknown_24: res.u32(at + 0x24)?,
        hashes: [res.u32(at + 0x50)?, res.u32(at + 0x54)?, res.u32(at + 0x58)?],
        unknown_60: res.u16(at + 0x60)?,
        parent_bone_tag: res.u16(at + 0x62)?,
        bones,
    })
}

/// The skeleton at `at`, `None` for none or one without bones.
pub(super) fn read_skeleton(res: &Resource, at: u64) -> std::result::Result<Option<Skeleton>, ResourceError> {
    let count = if at == 0 { 0 } else { res.u32(at + 0x20)? };
    if count == 0 {
        return Ok(None);
    }
    read_skeleton_fields(res, at, read_all_bones(res, at, count)?).map(Some)
}

/// The names of the flags that are set, `None` for none.
pub(super) fn flag_names(flags: u32) -> String {
    let set: Vec<&str> = FLAGS.iter().enumerate().filter(|(k, _)| flags & 1 << k != 0).map(|(_, f)| *f).collect();
    if set.is_empty() { "None".into() } else { set.join(", ") }
}

/// Writes the skeleton and returns its address.
pub(super) fn write_skeleton(out: &mut Out, s: &Skeleton) -> std::result::Result<u64, ResourceError> {
    let count = u16::try_from(s.bones.len()).map_err(|_| bad("too many bones"))?;
    let at = out.add(&[0u8; HEADER]);
    let bones = write_bones(out, &s.bones);
    let mut inverse = vec![0u8; s.bones.len() * MATRIX];
    let mut bind = vec![0u8; s.bones.len() * MATRIX];
    for (i, b) in s.bones.iter().enumerate() {
        put_matrix(&mut inverse, i * MATRIX, inverse_bind(&s.bones, i), [0.0; 4]);
        put_matrix(&mut bind, i * MATRIX, local(b), b.column);
    }
    let inverse = out.add(&inverse);
    let bind = out.add(&bind);
    // The parent of every bone, then the number of debug records (none).
    let parents: Vec<u8> = s.bones.iter().map(|b| b.parent).chain([0]).flat_map(|p| p.to_le_bytes()).collect();
    let parents = out.add(&parents);
    let (tags, buckets) = write_tags(out, &s.bones);

    let mut head = vec![0u8; HEADER];
    put_u64(&mut head, 0x10, tags);
    put_u16(&mut head, 0x18, buckets as u16);
    put_u32(&mut head, 0x20, u32::from(count));
    put_u32(&mut head, 0x24, s.unknown_24);
    for (at, address) in [(0x28, bones), (0x30, inverse), (0x38, bind), (0x40, parents)] {
        put_u64(&mut head, at, address);
    }
    for (k, hash) in s.hashes.iter().enumerate() {
        put_u32(&mut head, 0x50 + k * 4, *hash);
    }
    put_u16(&mut head, 0x5C, 1);
    put_u16(&mut head, 0x5E, count);
    put_u16(&mut head, 0x60, s.unknown_60);
    put_u16(&mut head, 0x62, s.parent_bone_tag);
    out.patch(at, &head);
    Ok(at)
}

use super::super::*;
use super::Template;
use rage_core::hash::joaat;

/// A RDR2 meta file saved as an RSC8 file: pages stored or deflated.
fn load(path: &std::path::Path) -> Option<Resource> {
    use std::io::Read;
    let f = std::fs::read(path).ok()?;
    let flags = u64::from_le_bytes(f.get(8..16)?.try_into().ok()?);
    let size = (flags & 0xFFFF_FFF0) as usize;
    let info = u32::from_le_bytes(f.get(4..8)?.try_into().ok()?);
    let version = info & 0xFF;
    let body = f.get(16..)?;
    let stored = info >> 8 & 0x1F == 0x1F;
    let system = if stored {
        body.get(..size)?.to_vec()
    } else {
        let mut out = Vec::new();
        flate2::read::DeflateDecoder::new(body).read_to_end(&mut out).ok()?;
        out
    };
    (system.len() >= size).then(|| Resource { version, system: system[..size].to_vec(), graphics: Vec::new() })
}

#[test]
fn stock_files_round_trip() {
    let Ok(dir) = std::env::var("OPENRAGE_RDR2_META_DIR") else { return };
    let mut failures = Vec::new();
    let mut n = 0;
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        let Some(res) = load(&p) else { continue };
        n += 1;
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        let Ok(meta) = parse(&res) else {
            println!("{name}: cannot be read");
            continue;
        };
        let (xml, problems) = meta.to_xml();
        if !problems.is_empty() {
            println!("{name}: parts not read, skipped");
            continue;
        }
        let result = meta.from_xml(&xml).and_then(|m| m.to_resource()).and_then(|r| parse(&r));
        match result {
            Err(e) => failures.push(format!("{name}: {e}")),
            Ok(m2) => {
                let (again, _) = m2.to_xml();
                if again != xml {
                    let line = xml.lines().zip(again.lines()).position(|(a, b)| a != b).unwrap_or(0);
                    failures.push(format!(
                        "{name}: XML differs at line {}: {:?} / {:?}",
                        line + 1,
                        xml.lines().nth(line),
                        again.lines().nth(line)
                    ));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{} of {n} failed:\n{}", failures.len(), failures.join("\n"));
}

/// A name as the files hash it, made known so the XML shows it.
fn nm(name: &str) -> u32 {
    names::register([name]);
    joaat(name)
}

fn entry(name: &str, offset: usize, kind: u8, key: u32) -> Entry {
    Entry { name: if name.is_empty() { ARRAYINFO } else { nm(name) }, offset, kind, key }
}

fn raw_struct(name: u32, info: &StructInfo) -> super::layout::Raw {
    let mut head = vec![0u8; 32];
    head[..4].copy_from_slice(&name.to_le_bytes());
    head[9] = info.align.trailing_zeros() as u8;
    head[0x18..0x1C].copy_from_slice(&(info.size as u32).to_le_bytes());
    head[0x1E..0x20].copy_from_slice(&(info.entries.len() as u16).to_le_bytes());
    let mut entries = Vec::new();
    for e in &info.entries {
        entries.extend(e.name.to_le_bytes());
        entries.extend((e.offset as u32).to_le_bytes());
        entries.extend([e.kind, 0, 0, 0]);
        entries.extend(e.key.to_le_bytes());
    }
    super::layout::Raw { info: head, entries }
}

fn raw_enum(name: u32, values: &[(u32, i32)]) -> super::layout::Raw {
    let mut head = vec![0u8; 24];
    head[..4].copy_from_slice(&name.to_le_bytes());
    head[0x10..0x14].copy_from_slice(&(values.len() as u32).to_le_bytes());
    let mut entries = Vec::new();
    for (n, v) in values {
        entries.extend(v.to_le_bytes());
        entries.extend([0; 4]);
        entries.extend(n.to_le_bytes());
        entries.extend([0; 4]);
    }
    super::layout::Raw { info: head, entries }
}

/// A made-up RDR2 meta file: its structures, an empty root and everything a writer needs.
fn template_meta() -> Meta {
    names::register(["of_synthetic_prop"]);
    let (root, item, big) = (nm("Sroot"), nm("Sitem"), nm("Sbig"));
    let (kinds, bits) = (nm("Skind"), nm("Sbits"));
    let root_info = StructInfo {
        size: 0xA0,
        align: 16,
        entries: vec![
            entry("zw_count", 0, ty::UINT, 0),
            entry("zw_ratio", 4, ty::FLOAT, 0),
            entry("zw_half", 8, ty::HALF, 0),
            entry("zw_flag", 10, ty::BOOLEAN, 0),
            entry("zw_pos", 0x10, ty::FLOAT_XYZ, 0),
            entry("zw_title", 0x20, ty::CHAR_POINTER, 0),
            entry("zw_hashed", 0x30, ty::HASH, 0),
            entry("zw_kind", 0x34, ty::INT_ENUM, kinds),
            entry("zw_bits", 0x38, ty::INT_FLAGS2, bits),
            entry("", 0, ty::STRUCTURE, item),
            entry("zw_items", 0x40, ty::ARRAY, 0),
            entry("", 0, ty::STRUCTURE_POINTER, 0),
            entry("zw_ptrs", 0x50, ty::ARRAY, 0),
            entry("", 0, ty::FLOAT, 0),
            entry("zw_nums", 0x60, ty::ARRAY, 0),
            entry("", 0, ty::HASH, 0),
            entry("zw_names", 0x70, ty::ARRAY, 0),
            entry("zw_blob", 0x80, ty::DATA_BLOCK_POINTER, 0),
            entry("", 0, ty::STRUCTURE, big),
            entry("zw_bigs", 0x88, ty::ARRAY, 0),
        ],
    };
    let item_info = StructInfo {
        size: 0x10,
        align: 4,
        entries: vec![
            entry("zw_id", 0, ty::UINT, 0),
            entry("zw_value", 4, ty::FLOAT, 0),
            entry("zw_tag", 8, ty::HASH, 0),
            entry("zw_mat", 12, ty::BOOLEAN, 0),
        ],
    };
    let big_info = StructInfo { size: 0x20, align: 16, entries: vec![entry("zw_n", 0, ty::UINT, 0)] };
    let structs: HashMap<u32, StructInfo> =
        [(root, root_info), (item, item_info), (big, big_info)].into_iter().collect();
    let enums: HashMap<u32, Vec<(u32, i32)>> =
        [(kinds, vec![(nm("KIND_A"), 0), (nm("KIND_B"), 5)]), (bits, vec![(nm("BIT_A"), 0), (nm("BIT_C"), 2)])]
            .into_iter()
            .collect();
    let template = Template {
        root: vec![0; 0x60],
        structs: structs.iter().map(|(n, s)| raw_struct(*n, s)).collect(),
        enums: enums.iter().map(|(n, v)| raw_enum(*n, v)).collect(),
        pages: vec![0; 48],
    };
    Meta {
        name: String::new(),
        root_block: 1,
        structs,
        enums,
        blocks: vec![Block { name: root, data: vec![0; 0xA0] }],
        offset_shift: 20,
        gta6: false,
        template: Some(template),
    }
}

const SAMPLE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Sroot>
 <zw_count value="7" />
 <zw_ratio value="0.5" />
 <zw_half value="1.5" />
 <zw_flag value="true" />
 <zw_pos x="1" y="-2.5" z="300" />
 <zw_title>a prop</zw_title>
 <zw_hashed>of_synthetic_prop</zw_hashed>
 <zw_kind>KIND_B</zw_kind>
 <zw_bits>BIT_A, BIT_C</zw_bits>
 <zw_items itemType="Sitem">
  <Item>
   <zw_id value="1" />
   <zw_value value="2.25" />
   <zw_tag>hash_0000002A</zw_tag>
   <zw_mat value="false" />
  </Item>
  <Item>
   <zw_id value="2" />
   <zw_value value="-1" />
   <zw_tag />
   <zw_mat value="true" />
  </Item>
 </zw_items>
 <zw_ptrs>
  <Item type="Sitem">
   <zw_id value="9" />
   <zw_value value="0" />
   <zw_tag />
   <zw_mat value="false" />
  </Item>
  <Item />
 </zw_ptrs>
 <zw_nums>1 2.5 -3</zw_nums>
 <zw_names>
  <Item>of_synthetic_prop</Item>
  <Item>hash_00000001</Item>
 </zw_names>
 <zw_blob>01 02 FF</zw_blob>
 <zw_bigs itemType="Sbig" />
</Sroot>
"#;

/// The XML as the reader writes it for a file of `template_meta` made from `xml`.
fn through_the_file(xml: &str) -> Result<String, MetaError> {
    let meta = template_meta().from_xml(xml)?;
    let res = meta.to_resource()?;
    Ok(parse(&res)?.to_xml().0)
}

#[test]
fn xml_comes_back_through_the_file() {
    assert_eq!(through_the_file(SAMPLE).unwrap(), SAMPLE);
}

#[test]
fn the_file_is_a_valid_resource() {
    let res = template_meta().from_xml(SAMPLE).unwrap().to_resource().unwrap();
    assert_eq!(res.version, VERSION_RDR2);
    assert_eq!(res.system.len() % 16, 0);
    let count = |at: usize| u16::from_le_bytes(res.system[at..at + 2].try_into().unwrap());
    assert_eq!((count(0x48), count(0x4A), count(0x4C)), (3, 2, 7));
    assert_eq!(res.u32(Resource::ROOT + 0x20).unwrap(), 1);
}

#[test]
fn long_arrays_continue_in_the_next_block() {
    let items: String = (0..40000).map(|i| format!("  <Item>\n   <zw_n value=\"{i}\" />\n  </Item>\n")).collect();
    let xml = SAMPLE
        .replace(" <zw_bigs itemType=\"Sbig\" />\n", &format!(" <zw_bigs itemType=\"Sbig\">\n{items} </zw_bigs>\n"));
    let meta = template_meta().from_xml(&xml).unwrap();
    assert!(meta.blocks.iter().filter(|b| b.name == nm("Sbig")).count() >= 2);
    assert!(meta.blocks.iter().all(|b| b.data.len() <= 1 << 20));
    assert_eq!(through_the_file(&xml).unwrap(), xml);
}

#[test]
fn bad_xml_is_refused() {
    let wrong = |xml: String| through_the_file(&xml).unwrap_err().to_string();
    assert!(wrong(SAMPLE.replace("<Sroot>", "<Other>").replace("</Sroot>", "</Other>")).contains("not a structure"));
    assert!(wrong(SAMPLE.replace("<zw_count value=\"7\" />", "<cuont value=\"7\" />")).contains("no entry cuont"));
    assert!(wrong(SAMPLE.replace("value=\"7\"", "value=\"seven\"")).contains("count"));
    assert!(wrong(SAMPLE.replace("<Item type=\"Sitem\">", "<Item type=\"Nope\">")).contains("Nope"));
    assert!(wrong(SAMPLE.replace("<zw_blob>01 02 FF</zw_blob>", "<zw_blob>zz</zw_blob>")).contains("blob"));
    assert!(wrong("<Sroot><error>bad</error></Sroot>".into()).contains("error"));
}

#[test]
fn a_file_without_a_template_cannot_be_written() {
    let mut meta = template_meta();
    meta.template = None;
    assert!(meta.from_xml(SAMPLE).is_err());
    assert!(meta.to_resource().is_err());
}

#[test]
fn structures_can_be_lent_to_another_file() {
    let mut other = template_meta();
    let lent = nm("Slent");
    other.structs.insert(lent, StructInfo { size: 4, align: 4, entries: vec![entry("v", 0, ty::UINT, 0)] });
    other.template.as_mut().unwrap().structs.push(raw_struct(lent, &other.structs[&lent]));
    let mut base = template_meta();
    assert!(base.from_xml("<Slent><v value=\"1\" /></Slent>").is_err());
    base.add_schema_of(&other).unwrap();
    assert_eq!(base.template.as_ref().unwrap().structs.len(), 4);
    let res = base.from_xml("<Slent><v value=\"1\" /></Slent>").unwrap().to_resource().unwrap();
    assert_eq!(parse(&res).unwrap().root_type().as_deref(), Some("Slent"));
}

#[test]
fn files_of_their_own_read_back() {
    let meta = template_meta().from_xml(SAMPLE).unwrap();
    for deflate in [false, true] {
        let file = meta.to_rsc8(deflate).unwrap();
        let path = std::env::temp_dir().join(format!("openrage-meta-write-{}-{deflate}.ymap", std::process::id()));
        std::fs::write(&path, &file).unwrap();
        let res = load(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(parse(&res).unwrap().to_xml().0, SAMPLE);
        assert_eq!(&file[..4], b"RSC8");
        assert_eq!(file[4], 3);
        assert_eq!(file[5], if deflate { 0 } else { 0x1F });
    }
}

#[test]
fn page_sizes() {
    assert_eq!(super::layout::page_size(1424), (1424, 1));
    assert_eq!(super::layout::page_size(1425), (1440, 1));
    assert_eq!(super::layout::page_size(0x10000), (0x10000, 1));
    assert_eq!(super::layout::page_size(0x10001), (0x20000, 1));
    assert_eq!(super::layout::page_size(0x28BD0), (0x30000, 1));
    assert_eq!(super::layout::page_size(0x40000), (0x40000, 2));
}

#[test]
fn inline_arrays_stay_in_their_entry() {
    let bytes = |kind: u8, len: u32, text: &str| {
        let info = entry("zw_info", 0, kind, 0);
        let infos = [info];
        let meta = template_meta();
        let mut b = super::build::Builder::for_test(&meta);
        let (id, off) = b.alloc(1, 64, 16).unwrap();
        let ctx = super::build::Context { id, at: off, infos: &infos, depth: 0 };
        b.inline_array(
            &ctx,
            &entry("zw_bytes", 0, ty::ARRAY_OF_BYTES, len),
            roxmltree::Document::parse(text).unwrap().root_element(),
        )
    };
    assert!(bytes(ty::UBYTE, 2, "<a>1 2</a>").is_ok());
    assert!(bytes(ty::UBYTE, 2, "<a>1 2 3</a>").unwrap_err().contains("3 bytes in an array of 2"));
    assert!(bytes(0, 2, "<a>\u{e8}\u{e8}</a>").unwrap_err().contains("not hex"));
}

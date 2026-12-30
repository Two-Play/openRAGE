use rage_resource::rsc5::{Pages, flags};
use rage_resource::write_rsc5;

use super::*;

struct Memory(Vec<u8>);

impl Memory {
    fn put(&mut self, at: u64, bytes: &[u8]) {
        let at = (at - SYSTEM_BASE) as usize;
        self.0[at..at + bytes.len()].copy_from_slice(bytes);
    }

    fn word(&mut self, at: u64, value: u64) {
        self.put(at, &(value as u32).to_le_bytes());
    }

    /// A pointer with a count and room.
    fn list(&mut self, at: u64, to: u64, count: u16) {
        self.word(at, to);
        self.word(at + 4, u64::from(count) * 0x1_0001);
    }
}

/// A head of ten vertices with `smile`, which moves two of them, and `blink`, which moves none.
fn sample() -> Vec<u8> {
    let b = SYSTEM_BASE;
    let (table, mesh, shapes) = (b + 0x40, b + 0x200, b + 0x300);
    let mut m = Memory(vec![0; 0x1000]);
    m.word(b + 0x0C, table);
    m.word(b + 0x10, 3 | 2 << 16);
    for (i, name) in [(0, &b"smile"[..]), (1, b"blink")] {
        let (entry, expression, shape) = (b + 0x60 + i * 0x10, b + 0x80 + i * 0x50, shapes + 0x20 + i * 0x60);
        // Both in the last bucket.
        m.word(if i == 0 { table + 8 } else { b + 0x68 }, entry);
        m.word(entry + 4, expression);
        m.put(expression + 4, name);
        m.word(expression + 0x44, i);
        m.list(expression + 0x48, b + 0x130, 1);
        m.word(shapes + i * 4, shape);
        m.word(shape, 10);
    }
    m.word(b + 0x130, mesh);
    m.list(mesh + 0x44, shapes, 2);
    m.word(mesh + 0x4C, b + 0x140);
    m.put(b + 0x140, b"head");
    m.word(mesh + 0x60, 10);
    let smile = shapes + 0x20;
    m.list(smile + POSITIONS, b + 0x500, 2);
    m.put(b + 0x500, &[0, 0, 3, 0, 2, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF]);
    m.list(smile + TANGENTS, b + 0x520, 2);
    m.list(smile + NORMALS, b + 0x530, 2);
    m.put(b + 0x530, &[0, 0xFE, 5, 4]);
    m.list(smile + VERTICES, b + 0x540, 2);
    m.put(b + 0x540, &[3, 0, 0, 0, 7]);
    write_rsc5(TYPE_FACES, flags(Pages { count: 1, shift: 4 }, Pages::default(), 0xC000_0000), &m.0, &[]).unwrap()
}

fn text(file: &[u8]) -> String {
    parse(&Resource::from_rsc5(file).unwrap()).unwrap().to_text()
}

fn change(file: &[u8], text: &str) -> Result<Option<Vec<u8>>, String> {
    let (_, flags) = rage_resource::rsc5_header(file).unwrap();
    from_text(&Resource::from_rsc5(file).unwrap(), flags, text).map_err(|e| e.to_string())
}

const SMILE: &str = "  3  1 2 3  4 5 -2  0 0 0\n  7  -1 0 0  0 0 0  0 0 0\n";

#[test]
fn shapes_read_as_text() {
    let shown = text(&sample());
    let expected = format!("\nmesh 0  # head, 10 vertices\n\nexpression smile\n{SMILE}\nexpression blink\n");
    assert_eq!(shown.strip_prefix(TEXT_HEADER).unwrap(), expected);
    assert_eq!(change(&sample(), &shown), Ok(None), "nothing changed");
    assert_eq!(change(&sample(), ""), Ok(None), "what is left out stays");
}

#[test]
fn offsets_can_be_changed_added_and_removed() {
    let before = sample();
    let new = "  0  300 -300 0  1 2 3  -4 -5 -128\n  3  1 2 3  4 5 -2  0 0 0\n  9  9 9 9  0 0 0  0 0 0\n";
    for shown in [
        text(&before).replace("-1 0 0", "-1 0 8"),
        text(&before).replace("  7  -1 0 0  0 0 0  0 0 0\n", ""),
        text(&before).replace(SMILE, ""),
        text(&before).replace(SMILE, new),
        text(&before) + new,
    ] {
        let after = change(&before, &shown).unwrap().expect("a change");
        assert_eq!(text(&after), shown);
    }
}

#[test]
fn what_does_not_fit_is_refused() {
    let refused = |from: &str, to: &str| change(&sample(), &text(&sample()).replace(from, to)).unwrap_err();
    assert!(refused("  7  -1", "  3  -1").contains("smile: vertex 3 comes after vertex 3"));
    assert!(refused("  7  -1", "  10  -1").contains("vertex 10 of a mesh with 10"));
    assert!(refused("-1 0 0", "-1 0").contains("found 9 words"));
    assert!(refused("4 5 -2", "4 5 -129").contains("\"-129\" does not fit"));
    assert!(refused("blink", "wink").contains("no expression wink"));
    assert!(refused("mesh 0", "mesh 1").contains("no mesh 1"));
    assert!(change(&sample(), "1 2 3").unwrap_err().contains("line 1: this is not in an expression"));
}

#[test]
fn damaged_files_are_refused() {
    let broken = |at: usize, value: u8| {
        let mut res = Resource::from_rsc5(&sample()).unwrap();
        res.system[at] = value;
        parse(&res).unwrap_err().to_string()
    };
    assert!(broken(0x12, 3).contains("numbered"));
    assert!(broken(0x68, 0x60).contains("does not end"));
    assert!(broken(0x500, 1).contains("fourth value"));
    assert!(broken(0x320 + 0x30, 1).contains("equally long"));
}

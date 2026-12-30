use rage_resource::rsc5::{Pages, flags};
use rage_resource::write_rsc5;

use super::style::Style;
use super::*;

const SIZE: usize = 0x1000;
const FLAGS: Pages = Pages { count: 1, shift: 4 };

fn put(memory: &mut [u8], at: u64, value: u32) {
    let at = (at - SYSTEM_BASE) as usize;
    memory[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_text(memory: &mut [u8], at: u64, text: &[u8]) {
    let at = (at - SYSTEM_BASE) as usize;
    memory[at..at + text.len()].copy_from_slice(text);
}

/// Node number `i` of the sample.
fn place(i: u64) -> u64 {
    SYSTEM_BASE + 0x100 + i * 0x120
}

/// `html` with a table that has a link with a text and a break in its cell, and a title.
fn sample() -> Vec<u8> {
    // Kind, tag, parent, children.
    let nodes: [(u32, u32, Option<u64>, &[u64]); 7] = [
        (0, 0, None, &[1]),
        (2, 33, Some(0), &[2]),
        (3, 34, Some(1), &[3]),
        (3, 36, Some(2), &[4, 6]),
        (0, 2, Some(3), &[5]),
        (KIND_TEXT, 0, Some(4), &[]),
        (0, 5, Some(3), &[]),
    ];
    let mut memory = vec![0; SIZE];
    let texts = SYSTEM_BASE + 0xC00;
    put(&mut memory, SYSTEM_BASE, place(0) as u32);
    put(&mut memory, TITLE, texts as u32);
    put_text(&mut memory, texts, b"Caf\xe9\0");
    put_text(&mut memory, texts + 0x10, b" Go \0");
    put_text(&mut memory, texts + 0x20, b"www.a.org\0");
    let mut resource = Resource { version: TYPE_PAGE, system: memory, graphics: Vec::new() };
    let mut styles: Vec<Style> = Vec::new();
    for (i, (kind, tag, parent, children)) in nodes.into_iter().enumerate() {
        let at = place(i as u64);
        let memory = &mut resource.system;
        put(memory, at + 0x04, kind);
        put(memory, at + 0x08, parent.map_or(0, |p| place(p) as u32));
        put(memory, at + 0x0C, (at + 0x100) as u32);
        put(memory, at + 0x10, children.len() as u32);
        children.iter().zip(0..).for_each(|(c, k)| put(memory, at + 0x100 + k * 4, place(*c) as u32));
        put(memory, at + 0x34, u32::MAX);
        put(memory, at + CONTENT, if kind == KIND_TEXT { texts as u32 + 0x10 } else { tag });
        let old = Style::read(&resource, at).unwrap();
        let mut style = Style::usual(kind, tag, parent.map_or(&Style::page(), |p| &styles[p as usize]));
        match tag {
            2 => style.set_css("color: #ff0000; background-color: #ffffff").unwrap(),
            33 => style.set_css("width: 740px").unwrap(),
            _ => {}
        }
        style.write(&mut resource, at, kind, &old).unwrap();
        styles.push(style);
    }
    put(&mut resource.system, place(4) + ATTRIBUTE, texts as u32 + 0x20);
    put(&mut resource.system, place(4) + ATTRIBUTE + 4, 9 | 10 << 16);
    write_rsc5(TYPE_PAGE, flags(FLAGS, Pages::default(), 0xC000_0000), &resource.system, &[]).unwrap()
}

fn change(file: &[u8], html: &str) -> Result<Option<Vec<u8>>, String> {
    let (_, flags) = rage_resource::rsc5_header(file).unwrap();
    from_html(&Resource::from_rsc5(file).unwrap(), flags, html).map_err(|e| e.to_string())
}

fn html(file: &[u8]) -> String {
    parse(&Resource::from_rsc5(file).unwrap()).unwrap().to_html()
}

#[test]
fn a_page_reads_as_html() {
    let text = html(&sample());
    let expected = "\
<html title=\"Café\">
  <table style=\"width: 740px\">
    <tr>
      <td>
        <a href=\"www.a.org\" style=\"background-color: #ffffff; color: #ff0000\">
          &#32;Go&#32;
        </a>
        <br/>
      </td>
    </tr>
  </table>
</html>
";
    assert_eq!(text.strip_prefix(HEADER).unwrap(), expected);
    assert_eq!(change(&sample(), &text), Ok(None), "nothing changed");
}

#[test]
fn texts_links_and_styles_can_be_changed() {
    let before = sample();
    let text = html(&before)
        .replace("&#32;Go&#32;", "Come here &amp; look: “5 €”")
        .replace("www.a.org", "www.a-longer-name.org")
        .replace("#ff0000", "#00ff0080")
        .replace("<br/>", "<br style=\"height: 12.5px\"/>")
        .replace("Café", "Bar");
    let after = change(&before, &text).unwrap().expect("a change");
    assert_eq!(html(&after), text);
    let (old, new) = (Resource::from_rsc5(&before).unwrap(), Resource::from_rsc5(&after).unwrap());
    let link = place(4) + ATTRIBUTE;
    assert_eq!((new.u16(link + 4).unwrap(), new.u16(link + 6).unwrap()), (21, 22));
    // The text takes over the link's colour, and an element has its size twice.
    assert_eq!(new.u32(place(5) + 0x48).unwrap(), 0x8000_FF00);
    assert_eq!(new.u32(place(6) + 0x24).unwrap(), 12.5f32.to_bits());
    // All else stays: a node without a change, and the bytes that are not shown.
    let row = |r: &Resource| r.bytes(place(2), 0x100).unwrap().to_vec();
    assert_eq!(row(&old), row(&new));
    // Going back to the old text gives the old content.
    let back = change(&after, &html(&before)).unwrap().unwrap();
    assert_eq!(html(&back), html(&before));
}

#[test]
fn what_a_page_cannot_hold_is_refused() {
    let before = sample();
    let refused = |from: &str, to: &str| change(&before, &html(&before).replace(from, to)).unwrap_err();
    assert!(refused("<br/>", "").contains("has 1 texts and tags in it, not 2"));
    assert!(refused("<br/>", "<hr/>").contains("there has to be <br>, not <hr>"));
    assert!(refused("<br/>", "new").contains("there has to be <br>, not a text"));
    assert!(refused("<br/>", "<br class=\"a\"/>").contains("<br> has no class"));
    assert!(refused("<br/>", "<br value=\"a\"/>").contains("cannot get a value"));
    assert!(refused("<br/>", "<br background=\"a\"/>").contains("background picture"));
    assert!(refused("740px", "wide").contains("width cannot be \"wide\""));
    assert!(refused("width", "float").contains("float is not known"));
    assert!(refused("Go", "Ж").contains("no character 'Ж'"));
    assert!(refused(" title=\"Café\"", "").contains("needs its title"));
    assert!(refused("</html>", "").contains("not well-formed"));
    let line = refused("Go", "&#1078;");
    assert!(line.contains("line 10:"), "{line}");
}

#[test]
fn a_broken_tree_is_refused() {
    let mut resource = Resource::from_rsc5(&sample()).unwrap();
    // The cell has the table in it.
    put(&mut resource.system, place(3) + 0x100, place(1) as u32);
    assert!(parse(&resource).unwrap_err().to_string().contains("not a tree"));
    let mut resource = Resource::from_rsc5(&sample()).unwrap();
    put(&mut resource.system, place(1) + 0x04, 9);
    assert!(parse(&resource).unwrap_err().to_string().contains("unknown kind 9"));
}

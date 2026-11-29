//! Where the index says an entry lies: its path inside the archive, and the offset and length of its stored bytes.

mod common;

use std::fs;
use std::io::Read;

use common::{Scratch, rpf7, update};
use rusqlite::Connection;

/// Bytes that deflate well, so the archive writer stores them compressed.
fn repetitive() -> Vec<u8> {
    b"adder_handling ".repeat(40)
}

/// (source path, inner path, offset, stored size, size) of the entry at `vpath`.
type Place = (String, String, Option<i64>, Option<i64>, i64);

fn place(conn: &Connection, vpath: &str) -> Place {
    conn.query_row(
        "SELECT s.path, e.inner_path, e.offset, e.stored_size, e.size
         FROM entries e JOIN sources s ON s.id = e.source WHERE e.vpath = ?1",
        [vpath],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )
    .unwrap()
}

/// The bytes of the file on disk that the index names for the entry at `vpath`.
fn stored_bytes(s: &Scratch, conn: &Connection, vpath: &str) -> Vec<u8> {
    let (source, _, offset, stored, _) = place(conn, vpath);
    let file = fs::read(s.game().join(source)).unwrap();
    let (offset, stored) = (offset.unwrap() as usize, stored.unwrap() as usize);
    file[offset..offset + stored].to_vec()
}

fn inflate(deflated: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    flate2::read::DeflateDecoder::new(deflated).read_to_end(&mut out).unwrap();
    out
}

fn rpf7_game(s: &Scratch) -> Connection {
    let inner = rpf7(&[("deep/readme.txt", &repetitive()), ("deep/raw.bin", &[9, 8, 7, 6, 5])]);
    s.write(
        "x64/common.rpf",
        &rpf7(&[("data/vehicles.meta", &repetitive()), ("models/adder.bin", &[1, 2, 3]), ("inner.rpf", &inner)]),
    );
    s.write("loose/notes.txt", b"loose words");
    let mut index = s.open();
    assert_eq!(update(&mut index, &s.game()).read_errors, 0);
    Connection::open(index.path()).unwrap()
}

#[test]
fn rpf7_entries_have_the_offset_and_length_of_their_stored_bytes() {
    let s = Scratch::new();
    let conn = rpf7_game(&s);
    // Stored as it is: the bytes at the offset are the file.
    assert_eq!(stored_bytes(&s, &conn, "x64/common.rpf/models/adder.bin"), [1, 2, 3]);
    // Compressed: fewer bytes than the file has, and they inflate to it.
    let (_, _, _, stored, size) = place(&conn, "x64/common.rpf/data/vehicles.meta");
    assert!(stored.unwrap() < size, "stored {stored:?} of {size}");
    assert_eq!(size as usize, repetitive().len());
    assert_eq!(inflate(&stored_bytes(&s, &conn, "x64/common.rpf/data/vehicles.meta")), repetitive());
}

#[test]
fn entries_of_a_nested_archive_have_their_offset_in_the_file_on_disk() {
    let s = Scratch::new();
    let conn = rpf7_game(&s);
    let nested = stored_bytes(&s, &conn, "x64/common.rpf/inner.rpf");
    assert_eq!(&nested[..4], b"7FPR", "the nested archive is stored as it is");
    assert_eq!(stored_bytes(&s, &conn, "x64/common.rpf/inner.rpf/deep/raw.bin"), [9, 8, 7, 6, 5]);
    assert_eq!(inflate(&stored_bytes(&s, &conn, "x64/common.rpf/inner.rpf/deep/readme.txt")), repetitive());
    // It lies inside the bytes of the archive that holds it.
    let (_, _, outer, outer_len, _) = place(&conn, "x64/common.rpf/inner.rpf");
    let (_, _, at, len, _) = place(&conn, "x64/common.rpf/inner.rpf/deep/raw.bin");
    assert!(outer.unwrap() < at.unwrap() && at.unwrap() + len.unwrap() <= outer.unwrap() + outer_len.unwrap());
}

#[test]
fn a_byte_of_an_archive_file_leads_to_the_entry_stored_there() {
    let s = Scratch::new();
    let conn = rpf7_game(&s);
    let (_, _, at, _, _) = place(&conn, "x64/common.rpf/inner.rpf/deep/raw.bin");
    // The innermost entry that covers the byte; the nested archive around it covers it too.
    let found: Vec<String> = conn
        .prepare(
            "SELECT e.inner_path FROM entries e JOIN sources s ON s.id = e.source
             WHERE s.path = 'x64/common.rpf' AND e.offset <= ?1 AND ?1 < e.offset + e.stored_size
             ORDER BY e.offset DESC",
        )
        .unwrap()
        .query_map([at.unwrap() + 2], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(found, ["inner.rpf/deep/raw.bin", "inner.rpf"]);
}

#[test]
fn folders_and_loose_files_have_no_offset() {
    let s = Scratch::new();
    let conn = rpf7_game(&s);
    for vpath in ["x64/common.rpf/data", "x64/common.rpf/inner.rpf/deep", "loose/notes.txt", "loose", "x64/common.rpf"]
    {
        let (_, _, offset, stored, _) = place(&conn, vpath);
        assert_eq!((offset, stored), (None, None), "{vpath}");
    }
}

#[test]
fn the_inner_path_is_the_path_without_the_archive_on_disk() {
    let s = Scratch::new();
    let conn = rpf7_game(&s);
    let inner = |vpath: &str| place(&conn, vpath).1;
    assert_eq!(inner("x64/common.rpf/data/vehicles.meta"), "data/vehicles.meta");
    assert_eq!(inner("x64/common.rpf/data"), "data");
    assert_eq!(inner("x64/common.rpf/inner.rpf"), "inner.rpf");
    assert_eq!(inner("x64/common.rpf/inner.rpf/deep/readme.txt"), "inner.rpf/deep/readme.txt");
    // Loose files and folders, and the archive file itself, are in no archive.
    assert_eq!(inner("loose/notes.txt"), "loose/notes.txt");
    assert_eq!(inner("x64/common.rpf"), "x64/common.rpf");
    // Everywhere: the source's path and the inner path give the path from the game folder.
    let odd: i64 = conn
        .query_row(
            "SELECT count(*) FROM entries e JOIN sources s ON s.id = e.source
             WHERE e.vpath <> CASE WHEN s.path = '' THEN e.inner_path ELSE s.path || '/' || e.inner_path END",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(odd, 0);
}

#[test]
fn search_hits_carry_the_inner_path_and_the_place() {
    let s = Scratch::new();
    let conn = rpf7_game(&s);
    let index = s.open();
    let hit = index.search("raw.bin", 5, None).unwrap().hits.remove(0);
    let (_, inner, offset, stored, _) = place(&conn, &hit.vpath);
    assert_eq!(hit.inner_path, inner);
    assert_eq!((hit.offset, hit.stored_size), (offset.map(|v| v as u64), stored.map(|v| v as u64)));
    assert_eq!(hit.stored_size, Some(5));
    let folder = index.search("deep", 5, None).unwrap().hits.remove(0);
    assert_eq!((folder.offset, folder.stored_size), (None, None));
}

/// An RPF8 archive (RDR2) with a plain entry table: 24 bytes per entry, the data from 0x200 on, then the names.
fn rpf8(files: &[(&str, &[u8])]) -> Vec<u8> {
    let names: Vec<u8> = files.iter().flat_map(|(name, _)| name.bytes().chain([0])).collect();
    let mut out = 0x5250_4638u32.to_le_bytes().to_vec();
    out.extend((files.len() as u32).to_le_bytes());
    out.extend((names.len() as u32).to_le_bytes());
    out.extend(rage_rpf::rpf8::PLAINTEXT.to_le_bytes());
    out.extend([b'y', 0]);
    out.extend([0u8; 256]);
    let mut data = Vec::new();
    for (name, bytes) in files {
        let (hash, ext) = rage_rpf::rpf8::path_hash(name, 'y');
        let (offset, on_disk) = (0x200 + data.len() as u64, (bytes.len() as u64).next_multiple_of(16));
        let first = u64::from(hash) | 0xFF << 40 | u64::from(ext) << 48;
        let second = on_disk >> 4 | (offset >> 4) << 28;
        for word in [first, second, bytes.len() as u64] {
            out.extend(word.to_le_bytes());
        }
        data.extend(*bytes);
        data.resize(data.len().next_multiple_of(16), 0);
    }
    assert!(out.len() <= 0x200);
    out.resize(0x200, 0);
    out.extend(data);
    out.extend(names);
    out
}

#[test]
fn rpf8_entries_have_their_place_also_in_nested_archives() {
    let s = Scratch::new();
    let inner = rpf8(&[("deep/inside.txt", b"inner text of sixteen bytes and more")]);
    s.write("data_0.rpf", &rpf8(&[("common/data/a.txt", b"hello rdr"), ("packs/inner.rpf", &inner)]));
    let mut index = s.open();
    assert_eq!(update(&mut index, &s.game()).read_errors, 0);
    let conn = Connection::open(index.path()).unwrap();

    let (source, inner_path, offset, stored, size) = place(&conn, "data_0.rpf/common/data/a.txt");
    assert_eq!((source.as_str(), inner_path.as_str()), ("data_0.rpf", "common/data/a.txt"));
    assert_eq!((offset, stored, size), (Some(0x200), Some(16), 9), "stored in blocks of 16 bytes");
    assert!(stored_bytes(&s, &conn, "data_0.rpf/common/data/a.txt").starts_with(b"hello rdr"));

    assert_eq!(stored_bytes(&s, &conn, "data_0.rpf/packs/inner.rpf"), inner);
    let vpath = "data_0.rpf/packs/inner.rpf/deep/inside.txt";
    assert_eq!(place(&conn, vpath).1, "packs/inner.rpf/deep/inside.txt");
    assert!(stored_bytes(&s, &conn, vpath).starts_with(b"inner text of sixteen bytes and more"));
    assert_eq!(place(&conn, vpath).2, Some(0x210 + 0x200), "counted from the start of the file on disk");
}

#[test]
fn an_index_without_the_new_columns_is_rebuilt_with_them() {
    let s = Scratch::new();
    let path = s.index_path();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    // What version 5 wrote.
    let old = Connection::open(&path).unwrap();
    old.execute_batch(
        "CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
         INSERT INTO meta VALUES('schema', '5'), ('updated_at', '1');
         CREATE TABLE sources(id INTEGER PRIMARY KEY, path TEXT NOT NULL UNIQUE, size INTEGER NOT NULL,
             mtime INTEGER NOT NULL);
         CREATE TABLE entries(id INTEGER PRIMARY KEY, source INTEGER NOT NULL, vpath TEXT NOT NULL,
             name TEXT NOT NULL, kind INTEGER NOT NULL, size INTEGER NOT NULL, name_hash INTEGER NOT NULL,
             stem_hash INTEGER NOT NULL, has_text INTEGER NOT NULL DEFAULT 0);
         CREATE INDEX entries_source ON entries(source);
         INSERT INTO sources VALUES(1, 'old.rpf', 1, 1);
         INSERT INTO entries VALUES(1, 1, 'old.rpf/gone.txt', 'gone.txt', 2, 1, 0, 0, 0);",
    )
    .unwrap();
    drop(old);

    s.write("new.rpf", &rpf7(&[("kept.bin", &[4, 5, 6])]));
    let mut index = s.open();
    assert!(!index.is_complete().unwrap(), "an old index is empty until it is built again");
    assert_eq!(index.stats().unwrap().entries, 0);
    update(&mut index, &s.game());
    let conn = Connection::open(index.path()).unwrap();
    assert_eq!(place(&conn, "new.rpf/kept.bin").1, "kept.bin");
    assert_eq!(stored_bytes(&s, &conn, "new.rpf/kept.bin"), [4, 5, 6]);
}

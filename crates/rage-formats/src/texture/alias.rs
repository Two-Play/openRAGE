//! GTA VI texture alias tables (`.#tdup`, magic `EDUP`).
//!
//! A model's shader may name a texture by a key that no pool has; an alias
//! table says which key to look up instead. Layout (little-endian): `EDUP`,
//! the number of pairs (u32), then that many pairs of a u64 key and a u64
//! target, sorted by key. The engine reads nothing after the pairs (the large
//! table has more bytes there), and so does this reader.

/// The name hash of the entries that hold alias tables in the game's archives.
pub const NAME_HASH: u64 = 0x21e7_013d_f19f_b4fa;

const MAGIC: &[u8; 4] = b"EDUP";
const HEADER: usize = 8;
const PAIR: usize = 16;

/// One alias table: keys and the keys they stand for.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AliasTable {
    keys: Vec<u64>,
    targets: Vec<u64>,
}

impl AliasTable {
    /// Reads a table; `None` if the magic is wrong or the pairs do not fit.
    /// Bytes after the pairs are ignored. Keys that are not sorted are sorted
    /// here so that lookups work either way.
    pub fn parse(data: &[u8]) -> Option<AliasTable> {
        if data.get(..4)? != MAGIC {
            return None;
        }
        let count = u32::from_le_bytes(data.get(4..HEADER)?.try_into().ok()?) as usize;
        let body = data.get(HEADER..HEADER.checked_add(count.checked_mul(PAIR)?)?)?;
        let mut pairs: Vec<(u64, u64)> = body
            .as_chunks::<PAIR>()
            .0
            .iter()
            .map(|p| {
                let (key, target) = p.split_at(8);
                (
                    u64::from_le_bytes(key.try_into().unwrap_or_default()),
                    u64::from_le_bytes(target.try_into().unwrap_or_default()),
                )
            })
            .collect();
        if !pairs.is_sorted_by_key(|p| p.0) {
            pairs.sort_by_key(|p| p.0);
        }
        Some(AliasTable { keys: pairs.iter().map(|p| p.0).collect(), targets: pairs.iter().map(|p| p.1).collect() })
    }

    /// What this key stands for, if the table has it.
    pub fn get(&self, key: u64) -> Option<u64> {
        let at = self.keys.binary_search(&key).ok()?;
        Some(self.targets[at])
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }
}

/// Several tables in the order they were loaded: the first that has a key
/// wins, and the target is not looked up again (one level only).
#[derive(Debug, Default, Clone)]
pub struct AliasTables {
    tables: Vec<AliasTable>,
}

impl AliasTables {
    /// The engine loads at most this many tables.
    pub const MAX_TABLES: usize = 255;

    /// Adds a table; tables past [`Self::MAX_TABLES`] are dropped.
    pub fn push(&mut self, table: AliasTable) {
        if self.tables.len() < Self::MAX_TABLES {
            self.tables.push(table);
        }
    }

    /// The key to look up in the pools: the target if a table has the key, else the key.
    pub fn resolve(&self, key: u64) -> u64 {
        self.tables.iter().find_map(|t| t.get(key)).unwrap_or(key)
    }

    pub fn tables(&self) -> usize {
        self.tables.len()
    }

    /// The number of pairs in all tables.
    pub fn pairs(&self) -> usize {
        self.tables.iter().map(AliasTable::len).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(pairs: &[(u64, u64)], trailing: &[u8]) -> Vec<u8> {
        let mut data = b"EDUP".to_vec();
        data.extend((pairs.len() as u32).to_le_bytes());
        for (k, t) in pairs {
            data.extend(k.to_le_bytes());
            data.extend(t.to_le_bytes());
        }
        data.extend(trailing);
        data
    }

    #[test]
    fn reads_pairs_and_ignores_what_follows() {
        let data = table(&[(1, 10), (5, 50), (9, 90)], &[7; 40]);
        let t = AliasTable::parse(&data).unwrap();
        assert_eq!(t.len(), 3);
        assert_eq!((t.get(5), t.get(1), t.get(9), t.get(2)), (Some(50), Some(10), Some(90), None));
    }

    #[test]
    fn bad_magic_or_short_data_is_refused() {
        assert!(AliasTable::parse(b"EDU").is_none());
        assert!(AliasTable::parse(b"XXXX\0\0\0\0").is_none());
        let mut data = table(&[(1, 2), (3, 4)], &[]);
        data.truncate(data.len() - 1);
        assert!(AliasTable::parse(&data).is_none());
        // A count that would overflow the size.
        let mut huge = b"EDUP".to_vec();
        huge.extend(u32::MAX.to_le_bytes());
        assert!(AliasTable::parse(&huge).is_none());
        assert!(AliasTable::parse(&table(&[], &[])).unwrap().is_empty());
    }

    #[test]
    fn the_first_table_with_a_key_wins_and_only_one_level_is_followed() {
        let mut tables = AliasTables::default();
        tables.push(AliasTable::parse(&table(&[(1, 2), (7, 8)], &[])).unwrap());
        tables.push(AliasTable::parse(&table(&[(1, 3), (2, 4)], &[])).unwrap());
        assert_eq!(tables.resolve(1), 2);
        // 1 -> 2, but 2 is itself an alias in the second table: not followed.
        assert_eq!(tables.resolve(2), 4);
        assert_eq!(tables.resolve(7), 8);
        assert_eq!(tables.resolve(99), 99);
        assert_eq!((tables.tables(), tables.pairs()), (2, 4));
    }

    #[test]
    fn unsorted_keys_still_resolve() {
        let t = AliasTable::parse(&table(&[(9, 1), (3, 2)], &[])).unwrap();
        assert_eq!((t.get(3), t.get(9)), (Some(2), Some(1)));
    }
}

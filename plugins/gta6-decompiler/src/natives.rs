//! Names and types of natives, from the native database
//! (https://natives-db.openrage.dev, CC0), built into the plugin as
//! `natives.tsv` (made by `update_natives.py`).

use std::collections::HashMap;

pub struct Native {
    pub name: String,
    pub result: String,
    pub params: Vec<String>,
}

/// The natives the plugin knows, by address.
pub struct Natives(HashMap<u32, Native>);

impl Natives {
    /// The table built into the plugin.
    pub fn builtin() -> Natives {
        Natives::parse(include_str!("../natives.tsv"))
    }

    pub fn parse(text: &str) -> Natives {
        let mut map = HashMap::new();
        for line in text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
            let mut f = line.split('\t');
            let (Some(addr), Some(name), Some(result), params) = (f.next(), f.next(), f.next(), f.next()) else {
                continue;
            };
            let Ok(addr) = u32::from_str_radix(addr, 16) else { continue };
            let params = params.filter(|p| !p.is_empty()).map(|p| p.split(',').map(str::to_owned).collect());
            map.insert(
                addr,
                Native { name: name.to_owned(), result: result.to_owned(), params: params.unwrap_or_default() },
            );
        }
        Natives(map)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The name to call it by: its name, else `NATIVE_<address>`.
    pub fn name(&self, addr: u32) -> String {
        match self.0.get(&addr) {
            Some(n) if !n.name.is_empty() => n.name.clone(),
            _ => format!("NATIVE_{addr:08X}"),
        }
    }

    /// A C-like declaration with the known or guessed types.
    pub fn declaration(&self, addr: u32) -> String {
        match self.0.get(&addr) {
            Some(n) => {
                let params: Vec<String> = n.params.iter().enumerate().map(|(i, t)| format!("{t} p{i}")).collect();
                format!("{} {}({});  // {addr:#010x}", n.result, self.name(addr), params.join(", "))
            }
            None => format!("{}(...);  // {addr:#010x}, not in the database", self.name(addr)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_table() {
        let n = Natives::parse("# x\n04504480\tPLAYER_PED_ID\tAny16\t\n03c09d00\t\tVector3?\tAny16,BOOL\n");
        assert_eq!(n.name(0x0450_4480), "PLAYER_PED_ID");
        assert_eq!(n.name(0x03C0_9D00), "NATIVE_03C09D00");
        assert_eq!(n.declaration(0x03C0_9D00), "Vector3? NATIVE_03C09D00(Any16 p0, BOOL p1);  // 0x03c09d00");
        assert_eq!(n.declaration(0x0450_4480), "Any16 PLAYER_PED_ID();  // 0x04504480");
        assert!(Natives::builtin().len() > 6000);
    }
}

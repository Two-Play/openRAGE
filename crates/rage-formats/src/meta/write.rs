//! Writing RDR2 meta files (`.ymap`, `.ytyp`): the XML [`Meta::to_xml`] writes
//! becomes data blocks again ([`Meta::from_xml`]), and the blocks become a
//! resource ([`Meta::to_resource`]).
//!
//! The structure and enum infos are not in the XML, so the file the XML came
//! from is the template: its schema is written back as it was, and only the data
//! blocks are new. Like the game's own files, every block holds one type (a
//! structure, pointers, characters, numbers); the items of a type follow in
//! the order they are met walking the XML depth first.

mod array;
mod build;
pub(super) mod layout;
mod scalar;

#[cfg(test)]
mod tests;

pub(super) use layout::Template;

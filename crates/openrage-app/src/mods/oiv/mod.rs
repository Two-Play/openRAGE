//! OpenIV packages (`.oiv`): reading, previewing, installing into the mods
//! folder and uninstalling, and making new ones.

pub mod build;
pub mod export;
pub mod install;
pub mod package;
pub mod text;
pub mod xml;

pub use build::{PackageBuilder, PackageFormat, PackageInfo};
pub use package::{Command, Content, Metadata, Package, PackageGame};

//! What a package says about itself ([`Details`]), shared with the DLC pack
//! wizard, and the package's file name.

use std::cell::RefCell;

use openrage_app::oiv::PackageInfo;
use openrage_app::oiv::build::{check_info, parse_version};

use crate::*;

thread_local! {
    /// The author of the package saved last, offered for the next one (this session only).
    static LAST_AUTHOR: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Remembers `author` for the next package.
pub(crate) fn remember_author(author: &str) {
    LAST_AUTHOR.with(|a| *a.borrow_mut() = author.trim().to_owned());
}

/// What keeps a package from being made (`package_details.slint` shows a text for each).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DetailsProblem {
    Name = 1,
    Author = 2,
    Version = 3,
    Icon = 4,
}

/// What a package says about itself, as edited in the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Details {
    pub(crate) info: PackageInfo,
    /// The file name of the icon, shown in the form.
    pub(crate) icon_name: String,
}

impl Details {
    /// Details for a package named `name`, by the author of the last package.
    pub(crate) fn new(name: &str) -> Self {
        let author = LAST_AUTHOR.with(|a| a.borrow().clone());
        Details {
            info: PackageInfo { name: name.to_owned(), author, ..PackageInfo::default() },
            icon_name: String::new(),
        }
    }

    /// Sets the field `field` (as `PackageDetailsForm` names it); `false` for an unknown field.
    pub(crate) fn edit(&mut self, field: &str, value: &str) -> bool {
        let info = &mut self.info;
        let slot = match field {
            "name" => &mut info.name,
            "version" => &mut info.version,
            "author" => &mut info.author,
            "web" => &mut info.web,
            "description" => &mut info.description,
            "large-description" => &mut info.large_description,
            _ => return false,
        };
        *slot = value.to_owned();
        true
    }

    pub(crate) fn set_icon(&mut self, name: String, data: Vec<u8>) {
        self.icon_name = name;
        self.info.icon = Some(data);
    }

    pub(crate) fn remove_icon(&mut self) {
        self.icon_name.clear();
        self.info.icon = None;
    }

    /// What [`check_info`] objects to, if anything.
    pub(crate) fn problem(&self) -> Option<DetailsProblem> {
        check_info(&self.info).err()?;
        let info = &self.info;
        Some(if info.name.trim().is_empty() {
            DetailsProblem::Name
        } else if info.author.trim().is_empty() {
            DetailsProblem::Author
        } else if parse_version(&info.version).is_err() {
            DetailsProblem::Version
        } else {
            DetailsProblem::Icon
        })
    }

    /// The details with surrounding spaces taken off, as they go into the package.
    pub(crate) fn package_info(&self) -> PackageInfo {
        let i = &self.info;
        PackageInfo {
            name: i.name.trim().to_owned(),
            version: i.version.trim().to_owned(),
            author: i.author.trim().to_owned(),
            web: i.web.trim().to_owned(),
            description: i.description.trim().to_owned(),
            large_description: i.large_description.trim_end().to_owned(),
            licence: i.licence.clone(),
            icon: i.icon.clone(),
        }
    }

    pub(crate) fn view(&self) -> PackageDetails {
        let i = &self.info;
        PackageDetails {
            name: i.name.as_str().into(),
            version: i.version.as_str().into(),
            author: i.author.as_str().into(),
            web: i.web.as_str().into(),
            description: i.description.as_str().into(),
            large_description: i.large_description.as_str().into(),
            icon: self.icon_name.as_str().into(),
            problem: self.problem().map_or(0, |p| p as i32),
        }
    }
}

/// A file name for a package called `name`: `My pack 1.0.oiv`, without
/// characters that file systems do not allow.
pub(crate) fn package_file_name(name: &str) -> String {
    let clean: String =
        name.trim().chars().map(|c| if c.is_alphanumeric() || " .-_()+".contains(c) { c } else { '_' }).collect();
    let clean = clean.trim_matches(|c: char| c == '.' || c == ' ');
    format!("{}.oiv", if clean.is_empty() { "package" } else { clean })
}

/// `path` ending in `.oiv`; a name typed without it gets it.
pub(crate) fn with_oiv_extension(path: PathBuf) -> PathBuf {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("oiv")) {
        return path;
    }
    let mut name = path.into_os_string();
    name.push(".oiv");
    PathBuf::from(name)
}

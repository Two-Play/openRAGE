//! What a GTA VI model resource is: a drawable, a fragment or a dictionary,
//! told by the bounds, pointers and counts at its start.

use rage_core::bytes::LeRead;

use super::{Root, system_pointer, vec3};

/// Whether a drawable starts at `at`: bounds that make sense, and pointers
/// where it has them. One inside another resource has no page counts.
pub(super) fn is_drawable(d: &[u8], at: usize, inside: bool) -> bool {
    let check = || -> Option<bool> {
        let bounds = drawable_bounds_make_sense(d, at)?;
        Some(drawable_pointers_make_sense(d, at, inside)? && bounds)
    };
    check().unwrap_or(false)
}

/// Whether a drawable's bounds make sense; `None` if the bytes end first.
fn drawable_bounds_make_sense(d: &[u8], at: usize) -> Option<bool> {
    let (min, max) = (vec3(d, at + 48)?, vec3(d, at + 64)?);
    let radius = f32::from_bits(d.u32_at(at + 44)?);
    Some((0..3).all(|i| min[i] <= max[i]) && (0.0..1e6).contains(&radius))
}

/// Whether a drawable has its pointers (and page counts, unless `inside`
/// another resource); `None` if the bytes end first.
fn drawable_pointers_make_sense(d: &[u8], at: usize, inside: bool) -> Option<bool> {
    let (pages, name) = drawable_page_and_name_fields(d, at, inside)?;
    Some(
        d.u64_at(at)? == 0
            && pages
            && name
            && system_pointer(d, at + 16).is_some()
            && system_pointer(d, at + 80).is_some(),
    )
}

/// Whether a drawable's page counts and name pointer are as they should be.
fn drawable_page_and_name_fields(d: &[u8], at: usize, inside: bool) -> Option<(bool, bool)> {
    let pages = if inside { d.u64_at(at + 8)? == 0 } else { system_pointer(d, at + 8).is_some() };
    let name = system_pointer(d, at + 168).is_some() || (inside && d.u64_at(at + 168)? == 0);
    Some((pages, name))
}

/// Whether the pointers and counts of a fragment are there; `None` if the bytes end before the counts.
fn has_fragment_fields(system: &[u8]) -> Option<bool> {
    let optional = |at| system.u64_at(at) == Some(0) || system_pointer(system, at).is_some();
    let counts = |at| system.u16_at(at).filter(|n| *n <= 4096);
    Some(
        system_pointer(system, 24).is_some()
            && system_pointer(system, 168).is_some()
            && [16, 32, 40].into_iter().all(optional)
            && counts(48)? > 0
            && counts(50).is_some()
            && counts(52)? <= counts(54)?,
    )
}

/// Whether the root is a drawable dictionary; `None` if the bytes end before its count.
fn is_dictionary(system: &[u8]) -> Option<bool> {
    let count = system.u16_at(56)?;
    let first = || is_drawable(system, system_pointer(system, system_pointer(system, 48)?)?, true).then_some(());
    Some(
        count > 0
            && [40, 42, 58].into_iter().all(|at| system.u16_at(at) == Some(count))
            && system_pointer(system, 32).is_some()
            && first().is_some(),
    )
}

/// What the resource whose system part starts with these bytes is; `None`
/// if it is no model, or if the bytes end before the drawable of a fragment
/// or the first one of a dictionary.
pub fn root(system: &[u8]) -> Option<Root> {
    if system.u64_at(0)? != 0 || system_pointer(system, 8).is_none() {
        return None;
    }
    if is_drawable(system, 0, false) {
        return Some(Root::Drawable);
    }
    if has_fragment_fields(system)? {
        // Other resources have pointers and small numbers there too: what
        // tells a fragment is the drawable it points to.
        return is_drawable(system, system_pointer(system, 24)?, true).then_some(Root::Fragment);
    }
    is_dictionary(system)?.then_some(Root::Dictionary)
}

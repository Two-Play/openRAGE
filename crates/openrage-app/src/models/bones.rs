//! Mapping the bones of a part's own skeleton onto the model's skeleton.

use rage_formats::drawable::Skeleton;

/// The bone of `skeleton` with the tag of bone `start` of `own`, or of its
/// nearest ancestor that `skeleton` has (at most 512 steps up).
pub(super) fn known_ancestor(skeleton: &Skeleton, own: &Skeleton, start: Option<usize>) -> Option<u16> {
    let mut b = start;
    let mut guard = 0;
    while let Some(k) = b.filter(|_| guard < 512) {
        if let Some(m) = skeleton.find_tag(own.bones[k].tag) {
            return Some(m as u16);
        }
        b = usize::try_from(own.bones[k].parent).ok().filter(|&p| p < own.bones.len());
        guard += 1;
    }
    None
}

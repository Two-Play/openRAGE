use super::*;

const BASE: u64 = 0x5000_0000;

fn put(data: &mut [u8], at: usize, bytes: &[u8]) {
    data[at..at + bytes.len()].copy_from_slice(bytes);
}

/// A curve at `at` with `count` points at `keys`.
fn curve(data: &mut [u8], at: usize, name: &str, keys: usize, count: u8) {
    if count > 0 {
        put(data, at, &(BASE + keys as u64).to_le_bytes());
    }
    put(data, at + 8, &[count, 0, count, 0]);
    put(data, at + 0x20, &joaat(name).to_le_bytes());
}

fn behaviour(data: Vec<u8>) -> Result<Behaviour, ResourceError> {
    let res = Resource { version: 0, system: data, graphics: Vec::new() };
    Reader { res: &res, left: Cell::new(MAX_ITEMS) }.behaviour(BASE)
}

#[test]
fn a_behaviour_is_what_its_curves_are_called() {
    let mut data = vec![0; 0x200];
    curve(&mut data, 0x10, "ptxu_Dampening:m_xyzMinKFP", 0x100, 2);
    curve(&mut data, 0x50, "ptxu_Dampening:m_xyzMaxKFP", 0, 0);
    put(&mut data, 0x120, &0.5f32.to_le_bytes());
    put(&mut data, 0x130, &7f32.to_le_bytes());
    let b = behaviour(data).unwrap();
    assert_eq!(b.class, Some("ptxu_Dampening"));
    assert_eq!(b.keyframes.iter().map(|k| k.keys.len()).collect::<Vec<_>>(), [2, 0]);
    assert_eq!((b.keyframes[0].keys[1].time, b.keyframes[0].keys[1].value[0]), (0.5, 7.0));
}

#[test]
fn what_lies_behind_a_behaviour_without_curves_is_not_taken_for_one() {
    // The name's hash where a curve would have it, but pointers in place of the numbers of points.
    let mut data = vec![0; 0x200];
    curve(&mut data, 0x10, "ptxu_Acceleration:m_xyzMinKFP", 0x100, 1);
    put(&mut data, 0x18, &(BASE + 0x4360).to_le_bytes());
    let b = behaviour(data).unwrap();
    assert!(b.class.is_none() && b.keyframes.is_empty());
    assert!(behaviour(vec![0; 0x10]).unwrap().keyframes.is_empty(), "the last of the file");
}

#[test]
fn points_outside_the_file_are_an_error() {
    let mut data = vec![0; 0x100];
    curve(&mut data, 0x10, "ptxu_MatrixWeight:m_mtxWeightKFP", 0xF0, 1);
    assert!(behaviour(data).is_err());
}

#[test]
fn a_place_with_one_size_is_a_ball() {
    let size = |value: [f32; 4]| {
        let keys = vec![Key { time: 0.0, value }];
        let name = "ptxCreationDomain:m_sizeOuterKFP".into();
        shape(&[KeyframeList { name, field: 0, keys_ptr: 0, capacity: 1, keys }], "Creation")
    };
    assert_eq!(size([2.0, 0.0, 0.0, 0.0]), Some(1));
    assert_eq!(size([2.0, 0.0, 2.0, 0.0]), Some(0));
    assert_eq!(shape(&[], "Creation"), None);
}

#[test]
fn a_file_that_leads_to_too_much_is_refused() {
    let res = Resource { version: 0, system: vec![0; 0x100], graphics: Vec::new() };
    let reader = Reader { res: &res, left: Cell::new(3) };
    assert!(reader.charge(2).is_ok() && reader.charge(2).is_err());
}

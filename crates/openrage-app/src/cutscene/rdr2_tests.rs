use rage_formats::clip::{Animation, BoneTrack};

use super::*;

fn animation(track: u8, x: f32) -> Animation {
    let track = BoneTrack { bone: 9, track, ..BoneTrack::default() };
    Animation::from_frames(2, 1.0, vec![track], vec![vec![[x, 0.0, 0.0, 0.0]; 2]])
}

fn clip(name: &str, animations: &[usize], seconds: f32) -> Clip {
    let part = |&animation: &usize| ClipPart { animation, start: 0.0, end: seconds, rate: 1.0 };
    Clip { name: name.into(), parts: animations.iter().map(part).collect(), sequential: animations.len() > 1 }
}

fn cutscene() -> ClipDictionary {
    ClipDictionary {
        clips: vec![
            clip("cs_dave_dual_abc_p1_shot_1", &[0], 2.0),
            clip("cs_dave_dual_abc_p1_shot_2", &[1, 0], 1.0),
            clip("cs_dave_face_abc_p1_shot_1", &[2], 2.0),
            clip("exportcamera_abc_p1_shot_1", &[0], 2.0),
            clip("exportcamera_abc_p1_shot_2", &[0], 3.0),
            clip("exportcamera_abc_p1_shot_10", &[0], 1.0),
            clip("p_jug01x^1_abc_p1_shot_2", &[1], 9.0),
        ],
        animations: vec![animation(0, 1.0), animation(0, 2.0), animation(25, 0.5)],
    }
}

#[test]
fn sections_are_what_the_camera_clips_are_called() {
    let sections = |names: &[&str]| rdr2_sections(names.iter().copied());
    let two = sections(&["exportcamera_a_shot_10", "exportcamera_a_shot_2", "cs_dave_dual_a_shot_2"]);
    assert_eq!(two, ["_a_shot_2", "_a_shot_10"]);
    assert_eq!(sections(&["exportcamera", "wagon02x"]), [""]);
    // GTA V's sections are files of their own.
    assert!(sections(&["exportcamera-0", "get_in"]).is_empty());
    let clip = rdr2_clip("P_Jug01x^1_a_shot_2", &two).unwrap();
    assert_eq!((clip.model(), clip.object.as_str(), clip.section), ("p_jug01x", "p_jug01x^1", "_a_shot_2"));
    let whole = [String::new()];
    let face = rdr2_clip("p_c_horse_01^12_face", &whole).unwrap();
    assert!(face.face && face.model() == "p_c_horse_01");
    assert_eq!(rdr2_clip("exportcamera", &whole), None);
    assert_eq!(rdr2_clip("cs_dave_dual_b_shot_1", &two), None);
}

#[test]
fn sections_play_one_after_the_other_and_objects_are_away_from_those_without_them() {
    let scene = rdr2_scene(cutscene()).unwrap();
    assert_eq!(scene.cutscene.duration, 6.0);
    let names: Vec<&str> = scene.cutscene.actors.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["cs_dave", "p_jug01x"]);
    assert_eq!(camera_clip(&scene.dict).map(|c| scene.dict.clips[c].duration()), Some(6.0));
    let playing = |actor: usize, time: f32| {
        let clip = &scene.dict.clips[scene.clips[actor].unwrap()];
        assert!((clip.duration() - 6.0).abs() < 1e-4, "{}", clip.duration());
        clip.part_at(time).unwrap().1.animation
    };
    // Dave: 2 s, then 1 + 1 s of the 3 s, then away (3 is the animation without tracks).
    assert_eq!([0.5, 2.5, 3.5, 4.5, 5.5].map(|t| playing(0, t)), [0, 1, 0, 3, 3]);
    assert_eq!([0.5, 2.5, 4.9, 5.5].map(|t| playing(1, t)), [3, 1, 1, 3]);
    assert!(scene.dict.animations[3].tracks.is_empty());
}

#[test]
fn a_face_has_the_values_of_its_own_clip() {
    let scene = rdr2_scene(cutscene()).unwrap();
    assert_eq!(scene.faces[1], None);
    let face = &scene.dict.clips[scene.faces[0].unwrap()];
    assert_eq!(face_controls(&scene.dict, face, 1.0).get(&(9, 25)), Some(&[0.5, 0.0, 0.0, 0.0]));
    assert!(face_controls(&scene.dict, face, 3.0).is_empty());
}

#[test]
fn a_dictionary_without_a_camera_is_no_scene() {
    let mut dict = cutscene();
    dict.clips.retain(|c| !c.name.starts_with("exportcamera"));
    assert!(rdr2_scene(dict).is_none());
}

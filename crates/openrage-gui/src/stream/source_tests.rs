//! The stream with sources that stand in for a game's map: what is asked for
//! as the camera moves, what is dropped, and when the thread stops.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use openrage_app::models::LoadedModel;
use openrage_app::world::NearField;

use super::tests::{at, plain_preview};
use super::*;

/// Models standing in a line on the x axis; those within `radius` of the camera are shown.
struct Line {
    places: Vec<(u32, f32)>,
    radius: f32,
    unreadable: HashSet<u32>,
    loads: Arc<Mutex<Vec<Vec<u32>>>>,
    /// The levels of detail it was told to show.
    levels: Arc<Mutex<Vec<Levels>>>,
    /// Set when the thread that owns it has ended.
    ended: Arc<AtomicBool>,
}

impl Line {
    fn new(places: &[(u32, f32)]) -> Self {
        Self {
            places: places.to_vec(),
            radius: 100.0,
            unreadable: HashSet::new(),
            loads: Arc::default(),
            levels: Arc::default(),
            ended: Arc::default(),
        }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        self.ended.store(true, Ordering::SeqCst);
    }
}

impl Source for Line {
    fn step(&self) -> f32 {
        self.radius / 4.0
    }

    fn kept(&self) -> usize {
        1
    }

    fn plan(&mut self, (eye, _): &From, loaded: &dyn Fn(u32) -> bool, failed: &dyn Fn(u32) -> bool) -> Plan {
        let mut plan = Plan::default();
        for &(m, x) in self.places.iter().filter(|(_, x)| (x - eye[0]).abs() <= self.radius) {
            if loaded(m) {
                plan.draw.entry(m).or_default().push(at(x, 0.0, 0.0));
            } else if !failed(m) {
                plan.wanted.push(m);
            }
        }
        plan
    }

    fn load(&self, models: &[u32]) -> Vec<(u32, Arc<ModelPreview>)> {
        self.loads.lock().unwrap().push(models.to_vec());
        models.iter().filter(|m| !self.unreadable.contains(m)).map(|m| (*m, plain_preview())).collect()
    }

    fn set_levels(&mut self, levels: Levels) {
        self.levels.lock().unwrap().push(levels);
    }
}

fn from(x: f32) -> From {
    ([x, 0.0, 0.0], 1.0)
}

#[test]
fn the_first_round_asks_for_what_is_near_and_the_next_draws_it() {
    let mut line = Line::new(&[(1, 10.0), (2, 50.0), (3, 500.0)]);
    let mut worker = Worker::new(HashMap::new());
    let (drawn, next) = worker.plan(&mut line, &from(0.0));
    assert!(drawn.is_empty());
    assert_eq!(next, Next { wanted: vec![1, 2], better: Vec::new(), more: true });
    worker.load(&line, &next);
    let (drawn, next) = worker.plan(&mut line, &from(0.0));
    assert_eq!(drawn.len(), 2);
    assert_eq!(next, Next::default(), "nothing more to load");
    assert_eq!(*line.loads.lock().unwrap(), [vec![1, 2]]);
}

#[test]
fn a_model_that_cannot_be_read_is_not_asked_for_again() {
    let mut line = Line::new(&[(1, 10.0)]);
    line.unreadable.insert(1);
    let mut worker = Worker::new(HashMap::new());
    let (_, next) = worker.plan(&mut line, &from(0.0));
    worker.load(&line, &next);
    let (drawn, next) = worker.plan(&mut line, &from(0.0));
    assert!(drawn.is_empty());
    assert!(!next.more && next.wanted.is_empty());
}

#[test]
fn what_is_left_behind_is_dropped_beyond_what_the_source_keeps() {
    let mut line = Line::new(&[(1, 0.0), (2, 10.0), (3, 1000.0)]);
    let mut worker = Worker::new(HashMap::from([(9, plain_preview())]));
    let (_, next) = worker.plan(&mut line, &from(0.0));
    worker.load(&line, &next);
    worker.plan(&mut line, &from(0.0));
    // Far away: models 1 and 2 are not drawn any more; the source keeps one of them.
    let (_, next) = worker.plan(&mut line, &from(1000.0));
    assert_eq!(next.wanted, [3]);
    worker.load(&line, &next);
    let mut kept: Vec<u32> = worker.models.keys().copied().collect();
    kept.sort_unstable();
    assert_eq!(kept.len(), 3, "one idle model, the new one and the far one: {kept:?}");
    assert!(kept.contains(&3) && kept.contains(&9), "{kept:?}");
}

#[test]
fn a_source_without_better_textures_wants_none() {
    let mut line = Line::new(&[(1, 1.0)]);
    let mut worker = Worker::new(HashMap::from([(1, plain_preview())]));
    let (drawn, next) = worker.plan(&mut line, &from(0.0));
    assert_eq!(drawn.len(), 1);
    assert!(next.better.is_empty() && !next.more, "a model close by is not sharpened");
}

#[test]
fn the_stream_moves_on_only_when_the_camera_moved_a_step_of_its_source() {
    let mut stream = Stream { wish: Arc::new((Mutex::new(Wish::default()), Condvar::new())), last: None, step: 25.0 };
    stream.look_from([0.0; 3], 1.0);
    stream.wish.0.lock().unwrap().from = None;
    stream.look_from([20.0, 10.0, 0.0], 1.0);
    assert_eq!(stream.wish.0.lock().unwrap().from, None, "within the step");
    stream.look_from([30.0, 0.0, 0.0], 1.0);
    assert_eq!(stream.wish.0.lock().unwrap().from, Some(([30.0, 0.0, 0.0], 1.0)));
}

/// Waits for the next picture of a stream.
fn next_picture(pictures: &mpsc::Receiver<(usize, bool)>) -> (usize, bool) {
    pictures.recv_timeout(Duration::from_secs(10)).expect("a picture")
}

fn wait_until(done: &AtomicBool) {
    for _ in 0..1000 {
        if done.load(Ordering::SeqCst) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the stream's thread did not end");
}

#[test]
fn a_stream_loads_around_the_camera_and_ends_when_dropped() {
    let line = Line::new(&[(1, 10.0), (2, 400.0)]);
    let (loads, ended) = (Arc::clone(&line.loads), Arc::clone(&line.ended));
    let (tx, pictures) = mpsc::channel();
    let tx = Mutex::new(tx);
    let mut stream =
        Stream::start(line, HashMap::new(), move |drawn, more| tx.lock().unwrap().send((drawn.len(), more)).is_ok());
    stream.look_from([0.0; 3], 1.0);
    assert_eq!(next_picture(&pictures), (0, true));
    assert_eq!(next_picture(&pictures), (1, false));
    stream.look_from([400.0, 0.0, 0.0], 1.0);
    assert_eq!(next_picture(&pictures), (0, true));
    assert_eq!(next_picture(&pictures), (1, false));
    assert_eq!(loads.lock().unwrap().iter().filter(|l| !l.is_empty()).count(), 2);
    drop(stream);
    wait_until(&ended);
}

#[test]
fn other_levels_of_detail_reach_the_source_and_ask_again_from_the_same_place() {
    let line = Line::new(&[(1, 10.0)]);
    let levels = Arc::clone(&line.levels);
    let (tx, pictures) = mpsc::channel();
    let tx = Mutex::new(tx);
    let mut stream =
        Stream::start(line, HashMap::new(), move |drawn, more| tx.lock().unwrap().send((drawn.len(), more)).is_ok());
    stream.set_levels(Levels::StandIns);
    stream.look_from([0.0; 3], 1.0);
    assert_eq!(next_picture(&pictures), (0, true));
    assert_eq!(next_picture(&pictures), (1, false));
    stream.set_levels(Levels::Detail);
    assert_eq!(next_picture(&pictures), (1, false), "a new round without the camera moving");
    assert_eq!(*levels.lock().unwrap(), [Levels::StandIns, Levels::Detail]);
}

#[test]
fn a_stream_stops_loading_when_its_pictures_are_not_wanted_any_more() {
    let line = Line::new(&[(1, 10.0)]);
    let (loads, ended) = (Arc::clone(&line.loads), Arc::clone(&line.ended));
    let mut stream = Stream::start(line, HashMap::new(), |_, _| false);
    stream.look_from([0.0; 3], 1.0);
    wait_until(&ended);
    assert!(loads.lock().unwrap().is_empty(), "the window was gone before anything was loaded");
}

/// A map of named objects; counts how often it is asked.
struct Named {
    objects: Vec<(&'static str, f32)>,
    asked: Arc<Mutex<usize>>,
    most: usize,
}

impl NearField for Named {
    fn objects_near(&mut self, centre: [f32; 3], radius: f32) -> Vec<(String, Mat4)> {
        *self.asked.lock().unwrap() += 1;
        let near = self.objects.iter().filter(|(_, x)| (x - centre[0]).abs() <= radius);
        near.map(|(name, x)| ((*name).to_owned(), at(*x, 0.0, 0.0))).collect()
    }

    fn load(&self, _names: &[String]) -> Vec<(String, LoadedModel)> {
        Vec::new()
    }

    fn is_ground(&self, name: &str) -> bool {
        name.starts_with("ground")
    }

    fn most(&self) -> usize {
        self.most
    }

    fn revision(&self) -> u64 {
        // Changes once it was asked three times.
        u64::from(*self.asked.lock().unwrap() >= 3)
    }
}

#[test]
fn around_the_camera_the_field_is_asked_again_when_its_revision_changes() {
    let (mut a, asked) = around(&[("near", 5.0)]);
    for _ in 0..2 {
        a.plan(&from(0.0), &|_| false, &|_| false);
    }
    assert_eq!(*asked.lock().unwrap(), 1);
    a.plan(&from(60.0), &|_| false, &|_| false);
    a.plan(&from(120.0), &|_| false, &|_| false);
    // The same place, but something was switched since.
    a.plan(&from(120.0), &|_| false, &|_| false);
    a.plan(&from(120.0), &|_| false, &|_| false);
    assert_eq!(*asked.lock().unwrap(), 4);
}

#[test]
fn around_the_camera_no_more_models_are_wanted_than_are_shown_at_most() {
    let asked = Arc::new(Mutex::new(0));
    let objects = vec![("far", 150.0), ("near", 5.0), ("middle", -60.0)];
    let mut a = Around::new(Box::new(Named { objects, asked, most: 2 }), 200.0);
    let near = a.plan(&from(0.0), &|_| false, &|_| false).wanted[0];
    let plan = a.plan(&from(0.0), &|m| m == near, &|_| false);
    let names: Vec<&str> = plan.wanted.iter().map(|m| a.names[*m as usize].as_str()).collect();
    assert_eq!((plan.draw.len(), names), (1, vec!["middle"]));
}

#[test]
fn around_the_camera_the_ground_is_wanted_before_what_stands_on_it() {
    let (mut a, _) = around(&[("near", 5.0), ("ground far", 150.0), ("ground near", 40.0)]);
    let plan = a.plan(&from(0.0), &|_| false, &|_| false);
    let names: Vec<&str> = plan.wanted.iter().map(|m| a.names[*m as usize].as_str()).collect();
    assert_eq!(names, ["ground near", "ground far", "near"]);
}

fn around(objects: &[(&'static str, f32)]) -> (Around, Arc<Mutex<usize>>) {
    let asked = Arc::new(Mutex::new(0));
    let named = Named { objects: objects.to_vec(), asked: Arc::clone(&asked), most: usize::MAX };
    (Around::new(Box::new(named), 200.0), asked)
}

#[test]
fn around_the_camera_the_nearest_models_are_wanted_first() {
    let (mut a, _) = around(&[("far", 150.0), ("near", 5.0), ("far", 190.0), ("middle", -60.0), ("away", 900.0)]);
    let plan = a.plan(&from(0.0), &|_| false, &|_| false);
    assert!(plan.draw.is_empty() && !plan.more);
    let names: Vec<&str> = plan.wanted.iter().map(|m| a.names[*m as usize].as_str()).collect();
    assert_eq!(names, ["near", "middle", "far"]);
    assert_eq!((a.step(), a.kept()), (50.0, 400));
}

#[test]
fn around_the_camera_loaded_models_are_drawn_at_all_their_places() {
    let (mut a, _) = around(&[("lamp", 5.0), ("lamp", 50.0), ("bench", 10.0), ("broken", 20.0)]);
    let first = a.plan(&from(0.0), &|_| false, &|_| false);
    let number = |name: &str| a.numbers[name];
    let (lamp, bench, broken) = (number("lamp"), number("bench"), number("broken"));
    assert_eq!(first.wanted.len(), 3);
    let plan = a.plan(&from(0.0), &|m| m == lamp, &|m| m == broken);
    assert_eq!(plan.wanted, [bench], "neither loaded nor failed");
    assert_eq!(plan.draw.len(), 1);
    assert_eq!(plan.draw[&lamp].len(), 2);
}

#[test]
fn the_map_is_asked_again_only_from_a_new_place() {
    let (mut a, asked) = around(&[("lamp", 5.0)]);
    a.plan(&from(0.0), &|_| false, &|_| false);
    a.plan(&from(0.0), &|_| true, &|_| false);
    assert_eq!(*asked.lock().unwrap(), 1, "more rounds from the same place");
    let plan = a.plan(&from(500.0), &|_| true, &|_| false);
    assert_eq!(*asked.lock().unwrap(), 2);
    assert!(plan.draw.is_empty(), "nothing stands there");
    let again = a.plan(&from(0.0), &|_| false, &|_| false);
    assert_eq!(again.wanted, [0], "a model keeps its number");
}

#[test]
fn around_the_camera_what_left_the_picture_stays_until_its_replacement_is_loaded() {
    let (mut a, _) = around(&[("lod", -260.0), ("detail", 150.0)]);
    a.plan(&from(-140.0), &|_| false, &|_| false);
    let lod = a.numbers["lod"];
    let settled = a.plan(&from(-140.0), &|m| m == lod, &|_| false);
    assert!(settled.wanted.is_empty() && settled.draw.contains_key(&lod));
    // A step on: the detail comes in and the stand-in goes, but the detail is not loaded yet.
    let waiting = a.plan(&from(-50.0), &|m| m == lod, &|_| false);
    let detail = a.numbers["detail"];
    assert_eq!((waiting.wanted, waiting.draw.contains_key(&lod)), (vec![detail], true));
    let replaced = a.plan(&from(-50.0), &|_| true, &|_| false);
    assert!(replaced.wanted.is_empty());
    assert_eq!(replaced.draw.keys().collect::<Vec<_>>(), [&detail], "the stand-in goes once the detail is there");
    // Far away, nothing of the old picture is held.
    let away = a.plan(&from(900.0), &|m| m == detail, &|_| false);
    assert!(away.draw.is_empty());
}

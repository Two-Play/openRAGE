//! An audio container in a small player of its own: its tracks (name hash, sample rate, codec, length), play,
//! pause, stop, previous and next, a position bar and the volume, three options and export as WAV.

use std::rc::Rc;

use rage_formats::awc::{Awc, Pcm};
use sound_ui::SOUND_END_MARGIN;

use crate::*;

type Shared = Rc<RefCell<State>>;

thread_local! {
    static OPEN: RefCell<Vec<(u64, SoundWindow, Shared)>> = const { RefCell::new(Vec::new()) };
    static NEXT_ID: Cell<u64> = const { Cell::new(0) };
    /// As last set in a window.
    static VOLUME: Cell<f32> = const { Cell::new(1.0) };
}

/// What one track of the list says.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Track {
    pub id: u32,
    pub sample_rate: u32,
    pub codec: String,
    pub secs: f32,
}

#[derive(Default)]
struct State {
    id: u64,
    vpath: String,
    awc: Option<Arc<Awc>>,
    tracks: Vec<Track>,
    /// The track that plays or is paused, and its sound once decoded.
    current: Option<usize>,
    pcm: Option<Arc<Pcm>>,
    output: Option<audio::Output>,
    /// Where playback starts, set by seeking while stopped.
    start: f32,
    /// Counts the tracks started: a sound decoded late does not replace that of a newer one.
    generation: u64,
    timer: slint::Timer,
}

impl State {
    fn total(&self) -> f32 {
        self.pcm.as_ref().map_or(0.0, |p| p.duration_secs()).max(0.001)
    }

    /// The output, unless it played to its end.
    fn running(&self) -> Option<&audio::Output> {
        self.output.as_ref().filter(|o| !o.finished())
    }

    fn position(&self) -> f32 {
        self.running().map_or(self.start, |o| o.position().as_secs_f32()).min(self.total())
    }

    /// Pauses a playing sound, resumes a paused one (from the start at its end) or starts it anew;
    /// `None` while the sound is not decoded yet.
    fn toggle(&mut self) -> Option<Result<(), String>> {
        let pcm = self.pcm.clone()?;
        let end = self.total() - SOUND_END_MARGIN;
        if let Some(o) = self.running() {
            if o.is_playing() {
                o.pause();
            } else {
                if o.position().as_secs_f32() >= end {
                    o.seek(Duration::ZERO);
                }
                o.resume();
            }
            return Some(Ok(()));
        }
        let start = if self.start >= end { 0.0 } else { self.start };
        let output = audio::Output::play(pcm, Duration::from_secs_f32(start)).map_err(|e| e.to_string());
        Some(output.map(|o| {
            o.set_volume(VOLUME.with(Cell::get));
            self.output = Some(o);
        }))
    }

    fn seek(&mut self, secs: f32) {
        let secs = secs.clamp(0.0, self.total());
        match self.running() {
            Some(o) => o.seek(Duration::from_secs_f32(secs)),
            None => self.start = secs,
        }
    }
}

/// The tracks of a container: one for a multi-channel stream, else one per sound.
pub(crate) fn tracks(awc: &Awc) -> Vec<Track> {
    let codec = |s: &rage_formats::awc::Sound| s.codec.name().replace("codec 7", "MPEG");
    let track = |s: &rage_formats::awc::Sound| Track {
        id: s.id,
        sample_rate: s.sample_rate,
        codec: codec(s),
        secs: s.duration_secs(),
    };
    match &awc.stream_format {
        Some(_) => awc.sounds.first().map(track).into_iter().collect(),
        None => awc.sounds.iter().map(track).collect(),
    }
}

/// The name a track is listed by: its name hash when asked for, else its place (the container's
/// name for a stream, which is one track).
pub(crate) fn track_name(track: &Track, index: usize, stream_of: Option<&str>, show_hash: bool) -> String {
    match (show_hash, stream_of) {
        (true, _) => format!("0x{:08X}", track.id),
        (false, Some(name)) => format!("{name} (stream)"),
        (false, None) => format!("Track {}", index + 1),
    }
}

/// "48,000 Hz".
pub(crate) fn rate(hz: u32) -> String {
    let (thousands, rest) = (hz / 1000, hz % 1000);
    if thousands == 0 { format!("{hz} Hz") } else { format!("{thousands},{rest:03} Hz") }
}

/// "19 tracks, 0:07" under the list.
pub(crate) fn summary(tracks: &[Track]) -> String {
    let total: f32 = tracks.iter().map(|t| t.secs).sum();
    let count = if tracks.len() == 1 { "1 track".to_owned() } else { format!("{} tracks", tracks.len()) };
    format!("{count}, {}", browser::seconds(total))
}

/// Opens the audio container at `vpath` in a player (or brings its player to the front).
pub(crate) fn open(ui: &AppWindow, vpath: &str) {
    let open =
        OPEN.with(|o| o.borrow().iter().find(|(.., s)| s.borrow().vpath == vpath).map(|(_, w, _)| w.clone_strong()));
    if let Some(win) = open {
        let _ = win.show();
        return;
    }
    // One sound at a time: the preview's stops.
    stop_sound(ui);
    let Ok(win) = SoundWindow::new() else { return };
    win.set_theme_mode(ui.get_theme_mode());
    accent::apply(&win);
    win.set_mono_font(ui.get_mono_font());
    win.set_heading(container_window::file_name(vpath).into());
    win.set_volume(VOLUME.with(Cell::get));
    let (autoplay, next, hash) = with_app(|a| {
        (a.cfg.track_autoplay.unwrap_or(true), a.cfg.track_next.unwrap_or(false), a.cfg.track_hash.unwrap_or(false))
    });
    win.set_autoplay(autoplay);
    win.set_play_next(next);
    win.set_show_hash(hash);
    win.set_loading(true);
    win.set_time("0:00.0 / 0:00.0".into());
    let id = NEXT_ID.with(|n| {
        n.set(n.get() + 1);
        n.get()
    });
    let state = Rc::new(RefCell::new(State { id, vpath: vpath.to_owned(), ..State::default() }));
    wire(ui, &win, &state);
    OPEN.with(|o| o.borrow_mut().push((id, win.clone_strong(), Rc::clone(&state))));
    if let Err(e) = win.show() {
        show_error(ui, format!("Cannot open the audio player: {e}"));
        forget(id);
        return;
    }
    let list = container_window::list(vpath);
    let weak = win.as_weak();
    std::thread::spawn(move || {
        let awc = list().and_then(|listing| match listing.location {
            Location::Audio { awc } => Ok(awc),
            _ => Err("This file is not an audio container.".to_owned()),
        });
        let _ = weak.upgrade_in_event_loop(move |win| loaded(&win, id, awc));
    });
}

/// The state of the window `id`, while it is open.
fn state_of(id: u64) -> Option<Shared> {
    OPEN.with(|o| o.borrow().iter().find(|(i, ..)| *i == id).map(|(.., s)| Rc::clone(s)))
}

/// The container is read (or could not be).
fn loaded(win: &SoundWindow, id: u64, awc: Result<Arc<Awc>, String>) {
    let Some(state) = state_of(id) else { return };
    win.set_loading(false);
    match awc {
        Ok(awc) => {
            {
                let mut s = state.borrow_mut();
                s.tracks = tracks(&awc);
                s.awc = Some(awc);
            }
            show_tracks(win, &state);
            let any = !state.borrow().tracks.is_empty();
            if any {
                win.set_picked(0);
                if win.get_autoplay() {
                    play_track(win, &state, 0);
                }
            }
        }
        Err(e) => win.set_error(e.into()),
    }
}

fn show_tracks(win: &SoundWindow, state: &Shared) {
    let s = state.borrow();
    let stream = s.awc.as_ref().is_some_and(|a| a.stream_format.is_some()).then(|| container_window::stem(&s.vpath));
    let rows: Vec<TrackRow> = s
        .tracks
        .iter()
        .enumerate()
        .map(|(i, t)| TrackRow {
            name: track_name(t, i, stream.as_deref(), win.get_show_hash()).into(),
            rate: rate(t.sample_rate).into(),
            codec: t.codec.as_str().into(),
            length: browser::seconds(t.secs).into(),
        })
        .collect();
    win.set_summary(summary(&s.tracks).into());
    win.set_tracks(ModelRc::new(VecModel::from(rows)));
}

/// Decodes the track at `index` and plays it from the start.
fn play_track(win: &SoundWindow, state: &Shared, index: usize) {
    let (awc, generation, id) = {
        let mut s = state.borrow_mut();
        let Some(awc) = s.awc.clone() else { return };
        if index >= s.tracks.len() {
            return;
        }
        s.generation += 1;
        s.current = Some(index);
        s.pcm = None;
        s.output = None;
        s.start = 0.0;
        (awc, s.generation, s.id)
    };
    win.set_picked(index as i32);
    win.set_current(index as i32);
    win.set_status(SharedString::new());
    refresh(win, state);
    let weak = win.as_weak();
    std::thread::spawn(move || {
        let pcm = if awc.stream_format.is_some() { awc.decode_stream() } else { awc.decode_sound(index) };
        let pcm = pcm.map_err(|e| e.to_string());
        let _ = weak.upgrade_in_event_loop(move |win| {
            let Some(state) = state_of(id) else { return };
            if state.borrow().generation != generation {
                return;
            }
            match pcm {
                Ok(pcm) => {
                    state.borrow_mut().pcm = Some(Arc::new(pcm));
                    toggle(&win, &state);
                }
                Err(e) => win.set_status(failed(format!("Cannot play track {}: {e}", index + 1)).into()),
            }
        });
    });
}

/// Plays, pauses or resumes the current track; without one, plays the picked track.
fn toggle(win: &SoundWindow, state: &Shared) {
    let current = state.borrow().current;
    if current.is_none() {
        let picked = usize::try_from(win.get_picked()).unwrap_or(0);
        play_track(win, state, picked);
        return;
    }
    let Some(played) = state.borrow_mut().toggle() else { return };
    if let Err(e) = played {
        win.set_status(failed(format!("Cannot play audio: {e}")).into());
        return;
    }
    let (weak, id) = (win.as_weak(), state.borrow().id);
    state.borrow().timer.start(slint::TimerMode::Repeated, Duration::from_millis(50), move || {
        if let (Some(win), Some(state)) = (weak.upgrade(), state_of(id)) {
            refresh(&win, &state);
        }
    });
    refresh(win, state);
}

/// Shows where the track is; at its end, goes on with the next one when asked to.
fn refresh(win: &SoundWindow, state: &Shared) {
    let next = {
        let mut s = state.borrow_mut();
        let mut next = None;
        if s.output.as_ref().is_some_and(audio::Output::finished) {
            s.output = None;
            s.start = 0.0;
            let following = s.current.map_or(0, |c| c + 1);
            if win.get_play_next() && following < s.tracks.len() {
                next = Some(following);
            }
        }
        let playing = s.running().is_some_and(audio::Output::is_playing);
        if !playing {
            s.timer.stop();
        }
        let (position, total) = (s.position(), s.total());
        let known = s.pcm.is_some();
        win.set_playing(playing);
        win.set_paused(!playing && s.running().is_some());
        win.set_position(if known { position / total } else { 0.0 });
        let total = if known { total } else { s.current.and_then(|c| s.tracks.get(c)).map_or(0.0, |t| t.secs) };
        win.set_time(format!("{} / {}", browser::seconds(position), browser::seconds(total)).into());
        next
    };
    if let Some(next) = next {
        // Outside this timer tick.
        let (weak, id) = (win.as_weak(), state.borrow().id);
        slint::Timer::single_shot(Duration::ZERO, move || {
            if let (Some(win), Some(state)) = (weak.upgrade(), state_of(id)) {
                play_track(&win, &state, next);
            }
        });
    }
}

/// Plays the track `delta` places from the current one (or the picked one).
fn step(win: &SoundWindow, state: &Shared, delta: i32) {
    let (from, count) = {
        let s = state.borrow();
        (s.current.map_or(win.get_picked(), |c| c as i32), s.tracks.len() as i32)
    };
    if count == 0 {
        return;
    }
    let target = (from.max(0) + delta).clamp(0, count - 1);
    play_track(win, state, target as usize);
}

fn stop(win: &SoundWindow, state: &Shared) {
    {
        let mut s = state.borrow_mut();
        s.output = None;
        s.start = 0.0;
    }
    refresh(win, state);
}

/// Saves all tracks (or the picked one) as WAV files into a folder the user chooses.
fn export(win: &SoundWindow, state: &Shared, all: bool) {
    let Some((awc, vpath)) = state.borrow().awc.clone().map(|a| (a, state.borrow().vpath.clone())) else { return };
    let picked = usize::try_from(win.get_picked()).ok();
    if !all && picked.is_none() {
        return;
    }
    let weak = win.as_weak();
    std::thread::spawn(move || {
        let Some(out) = rfd::FileDialog::new().set_title("Save WAV files to folder").pick_folder() else { return };
        let msg = write_sounds(&awc, if all { None } else { picked }, &out, &container_window::stem(&vpath));
        let _ = weak.upgrade_in_event_loop(move |win| win.set_status(msg.into()));
    });
}

fn wire(ui: &AppWindow, win: &SoundWindow, state: &Shared) {
    let with = |f: fn(&SoundWindow, &Shared)| {
        let (weak, state) = (win.as_weak(), Rc::downgrade(state));
        move || {
            if let (Some(win), Some(state)) = (weak.upgrade(), state.upgrade()) {
                f(&win, &state);
            }
        }
    };
    let with_int = |f: fn(&SoundWindow, &Shared, i32)| {
        let (weak, state) = (win.as_weak(), Rc::downgrade(state));
        move |n: i32| {
            if let (Some(win), Some(state)) = (weak.upgrade(), state.upgrade()) {
                f(&win, &state, n);
            }
        }
    };
    let weak = win.as_weak();
    win.on_pick(move |row| {
        if let Some(win) = weak.upgrade() {
            win.set_picked(row);
        }
    });
    win.on_play_track(with_int(|win, state, row| {
        if let Ok(row) = usize::try_from(row) {
            play_track(win, state, row);
        }
    }));
    win.on_step(with_int(step));
    win.on_toggle(with(toggle));
    win.on_stop(with(stop));
    let (weak, shared) = (win.as_weak(), Rc::downgrade(state));
    win.on_seek(move |fraction| {
        if let (Some(win), Some(state)) = (weak.upgrade(), shared.upgrade()) {
            {
                let mut s = state.borrow_mut();
                let secs = s.total() * fraction.clamp(0.0, 1.0);
                s.seek(secs);
            }
            refresh(&win, &state);
        }
    });
    win.on_volume_changed(with(|win, state| {
        VOLUME.with(|v| v.set(win.get_volume()));
        if let Some(o) = &state.borrow().output {
            o.set_volume(win.get_volume());
        }
    }));
    let main = ui.as_weak();
    win.on_options_changed({
        let (weak, shared) = (win.as_weak(), Rc::downgrade(state));
        move || {
            let (Some(win), Some(state)) = (weak.upgrade(), shared.upgrade()) else { return };
            with_app(|a| {
                a.cfg.track_autoplay = Some(win.get_autoplay());
                a.cfg.track_next = Some(win.get_play_next());
                a.cfg.track_hash = Some(win.get_show_hash());
            });
            with_ui(&main, save_settings);
            show_tracks(&win, &state);
        }
    });
    win.on_export_all(with(|win, state| export(win, state, true)));
    win.on_export_selected(with(|win, state| export(win, state, false)));
    let id = state.borrow().id;
    win.on_close_window(move || forget(id));
    win.window().on_close_requested(move || {
        forget(id);
        slint::CloseRequestResponse::HideWindow
    });
}

/// Closes a window: its sound stops.
fn forget(id: u64) {
    let gone = OPEN.with(|o| {
        let mut open = o.borrow_mut();
        open.iter().position(|(i, ..)| *i == id).map(|i| open.remove(i))
    });
    if let Some((_, win, state)) = gone {
        let _ = win.hide();
        {
            let mut s = state.borrow_mut();
            s.timer.stop();
            s.output = None;
            s.generation += 1;
        }
        // The callbacks of the window may be running.
        slint::Timer::single_shot(Duration::ZERO, move || drop((win, state)));
    }
}

pub(crate) fn set_theme(mode: i32) {
    OPEN.with(|o| o.borrow().iter().for_each(|(_, w, _)| w.set_theme_mode(mode)));
}

pub(crate) fn set_accent() {
    OPEN.with(|o| o.borrow().iter().for_each(|(_, w, _)| accent::apply(w)));
}

/// The newest window (for debug snapshots).
#[cfg(debug_assertions)]
pub(crate) fn newest() -> Option<SoundWindow> {
    OPEN.with(|o| o.borrow().last().map(|(_, w, _)| w.clone_strong()))
}

#[cfg(test)]
mod tests;

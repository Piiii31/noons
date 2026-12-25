//! Talking to Noon. While the person holds the keys, or after the microphone button, Noon records,
//! and the window gets what they said as text. The sound is only in memory, and stays on this
//! computer. Who wants the system's own voice typing instead has it behind the same button.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};
use flow_app::voice::{add, ready, size, Hearing, LONGEST};
use flow_app::{reach, Settings};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::launch::MAIN;
use crate::overlay;

/// Shorter than this is a key that was only touched, and no reason to say anything.
const TOUCHED: Duration = Duration::from_millis(600);
/// The model takes more than a gigabyte of memory, so it is put away after this.
const REST: Duration = Duration::from_secs(5 * 60);

/// What the window is told.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum Told {
    Hearing,
    Writing,
    /// `front`: the app that was in front, when that was not Noon.
    Heard {
        text: String,
        front: Option<String>,
    },
    Failed {
        why: String,
    },
    /// It is over, and there is nothing to say.
    Idle,
    /// They want to speak, and the speech model is not here.
    Missing,
    Adding {
        have: u64,
        of: u64,
    },
    Added,
}

pub struct Voice {
    data: PathBuf,
    hearing: Hearing,
    /// Ends the recording. True keeps what was said.
    recording: Mutex<Option<Sender<bool>>>,
    /// Breaks the download off.
    adding: Mutex<Option<Arc<AtomicBool>>>,
    /// Why the keys do nothing.
    deaf: Mutex<Option<String>>,
}

/// How it stands with talking to Noon.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceState {
    ready: bool,
    adding: bool,
    /// How many bytes are downloaded. Nothing where the speech model does not run.
    size: Option<u64>,
    /// Why the keys do nothing.
    deaf: Option<String>,
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Voice {
    pub fn new(data: PathBuf) -> Self {
        Self {
            data,
            hearing: Hearing::default(),
            recording: Mutex::default(),
            adding: Mutex::default(),
            deaf: Mutex::default(),
        }
    }
}

fn tell(app: &AppHandle, told: Told) {
    let _ = app.emit_to(MAIN, "voice", told);
}

fn noon_in_front(app: &AppHandle) -> bool {
    let window = app.get_webview_window(MAIN);
    window.is_some_and(|window| window.is_focused().unwrap_or(false))
}

/// The keys, wherever the person is: held they record, and let go they end it.
pub fn keys_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _, event| match event.state {
            ShortcutState::Pressed => begin(app),
            ShortcutState::Released => end(app, true),
        })
        .build()
}

/// Takes the keys that the settings name, and lets go of others. Without the speech model none is
/// taken from other programs.
pub fn take_keys(app: &AppHandle) {
    let voice = app.state::<Voice>();
    let keys = Settings::load(&voice.data).voice_keys;
    let shortcuts = app.global_shortcut();
    let _ = shortcuts.unregister_all();
    let deaf = if keys.is_empty() || !ready(&voice.data) {
        None
    } else if !reach::has_mouse() {
        Some("Wayland gives no program keys of its own. Use the microphone button.".into())
    } else {
        let taken = shortcuts.register(keys.as_str());
        taken
            .err()
            .map(|_| format!("Another program has {keys}. Choose other keys."))
    };
    *lock(&voice.deaf) = deaf;
}

fn begin(app: &AppHandle) {
    let voice = app.state::<Voice>();
    if !ready(&voice.data) {
        return tell(app, Told::Missing);
    }
    let mut recording = lock(&voice.recording);
    if recording.is_some() {
        return;
    }
    let (sender, ended) = channel();
    *recording = Some(sender);
    drop(recording);
    let app = app.clone();
    std::thread::spawn(move || {
        let away = !noon_in_front(&app);
        let told = listened(&app, away, &ended).unwrap_or_else(|why| Told::Failed { why });
        if away {
            match &told {
                Told::Heard { text, .. } => overlay::says(&app, "Noon heard", text),
                Told::Failed { why } => overlay::says(&app, "Noon did not hear you", why),
                _ => overlay::seen(&app),
            }
        }
        tell(&app, told);
        std::thread::sleep(REST);
        app.state::<Voice>().hearing.rest(REST);
    });
}

fn end(app: &AppHandle, keep: bool) {
    if let Some(ends) = lock(&app.state::<Voice>().recording).take() {
        let _ = ends.send(keep);
    }
}

/// Records until it is ended, and gives what was said.
fn listened(app: &AppHandle, away: bool, ended: &Receiver<bool>) -> Result<Told, String> {
    let voice = app.state::<Voice>();
    let (sound, kept) = std::thread::scope(|all| {
        // It takes a second, in which they already speak. What fails is said when it is needed.
        all.spawn(|| voice.hearing.wake(&voice.data));
        let recorded = record(ended, || {
            tell(app, Told::Hearing);
            if away {
                overlay::says(
                    app,
                    "Listening",
                    "Let go of the keys when you have said it.",
                );
            }
        });
        // However it ended, the next one can begin.
        lock(&voice.recording).take();
        recorded
    })?;
    if !kept {
        return Ok(Told::Idle);
    }
    tell(app, Told::Writing);
    let front = away.then(reach::in_front).flatten();
    let text = (voice.hearing).text(&voice.data, &sound.samples, sound.channels, sound.rate)?;
    if !text.is_empty() {
        return Ok(Told::Heard { text, front });
    }
    if sound.long() < TOUCHED {
        return Ok(Told::Idle);
    }
    Err("Nothing was heard. Look whether the microphone is on, and whether this computer lets Noon use it.".into())
}

#[derive(Default)]
struct Sound {
    samples: Vec<f32>,
    channels: u16,
    rate: u32,
}

impl Sound {
    fn long(&self) -> Duration {
        let each = f64::from(self.rate.max(1)) * f64::from(self.channels.max(1));
        Duration::from_secs_f64(self.samples.len() as f64 / each)
    }
}

/// What the microphone hears until `ended`, and whether it is kept. `begins` is called once it does.
fn record(ended: &Receiver<bool>, begins: impl FnOnce()) -> Result<(Sound, bool), String> {
    let no = |e: cpal::Error| format!("The microphone cannot be used: {e}");
    let microphone = cpal::default_host().default_input_device();
    let microphone = microphone.ok_or("There is no microphone on this computer.")?;
    let how = microphone.default_input_config().map_err(no)?;
    let (samples, broke) = (Arc::<Mutex<Vec<f32>>>::default(), Arc::default());
    let stream = match how.sample_format() {
        SampleFormat::I16 => opened::<i16>(&microphone, how.config(), &samples, &broke),
        SampleFormat::I32 => opened::<i32>(&microphone, how.config(), &samples, &broke),
        SampleFormat::U8 => opened::<u8>(&microphone, how.config(), &samples, &broke),
        // The one Windows and the Mac have, and one that others say no to.
        _ => opened::<f32>(&microphone, how.config(), &samples, &broke),
    };
    let stream = stream.map_err(no)?;
    stream.play().map_err(no)?;
    begins();
    let began = Instant::now();
    let kept = loop {
        match ended.recv_timeout(Duration::from_millis(100)) {
            Ok(keep) => break keep,
            Err(RecvTimeoutError::Disconnected) => break false,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if let Some(e) = lock(&broke).take() {
            return Err(no(e));
        }
        if began.elapsed() > LONGEST {
            break true;
        }
    };
    drop(stream);
    let sound = Sound {
        samples: std::mem::take(&mut lock(&samples)),
        channels: how.channels(),
        rate: how.sample_rate(),
    };
    Ok((sound, kept))
}

fn opened<T: SizedSample>(
    microphone: &cpal::Device,
    how: cpal::StreamConfig,
    samples: &Arc<Mutex<Vec<f32>>>,
    broke: &Arc<Mutex<Option<cpal::Error>>>,
) -> Result<cpal::Stream, cpal::Error>
where
    f32: FromSample<T>,
{
    let (samples, broke) = (samples.clone(), broke.clone());
    let hears = move |part: &[T], _: &cpal::InputCallbackInfo| {
        lock(&samples).extend(part.iter().map(|one| one.to_sample::<f32>()));
    };
    microphone.build_input_stream(how, hears, move |e| *lock(&broke) = Some(e), None)
}

#[tauri::command]
pub fn voice_state(voice: State<'_, Voice>) -> VoiceState {
    VoiceState {
        ready: ready(&voice.data),
        adding: lock(&voice.adding).is_some(),
        size: size(),
        deaf: lock(&voice.deaf).clone(),
    }
}

/// The microphone button.
#[tauri::command]
pub fn voice_start(app: AppHandle) {
    begin(&app);
}

#[tauri::command]
pub fn voice_end(app: AppHandle, keep: bool) {
    end(&app, keep);
}

/// Gets the speech model. The person has said yes to it.
#[tauri::command]
pub fn voice_add(app: AppHandle) {
    let voice = app.state::<Voice>();
    let mut adding = lock(&voice.adding);
    if adding.is_some() {
        return;
    }
    let stop = Arc::new(AtomicBool::new(false));
    *adding = Some(stop.clone());
    drop(adding);
    let app = app.clone();
    std::thread::spawn(move || {
        let voice = app.state::<Voice>();
        let last = std::cell::Cell::new(0);
        let got = add(&voice.data, &stop, &|have, of| {
            // Each hundredth is enough.
            if have * 100 / of.max(1) != last.replace(have * 100 / of.max(1)) {
                tell(&app, Told::Adding { have, of });
            }
        });
        lock(&voice.adding).take();
        tell(
            &app,
            match got {
                Ok(()) => {
                    take_keys(&app);
                    Told::Added
                }
                Err(_) if stop.load(Ordering::Relaxed) => Told::Idle,
                Err(why) => Told::Failed { why },
            },
        );
    });
}

#[tauri::command]
pub fn voice_stop_adding(voice: State<'_, Voice>) {
    if let Some(stop) = &*lock(&voice.adding) {
        stop.store(true, Ordering::Relaxed);
    }
}

/// Deletes the speech model.
#[tauri::command]
pub fn voice_remove(app: AppHandle) -> Result<(), String> {
    let voice = app.state::<Voice>();
    voice.hearing.remove(&voice.data)?;
    take_keys(&app);
    Ok(())
}

/// One key going down or coming up.
#[derive(Clone, Copy)]
// Only Windows reads a key; elsewhere there is nothing to press it with.
#[cfg_attr(not(windows), allow(dead_code))]
struct Key {
    code: u16,
    up: bool,
}

/// Windows and H together open voice typing.
fn win_h() -> [Key; 4] {
    const WINDOWS: u16 = 0x5B;
    const H: u16 = 0x48;
    let key = |code, up| Key { code, up };
    [
        key(WINDOWS, false),
        key(H, false),
        key(H, true),
        key(WINDOWS, true),
    ]
}

#[tauri::command]
pub fn voice_typing() -> Result<(), String> {
    press(win_h())
}

#[cfg(windows)]
fn press(keys: [Key; 4]) -> Result<(), String> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    };

    let inputs = keys.map(|key| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key.code,
                wScan: 0,
                dwFlags: if key.up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    });
    // SAFETY: `inputs` holds the four events it says it does, each the size given.
    let sent = unsafe { SendInput(4, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
    match sent {
        4 => Ok(()),
        _ => Err("Windows did not open voice typing. Press Win+H yourself.".into()),
    }
}

#[cfg(not(windows))]
fn press(_keys: [Key; 4]) -> Result<(), String> {
    Err("Voice typing is only offered on Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Records nothing that is kept: only whether sound comes in, and how much.
    #[test]
    #[ignore = "opens the microphone"]
    fn the_real_microphone_gives_sound() {
        let (ends, ended) = channel();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(1));
            ends.send(true).unwrap();
        });
        let (sound, kept) = record(&ended, || ()).unwrap();
        println!("{:?} at {} x{}", sound.long(), sound.rate, sound.channels);
        assert!(kept && sound.long() > Duration::from_millis(500));
    }

    #[test]
    fn the_keys_people_can_choose_are_keys() {
        use tauri_plugin_global_shortcut::Shortcut;
        let list = include_str!("../../src/flow/voice.ts");
        let keys = list.split('"');
        let keys = keys
            .filter(|part| part.contains('+') && part.is_ascii() && !part.contains([' ', '\n']));
        let keys: Vec<&str> = keys.collect();
        assert!(keys.contains(&Settings::default().voice_keys.as_str()));
        for one in keys {
            assert!(one.parse::<Shortcut>().is_ok(), "{one}");
        }
    }

    #[test]
    fn presses_and_releases_windows_and_h() {
        let strokes: Vec<(u16, bool)> = win_h().iter().map(|k| (k.code, k.up)).collect();
        assert_eq!(
            strokes,
            [(0x5B, false), (0x48, false), (0x48, true), (0x5B, true)]
        );
    }
}

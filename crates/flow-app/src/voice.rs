//! Talking to Noon. What somebody says becomes text on this computer: no sound is sent anywhere or
//! written to disk. The speech model is large, so it is got only when the person says so.

use std::fs::{self, File};
use std::io::{self, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::reach::install::{download, file_name, gone, keep_checked, unpack, unpack_tar, Pinned};

mod ears;

use ears::{Ears, RATE};

/// The engine for each system and chip, and the model: the addresses, sizes and checksums.
const FILES: &str = include_str!("../voice/files.json");
/// Changes with the files, so that a new model never stands beside parts of an old one.
const MODEL: &str = "parakeet-v3-14bad591";
/// Quieter than this for 30 ms is silence. Speech is far louder at any microphone.
const SILENCE: f32 = -55.0;
/// Shorter than this is a key that was only touched.
const LEAST: Duration = Duration::from_millis(300);
/// shortcut: two minutes at one time, more needs the sound cut where somebody pauses.
pub const LONGEST: Duration = Duration::from_secs(120);

#[derive(serde::Deserialize)]
struct Files {
    engine: std::collections::BTreeMap<String, Pinned>,
    model: Vec<Pinned>,
}

fn files() -> Files {
    serde_json::from_str(FILES).expect("the list of files ships with Noon")
}

fn engine() -> Option<Pinned> {
    let here = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    files().engine.remove(&here)
}

/// What is to be downloaded, in bytes. Nothing where the engine is not made for this computer.
pub fn size() -> Option<u64> {
    let model: u64 = files().model.iter().map(|(_, bytes, _)| bytes).sum();
    engine().map(|(_, bytes, _)| bytes + model)
}

fn home(data: &Path) -> PathBuf {
    data.join("voice")
}

fn model(data: &Path) -> PathBuf {
    home(data).join(MODEL)
}

/// The engine has a folder of its own: Windows deletes no library that is loaded, so it can stay
/// when the model goes.
fn library(data: &Path) -> Option<PathBuf> {
    let (url, ..) = engine()?;
    let inside = inside(&url);
    let folder = inside.split('/').next()?;
    Some(home(data).join(folder).join(file_name(&inside)))
}

pub fn ready(data: &Path) -> bool {
    model(data).is_dir() && library(data).is_some_and(|file| file.is_file())
}

/// Where the engine lies in its archive.
fn inside(url: &str) -> String {
    let archive = file_name(url);
    let name = ["zip", "tgz"]
        .iter()
        .find_map(|end| archive.strip_suffix(&format!(".{end}")))
        .unwrap_or(archive);
    let version = name.rsplit('-').next().unwrap_or_default();
    let file = match std::env::consts::OS {
        "windows" => "onnxruntime.dll".into(),
        "macos" => format!("libonnxruntime.{version}.dylib"),
        _ => format!("libonnxruntime.so.{version}"),
    };
    format!("{name}/lib/{file}")
}

/// Says how much was read, and breaks off when the person wants that.
struct Counted<'a, R> {
    from: R,
    have: &'a mut u64,
    stop: &'a AtomicBool,
    tell: &'a dyn Fn(u64),
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(io::Error::other("stopped"));
        }
        let read = self.from.read(into)?;
        *self.have += read as u64;
        (self.tell)(*self.have);
        Ok(read)
    }
}

/// Gets the engine and the model. Each is there only when all of it is there and is right: what
/// fails half-way leaves nothing. `tell` is given how many bytes there are of how many.
pub fn add(data: &Path, stop: &AtomicBool, tell: &dyn Fn(u64, u64)) -> Result<(), String> {
    let engine = engine().ok_or("The speech engine is not made for this computer.")?;
    let library = library(data).ok_or("The speech engine has no place.")?;
    let (home, all) = (home(data), size().unwrap_or_default());
    let words = |e: io::Error| e.to_string();
    fs::create_dir_all(&home).map_err(words)?;
    let new = || {
        let mut folder = tempfile::Builder::new();
        folder.prefix("adding-").tempdir_in(&home).map_err(words)
    };
    let mut have = 0;
    let mut get = |(url, bytes, sha): &Pinned, to: &mut File| {
        let mut answer = download(url, Duration::from_secs(4 * 60 * 60))?;
        let from = Counted {
            from: answer.body_mut().as_reader(),
            have: &mut have,
            stop,
            tell: &|have| tell(have, all),
        };
        keep_checked(from, to, *bytes, sha)
    };
    if !library.is_file() {
        let (folder, inside) = (new()?, inside(&engine.0));
        let mut archive = tempfile::tempfile_in(&home).map_err(words)?;
        get(&engine, &mut archive)?;
        archive.rewind().map_err(words)?;
        match engine.0.ends_with(".zip") {
            true => unpack(archive, &[&inside], folder.path())?,
            false => unpack_tar(archive, &[&inside], folder.path())?,
        }
        let to = library.parent().unwrap_or(&home);
        gone(to)?;
        fs::rename(folder.path(), to).map_err(words)?;
    }
    let folder = new()?;
    for file in &files().model {
        let to = folder.path().join(file_name(&file.0));
        get(file, &mut File::create_new(to).map_err(words)?)?;
    }
    gone(&model(data))?;
    fs::rename(folder.path(), model(data)).map_err(words)
}

/// Turns sound into text. The model stays loaded for a while: it takes a second to load, and more
/// than a gigabyte of memory.
#[derive(Default)]
pub struct Hearing {
    ears: Mutex<Option<Ears>>,
    used: Mutex<Option<Instant>>,
}

impl Hearing {
    /// Loads the model when it is not loaded. Done while somebody still speaks.
    pub fn wake(&self, data: &Path) -> Result<(), String> {
        let mut ears = self.ears.lock().unwrap_or_else(PoisonError::into_inner);
        *self.used.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        if ears.is_none() {
            let library =
                library(data).ok_or("The speech engine is not made for this computer.")?;
            let new = Ears::new(&library, &model(data));
            *ears = Some(new.map_err(|e| format!("The speech model could not be started: {e}"))?);
        }
        Ok(())
    }

    /// What was said in this sound, or nothing when there is no speech in it.
    pub fn text(
        &self,
        data: &Path,
        sound: &[f32],
        channels: u16,
        rate: u32,
    ) -> Result<String, String> {
        let sound = resampled(sound, channels, rate);
        if sound.len() < (LEAST.as_secs_f32() * RATE as f32) as usize || !speaks(&sound) {
            return Ok(String::new());
        }
        self.wake(data)?;
        let mut ears = self.ears.lock().unwrap_or_else(PoisonError::into_inner);
        let ears = ears.as_mut().ok_or("The speech model was put away.")?;
        ears.text(sound)
            .map_err(|e| format!("What you said could not be read: {e}"))
    }

    /// Puts the model away when nobody has spoken for so long.
    pub fn rest(&self, after: Duration) {
        let used = *self.used.lock().unwrap_or_else(PoisonError::into_inner);
        if used.is_some_and(|used| used.elapsed() >= after) {
            *self.ears.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
    }

    /// Deletes the model from this computer.
    pub fn remove(&self, data: &Path) -> Result<(), String> {
        *self.ears.lock().unwrap_or_else(PoisonError::into_inner) = None;
        gone(&model(data))?;
        // A library that is loaded stays until Noon starts again.
        let _ = gone(&home(data));
        Ok(())
    }
}

/// Whether anything in it is loud enough to be speech.
fn speaks(sound: &[f32]) -> bool {
    sound.chunks(RATE as usize * 3 / 100).any(|part| {
        let power = part.iter().map(|x| x * x).sum::<f32>() / part.len() as f32;
        10.0 * power.log10() > SILENCE
    })
}

/// One channel, at the rate the model hears with. Each new sample is the mean of what it stands for.
fn resampled(sound: &[f32], channels: u16, rate: u32) -> Vec<f32> {
    let channels = usize::from(channels.max(1));
    let one: Vec<f32> = sound
        .chunks_exact(channels)
        .map(|all| all.iter().sum::<f32>() / channels as f32)
        .collect();
    if rate == RATE || rate == 0 {
        return one;
    }
    let step = f64::from(rate) / f64::from(RATE);
    (0..(one.len() as f64 / step) as usize)
        .map(|at| {
            let (from, to) = (at as f64 * step, (at + 1) as f64 * step);
            let (first, last) = (from as usize, (to.ceil() as usize).min(one.len()));
            let sum: f64 = (first..last)
                .map(|i| {
                    let part = to.min(i as f64 + 1.0) - from.max(i as f64);
                    f64::from(one[i]) * part
                })
                .sum();
            (sum / step) as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, channels: usize, hertz: f32) -> Vec<f32> {
        let at = |i: u32| (i as f32 / rate as f32 * hertz * std::f32::consts::TAU).sin() * 0.3;
        (0..rate).flat_map(|i| vec![at(i); channels]).collect()
    }

    #[test]
    fn sound_of_any_microphone_becomes_what_the_model_hears_with() {
        for (rate, channels) in [(48_000, 2), (44_100, 1), (16_000, 1), (8_000, 1)] {
            let out = resampled(&tone(rate, channels, 200.0), channels as u16, rate);
            assert!(out.len().abs_diff(16_000) <= 1, "{rate}: {}", out.len());
            // It is still the same tone: it goes through nothing as often as before.
            let turns = out.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
            assert!(turns.abs_diff(200) <= 1, "{rate}: {turns}");
            assert!(speaks(&out), "{rate}");
        }
        assert!(!speaks(&vec![0.0005; 16_000]));
    }

    #[test]
    fn a_touched_key_or_silence_needs_no_model() {
        let nowhere = Path::new("nowhere");
        let hearing = Hearing::default();
        let text = |sound: &[f32]| hearing.text(nowhere, sound, 1, 16_000);
        assert_eq!(text(&tone(16_000, 1, 200.0)[..1000]).unwrap(), "");
        assert_eq!(text(&vec![0.0; 16_000]).unwrap(), "");
        assert!(text(&tone(16_000, 1, 200.0)).is_err());
    }

    #[test]
    fn the_engine_is_known_by_its_place_in_the_archive() {
        for (url, _, sha) in files().engine.values().chain(&files().model) {
            assert!(url.starts_with("https://") && sha.len() == 64, "{url}");
        }
        let (url, ..) = files().engine.remove("windows-x86_64").unwrap();
        if cfg!(windows) {
            assert_eq!(
                inside(&url),
                "onnxruntime-win-x64-1.24.4/lib/onnxruntime.dll"
            );
        }
    }

    #[test]
    fn a_download_can_be_stopped() {
        let (mut have, stop) = (0, AtomicBool::new(false));
        let told = Mutex::new(Vec::new());
        let mut from = Counted {
            from: [7u8; 10].as_slice(),
            have: &mut have,
            stop: &stop,
            tell: &|have| told.lock().unwrap().push(have),
        };
        assert_eq!(from.read(&mut [0; 4]).unwrap(), 4);
        assert_eq!(from.read(&mut [0; 4]).unwrap(), 4);
        stop.store(true, Ordering::Relaxed);
        assert!(from.read(&mut [0; 4]).is_err());
        assert_eq!(*told.lock().unwrap(), [4, 8]);
    }

    /// Downloads 711 MB.
    #[test]
    #[ignore = "downloads the speech model"]
    fn the_real_model_is_got_and_deleted() {
        let (folder, stop) = (tempfile::tempdir().unwrap(), AtomicBool::new(false));
        let data = folder.path();
        let last = std::cell::Cell::new((0, 0));
        // Broken off, nothing is left.
        let early = |have, _| stop.store(have > 1_000_000, Ordering::Relaxed);
        add(data, &stop, &early).unwrap_err();
        assert_eq!(fs::read_dir(home(data)).unwrap().count(), 0);
        stop.store(false, Ordering::Relaxed);
        add(data, &stop, &|have, all| last.set((have, all))).unwrap();
        assert_eq!(last.get().0, last.get().1);
        assert!(ready(data));
        let hearing = Hearing::default();
        hearing.wake(data).unwrap();
        hearing.remove(data).unwrap();
        assert!(!ready(data));
    }

    /// `NOON_VOICE` is a folder of Noon's with the model, `NOON_WAVS` recordings of 16 bits and one
    /// channel at 16,000, with `;` between them.
    #[test]
    #[ignore = "needs the speech model"]
    fn real_recordings_become_text() {
        let data = PathBuf::from(std::env::var("NOON_VOICE").unwrap());
        let hearing = Hearing::default();
        for turn in 0..2 {
            for wav in std::env::var("NOON_WAVS").unwrap().split(';') {
                let sound: Vec<f32> = fs::read(wav).unwrap()[44..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|two| f32::from(i16::from_le_bytes(*two)) / 32768.0)
                    .collect();
                let start = Instant::now();
                let text = hearing.text(&data, &sound, 1, RATE).unwrap();
                let (long, took) = (sound.len() as f32 / 16000.0, start.elapsed());
                println!("{turn} {long:.1} s in {took:.2?}: {text}");
            }
            // Loaded again after it was put away.
            hearing.rest(Duration::ZERO);
            assert!(hearing.ears.lock().unwrap().is_none());
        }
    }
}

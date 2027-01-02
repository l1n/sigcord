//! A Mac's screen that isn't there, for the tests and the shots: it
//! answers as macOS's picker and ScreenCaptureKit do (mac.rs's `System`),
//! and reads nothing.
//!
//! Not translated: for the tests.

use super::*;
use std::sync::{Mutex, MutexGuard};

/// The test picture's corners, red, green, blue and white, as a screen or
/// camera gives it.
pub fn corners(w: u32, h: u32) -> Pixels {
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            px.extend_from_slice(match (x < w / 2, y < h / 2) {
                (true, true) => &[0, 0, 255, 255],
                (false, true) => &[0, 255, 0, 255],
                (true, false) => &[255, 0, 0, 255],
                (false, false) => &[255; 4],
            });
        }
    }
    Pixels::Bgra { w, h, px }
}

/// The person's answer to macOS's picker.
pub enum Answer {
    Picks(u32, u32),
    Cancels,
    Fails(ScreenTrouble),
}

#[derive(Default)]
struct World {
    old: bool,
    /// The picker's up.
    asking: Option<Chosen>,
    screens: Vec<(String, u32, u32)>,
    ended: Option<ScreenTrouble>,
    log: Vec<String>,
}

#[derive(Clone, Default)]
pub struct Mac(Arc<Mutex<World>>);

impl Mac {
    /// macOS 14 or later, with its own picker.
    pub fn new() -> Mac {
        Mac::default()
    }
    /// Before 14, with these screens.
    pub fn old(screens: &[(&str, u32, u32)]) -> Mac {
        let m = Mac::default();
        m.lock().old = true;
        m.lock().screens = screens.iter().map(|s| (s.0.into(), s.1, s.2)).collect();
        m
    }
    fn lock(&self) -> MutexGuard<'_, World> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn asking(&self) -> bool {
        self.lock().asking.is_some()
    }
    /// False if the picker isn't up.
    pub fn answers(&self, a: Answer) -> bool {
        let Some(chosen) = self.lock().asking.take() else { return false };
        chosen(match a {
            Answer::Picks(w, h) => {
                self.lock().ended = None;
                Ok(Arc::new(What(self.clone(), "what's picked".into(), w, h)))
            }
            Answer::Cancels => Err(ScreenTrouble::Cancelled),
            Answer::Fails(t) => Err(t),
        });
        true
    }
    /// macOS's Stop button, say, or the shared window closes.
    pub fn ends(&self, why: ScreenTrouble) {
        self.lock().ended = Some(why);
    }
    /// What's been done, each told once.
    pub fn log(&self) -> Vec<String> {
        std::mem::take(&mut self.lock().log)
    }
    fn did(&self, what: impl Into<String>) {
        self.lock().log.push(what.into());
    }
}

impl System for Mac {
    fn asks(&self) -> bool {
        !self.lock().old
    }
    fn ask(&self, chosen: Chosen) -> Box<dyn Send> {
        self.did("asks");
        self.lock().asking = Some(chosen);
        Box::new(Picker(self.clone()))
    }
    fn screens(&self, found: Found) {
        self.did("lists");
        let there = self.lock().screens.clone();
        found(Ok(there.into_iter().enumerate().map(|(i, (name, w, h))| Shareable { choice: ShareChoice::screen(name.clone(), w, h, i == 0), source: Arc::new(What(self.clone(), name, w, h)) }).collect()));
    }
}

struct Picker(Mac);

impl Drop for Picker {
    fn drop(&mut self) {
        self.0.did("picker away");
        let gone = self.0.lock().asking.take();
        drop(gone);
    }
}

struct What(Mac, String, u32, u32);

impl Source for What {
    fn open(&self) -> Result<Box<dyn Grab>, ScreenTrouble> {
        self.0.did(format!("opens {}", self.1));
        Ok(Box::new(On(self.0.clone(), Some(corners(self.2, self.3)))))
    }
}

/// A still screen: one picture, then nothing new, as ScreenCaptureKit does.
struct On(Mac, Option<Pixels>);

impl Grab for On {
    fn grab(&mut self) -> Result<Option<Pixels>, ScreenTrouble> {
        match self.0.lock().ended.clone() {
            Some(t) => Err(t),
            None => Ok(self.1.take()),
        }
    }
}

impl Drop for On {
    fn drop(&mut self) {
        self.0.did("closed");
    }
}

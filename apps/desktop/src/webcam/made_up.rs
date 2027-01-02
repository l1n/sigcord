//! Cameras made up here, for the tests and a Mac's shots.

use super::*;

/// What a made-up camera does next.
#[derive(Clone)]
pub enum Does {
    Frame,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Picture(Pixels),
    Nothing,
    Fails(CameraTrouble),
}

#[derive(Default)]
struct World {
    cameras: Vec<CameraInfo>,
    /// Why opening fails, for so many tries.
    refuses: Option<(CameraTrouble, u32)>,
    does: Option<Does>,
    log: Vec<String>,
    on: u32,
    /// The system asks, and who's to hear.
    access: Option<Access>,
    asked: Option<Box<dyn FnOnce(bool) + Send>>,
}

/// Cameras made up here.
#[derive(Clone, Default)]
pub struct MadeUp(Arc<Mutex<World>>);

impl MadeUp {
    pub fn new(names: &[&str]) -> MadeUp {
        let m = MadeUp::default();
        lock(&m.0).cameras = names.iter().map(|n| CameraInfo { id: n.to_lowercase(), name: n.to_string() }).collect();
        lock(&m.0).does = Some(Does::Frame);
        m
    }
    pub fn does(&self, d: Does) {
        lock(&self.0).does = Some(d);
    }
    /// The system asks about them first (Ask), or lets nobody in (Denied).
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub fn access(&self, a: Access) {
        lock(&self.0).access = Some(a);
    }
    /// The person's answer to the system's question, if it's up.
    pub fn answers(&self, yes: bool) -> bool {
        let asked = {
            let mut w = lock(&self.0);
            let asked = w.asked.take();
            if asked.is_some() {
                w.access = Some(if yes { Access::Granted } else { Access::Denied });
            }
            asked
        };
        asked.map(|done| done(yes)).is_some()
    }
    pub fn refuses(&self, why: CameraTrouble, times: u32) {
        lock(&self.0).refuses = Some((why, times));
    }
    /// How many are on.
    pub fn on(&self) -> u32 {
        lock(&self.0).on
    }
    /// What's been asked of them.
    pub fn log(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.0).log)
    }
}

impl System for MadeUp {
    fn access(&self) -> Access {
        lock(&self.0).access.unwrap_or(Access::Granted)
    }
    fn ask(&self, done: Box<dyn FnOnce(bool) + Send>) {
        lock(&self.0).asked = Some(done);
    }
    fn list(&self) -> Result<Vec<CameraInfo>, CameraTrouble> {
        let mut w = lock(&self.0);
        w.log.push("list".into());
        Ok(w.cameras.clone())
    }
    fn open(&self, id: &str) -> Result<Box<dyn Frames>, CameraTrouble> {
        let mut w = lock(&self.0);
        // Not translated: for the tests.
        w.log.push(format!("open {id}"));
        if let Some((why, left)) = w.refuses.take().filter(|(_, left)| *left > 0) {
            w.refuses = Some((why.clone(), left - 1));
            return Err(why);
        }
        w.on += 1;
        Ok(Box::new(On(self.clone())))
    }
}

struct On(MadeUp);

impl Frames for On {
    fn next(&mut self, _wait: Duration) -> Result<Option<Pixels>, CameraTrouble> {
        std::thread::sleep(Duration::from_millis(5));
        let does = lock(&self.0 .0).does.clone();
        match does {
            Some(Does::Fails(t)) => Err(t),
            Some(Does::Picture(p)) => Ok(Some(p)),
            Some(Does::Frame) => Ok(Some(Pixels::Bgra { w: 2, h: 2, px: vec![255; 16] })),
            _ => Ok(None),
        }
    }
}

impl Drop for On {
    fn drop(&mut self) {
        let mut w = lock(&self.0 .0);
        w.on -= 1;
        w.log.push("closed".into());
    }
}

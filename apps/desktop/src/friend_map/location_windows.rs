//! Windows' location for the friend map (Windows.Devices.Geolocation), as
//! location.rs does it with CoreLocation: only as much as
//! `Client::map_capture` asks for, and nothing before the map asks: until
//! then Windows isn't asked whether it may either. Real accounts only; the
//! demo and tests make theirs up.
//!
//! A desktop app has no permission of its own to declare: Windows goes by
//! Settings › Privacy & security › Location, and newer ones (11, 24H2) ask
//! the person the first time. Each way there's no position is one of
//! core's reasons, in core's words (guild_core::friend_map::no_location).
//!
//! [`run`] decides what to ask and when; [`Service`] is Windows' side of
//! it, which tests stand in for.

use guild_core::friend_map::no_location::NoLocation;
use guild_core::friend_map::{Ask, Capture, Fix};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;
use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator, PositionAccuracy, PositionChangedEventArgs, PositionStatus, StatusChangedEventArgs};
use windows::Foundation::TypedEventHandler;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};

/// How long until we look again after a reason that can pass.
const AGAIN: Duration = Duration::from_secs(60);

#[derive(Clone, Default)]
struct Why(Arc<Mutex<Option<NoLocation>>>);

impl Why {
    fn say(&self, w: Option<NoLocation>) {
        let mut now = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if *now != w {
            if let Some(w) = w {
                tracing::info!("friend map: no location from Windows ({w:?})");
            }
            *now = w;
        }
    }

    fn get(&self) -> Option<NoLocation> {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// What the map wants, followed by a thread of its own: Windows' calls can
/// wait for the person. The thread ends with this.
pub struct Locator {
    wants: Sender<Capture>,
    now: Capture,
    why: Why,
}

impl Locator {
    pub fn new(fixes: UnboundedSender<Fix>) -> Option<Locator> {
        Self::on(move |why| {
            // SAFETY: COM for this thread, for as long as it runs. An
            // error means it has it already.
            let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
            Windows { fixes, why, running: None }
        })
    }

    fn on<S: Service>(service: impl FnOnce(Why) -> S + Send + 'static) -> Option<Locator> {
        let (wants, rx) = channel();
        let why = Why::default();
        let w = why.clone();
        std::thread::Builder::new()
            .name("sigcord-location".into())
            .spawn(move || run(service(w.clone()), rx, &w, AGAIN))
            .inspect_err(|e| tracing::warn!("friend map: no thread for the location: {e}"))
            .ok()?;
        Some(Locator { wants, now: Capture::Off, why })
    }

    pub fn set(&mut self, want: Capture) {
        if want != self.now {
            self.now = want;
            let _ = self.wants.send(want);
        }
    }

    /// Why there's no position, while there's a reason.
    pub fn why(&self) -> Option<NoLocation> {
        self.why.get()
    }
}

/// Windows' location service, or a test's.
trait Service {
    /// Ask whether we may look; may wait for the person.
    fn allowed(&mut self) -> Result<(), NoLocation>;
    /// Whether Settings has it switched off, read without asking.
    fn switched_off(&self) -> bool;
    /// Look for this much, in place of what it looked for.
    fn look(&mut self, ask: Ask) -> Result<(), NoLocation>;
    fn stop(&mut self);
}

fn run<S: Service>(mut service: S, wants: Receiver<Capture>, why: &Why, again: Duration) {
    let mut want = Capture::Off;
    // Allowed since it was last off, and what for.
    let mut looking: Option<Ask> = None;
    loop {
        // A while after a reason that can pass, look again; else until the
        // map wants something else.
        let retry = want != Capture::Off && looking.is_none() && why.get().is_some_and(NoLocation::may_pass);
        let next = match retry {
            true => wants.recv_timeout(again),
            false => wants.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let timed_out = matches!(next, Err(RecvTimeoutError::Timeout));
        match next {
            Ok(w) => want = w,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return service.stop(),
        }
        // Still switched off: asking again could put Windows' own question
        // in front of the person every minute.
        if timed_out && service.switched_off() {
            continue;
        }
        let Some(mut ask) = want.ask() else {
            service.stop();
            looking = None;
            why.say(None);
            continue;
        };
        if looking == Some(ask) {
            continue;
        }
        if looking.is_none() {
            // After a no, more or less of it is still a no.
            if !timed_out && why.get().is_some() {
                continue;
            }
            let allowed = service.allowed();
            // What the map wants may have changed while Windows asked.
            while let Ok(w) = wants.try_recv() {
                want = w;
            }
            match want.ask() {
                Some(a) => ask = a,
                None => {
                    why.say(None);
                    continue;
                }
            }
            if let Err(w) = allowed {
                why.say(Some(w));
                continue;
            }
        }
        match service.look(ask) {
            Ok(()) => {
                if looking.is_none() {
                    why.say(None);
                }
                looking = Some(ask);
            }
            Err(w) => {
                service.stop();
                looking = None;
                why.say(Some(w));
            }
        }
    }
}

struct Windows {
    fixes: UnboundedSender<Fix>,
    why: Why,
    running: Option<Running>,
}

struct Running {
    geolocator: Geolocator,
    position: i64,
    status: i64,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.geolocator.RemovePositionChanged(self.position);
        let _ = self.geolocator.RemoveStatusChanged(self.status);
    }
}

/// A call Windows refused: no such service here (no Geolocation class, as
/// under Wine, whose own is a stub; Windows Server), or the person's no.
fn refused(e: windows::core::Error) -> NoLocation {
    const ACCESS_DENIED: windows::core::HRESULT = windows::core::HRESULT(0x8007_0005_u32 as i32);
    tracing::debug!("friend map: Windows' location service: {e}");
    match e.code() {
        ACCESS_DENIED if crate::windows_privacy::off("location") => NoLocation::SwitchedOff,
        ACCESS_DENIED => NoLocation::Denied,
        _ => NoLocation::NoService,
    }
}

impl Service for Windows {
    fn allowed(&mut self) -> Result<(), NoLocation> {
        let access = Geolocator::RequestAccessAsync().and_then(|asking| asking.join()).map_err(refused)?;
        match access {
            GeolocationAccessStatus::Allowed => Ok(()),
            _ if self.switched_off() => Err(NoLocation::SwitchedOff),
            _ => Err(NoLocation::Denied),
        }
    }

    fn switched_off(&self) -> bool {
        crate::windows_privacy::off("location")
    }

    fn look(&mut self, ask: Ask) -> Result<(), NoLocation> {
        // A geolocator's settings can't change once it's listened to.
        self.running = None;
        let start = || -> windows::core::Result<Running> {
            let g = Geolocator::new()?;
            g.SetDesiredAccuracy(if ask.best { PositionAccuracy::High } else { PositionAccuracy::Default })?;
            g.SetMovementThreshold(ask.moved_m)?;
            g.SetReportInterval(ask.every_ms as u32)?;
            let (fixes, why) = (self.fixes.clone(), self.why.clone());
            let position = g.PositionChanged(&TypedEventHandler::<Geolocator, PositionChangedEventArgs>::new(move |_, e| {
                if let Some(fix) = e.as_ref().and_then(|e| read(e).ok()).flatten() {
                    why.say(None);
                    let _ = fixes.send(fix);
                }
                Ok(())
            }))?;
            let why = self.why.clone();
            let status = g.StatusChanged(&TypedEventHandler::<Geolocator, StatusChangedEventArgs>::new(move |_, e| {
                if let Some(s) = e.as_ref().and_then(|e| e.Status().ok()) {
                    why.say(reason(s));
                }
                Ok(())
            }))?;
            Ok(Running { geolocator: g, position, status })
        };
        self.running = Some(start().map_err(refused)?);
        Ok(())
    }

    fn stop(&mut self) {
        self.running = None;
    }
}

/// What the service says of itself while we listen; it recovers by itself
/// (the switch turned back on), and says so.
fn reason(s: PositionStatus) -> Option<NoLocation> {
    match s {
        PositionStatus::Disabled => Some(NoLocation::SwitchedOff),
        PositionStatus::NotAvailable => Some(NoLocation::NoService),
        PositionStatus::NoData => Some(NoLocation::NoFix),
        _ => None,
    }
}

fn read(e: &PositionChangedEventArgs) -> windows::core::Result<Option<Fix>> {
    let c = e.Position()?.Coordinate()?;
    let p = c.Point()?.Position()?;
    // Absent, or NaN while still.
    let some = |v: windows::core::Result<windows::Foundation::IReference<f64>>| v.and_then(|v| v.Value()).ok();
    Ok(fix_of(p.Latitude, p.Longitude, c.Accuracy()?, some(c.Speed()), some(c.Heading()), c.Timestamp()?.UniversalTime, super::battery::now()))
}

/// Windows' position as ours: metres and m/s, and a time in tenths of a
/// microsecond since 1601.
fn fix_of(lat: f64, lon: f64, acc: f64, speed: Option<f64>, heading: Option<f64>, ticks: i64, battery: Option<(u8, bool)>) -> Option<Fix> {
    const UNIX: i64 = 116_444_736_000_000_000;
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return None;
    }
    let known = |v: Option<f64>| v.filter(|v| v.is_finite() && *v >= 0.0).map(|v| v as f32);
    let (battery, charging) = battery.map_or((None, false), |(b, c)| (Some(b), c));
    Some(Fix {
        lat,
        lon,
        acc: known(Some(acc)).unwrap_or(0.0),
        at: ((ticks - UNIX) / 10_000).max(0) as u64,
        speed: known(speed),
        heading: known(heading),
        battery,
        charging,
    })
}

#[cfg(test)]
mod tests;

//! The Mac's location (CoreLocation) and battery (IOKit), for the friend
//! map. Real Signal only: the demo and tests never get here, their
//! positions are made up. Only as much as `Client::map_capture` asks for:
//! nothing while the map is off.
//!
//! No CoreLocation bindings crate: objc2's `msg_send!` and a small delegate
//! class, as webcam/avfoundation.rs does for the
//! camera.

use guild_core::friend_map::{Capture, Fix};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, NSObject};
use objc2::{define_class, msg_send, AllocAnyThread, DefinedClass, Encode, Encoding};
use tokio::sync::mpsc::UnboundedSender;

#[link(name = "CoreLocation", kind = "framework")]
extern "C" {}

#[link(name = "IOKit", kind = "framework")]
extern "C" {
    fn IOPSCopyPowerSourcesInfo() -> *mut AnyObject;
    fn IOPSCopyPowerSourcesList(blob: *mut AnyObject) -> *mut AnyObject;
    fn IOPSGetPowerSourceDescription(blob: *mut AnyObject, ps: *mut AnyObject) -> *mut AnyObject;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(cf: *mut AnyObject);
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Coordinate {
    latitude: f64,
    longitude: f64,
}

// SAFETY: CLLocationCoordinate2D is two doubles.
unsafe impl Encode for Coordinate {
    const ENCODING: Encoding = Encoding::Struct("CLLocationCoordinate2D", &[f64::ENCODING, f64::ENCODING]);
}

pub struct Ivars {
    fixes: UnboundedSender<Fix>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements; no Drop of its own.
    #[unsafe(super(NSObject))]
    #[name = "SignalGuildsMapLocations"]
    #[ivars = Ivars]
    pub struct Locations;

    impl Locations {
        /// CLLocationManagerDelegate's: new locations, the latest last.
        #[unsafe(method(locationManager:didUpdateLocations:))]
        fn did_update(&self, _manager: &AnyObject, locations: &AnyObject) {
            // SAFETY: an NSArray of CLLocation, valid for this call.
            unsafe {
                let last: *mut AnyObject = msg_send![locations, lastObject];
                if let Some(fix) = last.as_ref().and_then(|l| fix_of(l)) {
                    let _ = self.ivars().fixes.send(fix);
                }
            }
        }

        #[unsafe(method(locationManager:didFailWithError:))]
        fn did_fail(&self, _manager: &AnyObject, _error: &AnyObject) {
            tracing::debug!("friend map: CoreLocation couldn't get a location");
        }
    }
);

/// A CLLocation as a fix (with the battery as it is now).
unsafe fn fix_of(l: &AnyObject) -> Option<Fix> {
    let c: Coordinate = msg_send![l, coordinate];
    let acc: f64 = msg_send![l, horizontalAccuracy];
    // Negative: not a valid position.
    if acc < 0.0 || !c.latitude.is_finite() || !c.longitude.is_finite() {
        return None;
    }
    let speed: f64 = msg_send![l, speed];
    let course: f64 = msg_send![l, course];
    let date: *mut AnyObject = msg_send![l, timestamp];
    let at = date.as_ref().map(|d| {
        let s: f64 = msg_send![d, timeIntervalSince1970];
        (s * 1000.0) as u64
    })?;
    let (battery, charging) = battery().map_or((None, false), |(b, c)| (Some(b), c));
    Some(Fix {
        lat: c.latitude,
        lon: c.longitude,
        acc: acc as f32,
        at,
        speed: (speed >= 0.0).then_some(speed as f32),
        heading: (course >= 0.0).then_some(course as f32),
        battery,
        charging,
    })
}

/// The internal battery's charge and whether it's charging; None on a Mac
/// without one.
pub fn battery() -> Option<(u8, bool)> {
    // SAFETY: IOKit's power source API; the info and list are Copy-rule
    // CF objects released here, descriptions are borrowed from them.
    // CFArray and CFDictionary are toll-free bridged to NSArray and
    // NSDictionary.
    unsafe {
        let info = IOPSCopyPowerSourcesInfo();
        if info.is_null() {
            return None;
        }
        let list = IOPSCopyPowerSourcesList(info);
        let mut out = None;
        if let Some(arr) = list.as_ref() {
            let n: usize = msg_send![arr, count];
            for i in 0..n {
                let ps: *mut AnyObject = msg_send![arr, objectAtIndex: i];
                let Some(d) = IOPSGetPowerSourceDescription(info, ps).as_ref() else { continue };
                let get = |k: &str| -> Option<i64> {
                    let key = objc2_foundation::NSString::from_str(k);
                    let v: *mut AnyObject = msg_send![d, objectForKey: &*key];
                    v.as_ref().map(|v| msg_send![v, longLongValue])
                };
                // Not translated: the system's keys.
                let (Some(now), Some(max)) = (get("Current Capacity"), get("Max Capacity")) else { continue };
                if max > 0 {
                    // Not translated: as those above.
                    out = Some(((now * 100 / max).clamp(0, 100) as u8, get("Is Charging").unwrap_or(0) != 0));
                    break;
                }
            }
            CFRelease(list);
        }
        CFRelease(info);
        out
    }
}

/// A CLLocationManager and its delegate, on the main thread (CoreLocation
/// calls back on the run loop of the thread that made it).
pub struct Locator {
    manager: Retained<AnyObject>,
    _delegate: Retained<Locations>,
    now: Capture,
    asked: bool,
}

impl Locator {
    /// None if this Mac has no CoreLocation.
    pub fn new(fixes: UnboundedSender<Fix>) -> Option<Locator> {
        let cls = AnyClass::get(c"CLLocationManager")?;
        // SAFETY: CoreLocation's documented setup, on the main thread.
        unsafe {
            let manager: Retained<AnyObject> = msg_send![cls, new];
            let this = Locations::alloc().set_ivars(Ivars { fixes });
            let delegate: Retained<Locations> = msg_send![super(this), init];
            let d: &AnyObject = &delegate;
            let _: () = msg_send![&*manager, setDelegate: d];
            Some(Locator { manager, _delegate: delegate, now: Capture::Off, asked: false })
        }
    }

    /// Capture as much as asked: nothing, significant changes only, or a
    /// steady stream.
    pub fn set(&mut self, want: Capture) {
        if want == self.now {
            return;
        }
        let m = &*self.manager;
        // SAFETY: CLLocationManager's methods, on the thread that made it.
        unsafe {
            if want != Capture::Off && !self.asked {
                // The system asks once, with bundle.sh's explanation.
                self.asked = true;
                let _: () = msg_send![m, requestWhenInUseAuthorization];
            }
            match want {
                Capture::Off => {
                    let _: () = msg_send![m, stopUpdatingLocation];
                    let _: () = msg_send![m, stopMonitoringSignificantLocationChanges];
                }
                Capture::Background => {
                    let _: () = msg_send![m, stopUpdatingLocation];
                    let _: () = msg_send![m, startMonitoringSignificantLocationChanges];
                }
                Capture::Foreground | Capture::Live => {
                    // Best (kCLLocationAccuracyBest) for live; a hundred
                    // metres is plenty otherwise.
                    let Some(ask) = want.ask() else { return };
                    let accuracy: f64 = if ask.best { -1.0 } else { ask.accuracy_m };
                    let _: () = msg_send![m, setDesiredAccuracy: accuracy];
                    let _: () = msg_send![m, setDistanceFilter: ask.moved_m];
                    let _: () = msg_send![m, stopMonitoringSignificantLocationChanges];
                    let _: () = msg_send![m, startUpdatingLocation];
                }
            }
        }
        self.now = want;
    }
}

impl Drop for Locator {
    fn drop(&mut self) {
        self.set(Capture::Off);
    }
}

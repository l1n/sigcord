//! Windows' side of our toasts: the notification service (WinRT), and how
//! a press comes back.
//!
//! While a toast is on screen its own event tells us of a press. Once it
//! has moved to Windows' list, or if we've restarted since, Windows asks
//! COM for the class our app id names (`CustomActivator`) and calls that
//! (Microsoft's "Send a local toast notification from other types of
//! unpackaged apps"). We answer for that class while we run, so the press
//! reaches the running app; when we don't, its `LocalServer32` starts us.
//! Both are the person's own registry keys, written at each start with
//! where the app is now.

use super::super::own::{APP_ID, APP_NAME};
use super::{Made, Presses, Shelf, BOX};
use std::collections::HashMap;
use windows::core::{implement, Interface as _, Ref, BOOL, GUID, HSTRING, PCWSTR};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::{IPropertyValue, TypedEventHandler};
use windows::Win32::Foundation::CLASS_E_NOAGGREGATION;
use windows::Win32::System::Com::{CoRegisterClassObject, CoRevokeClassObject, IClassFactory, IClassFactory_Impl, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Notifications::{INotificationActivationCallback, INotificationActivationCallback_Impl, NOTIFICATION_USER_INPUT_DATA};
use windows::UI::Notifications::{ToastActivatedEventArgs, ToastDismissalReason, ToastDismissedEventArgs, ToastFailedEventArgs, ToastNotification, ToastNotificationManager, ToastNotifier};

/// Our class (sigcord's own, made for this).
pub(super) const CLASS: GUID = GUID::from_u128(0x4491327e_6849_4c1e_b2f5_4314460e2d81);
/// All ours are one group.
const GROUP: &str = "sigcord";
/// What Windows starts us with for a press while we're not running
/// (main.rs ignores it, and COM's own "-Embedding").
const STARTED_FOR_A_PRESS: &str = "-ToastActivated";

/// COM and WinRT for this thread, for as long as it runs.
pub(super) fn enter() {
    // SAFETY: no pointers; an error means the thread has it already.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
}

/// The toasts up from this run, by their tag.
pub(super) struct Toasts {
    notifier: Option<ToastNotifier>,
    up: HashMap<String, ToastNotification>,
    presses: Presses,
}

impl Toasts {
    pub(super) fn new(presses: Presses) -> Self {
        Toasts { notifier: None, up: HashMap::new(), presses }
    }

    fn notifier(&mut self) -> windows::core::Result<ToastNotifier> {
        if let Some(n) = &self.notifier {
            return Ok(n.clone());
        }
        let n = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))?;
        self.notifier = Some(n.clone());
        Ok(n)
    }

    fn post(&mut self, t: &Made) -> windows::core::Result<()> {
        let notifier = self.notifier()?;
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(&t.xml))?;
        let toast = ToastNotification::CreateToastNotification(&doc)?;
        // The same tag and group: it takes the last one's place.
        toast.SetTag(&HSTRING::from(&t.key))?;
        toast.SetGroup(&HSTRING::from(GROUP))?;
        if t.quiet {
            toast.SetSuppressPopup(true)?;
        }
        let presses = self.presses.clone();
        toast.Activated(&TypedEventHandler::<ToastNotification, windows::core::IInspectable>::new(move |_, e| {
            if let Some(e) = e.as_ref().and_then(|e| e.cast::<ToastActivatedEventArgs>().ok()) {
                presses.pressed(&e.Arguments()?.to_string(), typed(&e));
            }
            Ok(())
        }))?;
        let (presses, n) = (self.presses.clone(), t.n);
        toast.Dismissed(&TypedEventHandler::<ToastNotification, ToastDismissedEventArgs>::new(move |_, e| {
            // Timed out: it's in Windows' list now, picture and all.
            if e.as_ref().and_then(|e| e.Reason().ok()) != Some(ToastDismissalReason::TimedOut) {
                presses.gone(n);
            }
            Ok(())
        }))?;
        let presses = self.presses.clone();
        toast.Failed(&TypedEventHandler::<ToastNotification, ToastFailedEventArgs>::new(move |_, e| {
            tracing::info!("Windows didn't show a notification: {:?}", e.as_ref().and_then(|e| e.ErrorCode().ok()));
            presses.gone(n);
            Ok(())
        }))?;
        notifier.Show(&toast)?;
        self.up.insert(t.key.clone(), toast);
        Ok(())
    }
}

/// What's in the reply box.
fn typed(e: &ToastActivatedEventArgs) -> Option<String> {
    let v = e.UserInput().ok()?.Lookup(&HSTRING::from(BOX)).ok()?;
    Some(v.cast::<IPropertyValue>().ok()?.GetString().ok()?.to_string())
}

impl Shelf for Toasts {
    fn show(&mut self, t: &Made) -> Result<(), String> {
        self.post(t).map_err(|e| e.to_string())
    }

    fn remove(&mut self, key: &str) {
        let Ok(notifier) = self.notifier() else { return };
        if let Some(t) = self.up.remove(key) {
            let _ = notifier.Hide(&t);
        }
        // From Windows' list, one from before a restart too. None there is
        // an error, and fine.
        let _ = ToastNotificationManager::History().and_then(|h| h.RemoveGroupedTagWithId(&HSTRING::from(key), &HSTRING::from(GROUP), &HSTRING::from(APP_ID)));
    }
}

/// Our class, answered for while this lives.
pub(super) struct Class(u32);

impl Drop for Class {
    fn drop(&mut self) {
        // SAFETY: the number CoRegisterClassObject gave, once.
        let _ = unsafe { CoRevokeClassObject(self.0) };
    }
}

pub(super) fn serve(presses: &Presses) -> windows::core::Result<Class> {
    let factory: IClassFactory = Factory(presses.clone()).into();
    // SAFETY: our class id and a live COM object, which COM keeps.
    unsafe { CoRegisterClassObject(&CLASS, &factory, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE) }.map(Class)
}

#[implement(IClassFactory)]
struct Factory(Presses);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Ref<windows::core::IUnknown>, iid: *const GUID, object: *mut *mut core::ffi::c_void) -> windows::core::Result<()> {
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let a: INotificationActivationCallback = Activator(self.0.clone()).into();
        // SAFETY: COM's own id and place for the pointer.
        unsafe { a.query(iid, object).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> windows::core::Result<()> {
        Ok(())
    }
}

#[implement(INotificationActivationCallback)]
struct Activator(Presses);

impl INotificationActivationCallback_Impl for Activator_Impl {
    fn Activate(&self, _app: &PCWSTR, args: &PCWSTR, data: *const NOTIFICATION_USER_INPUT_DATA, count: u32) -> windows::core::Result<()> {
        // SAFETY: Windows' own NUL-terminated strings (null for none), and
        // `count` inputs at `data`, for the length of the call.
        let (args, typed) = unsafe {
            let text = |s: PCWSTR| (!s.is_null()).then(|| s.to_string().ok()).flatten();
            let inputs = if data.is_null() { &[][..] } else { std::slice::from_raw_parts(data, count as usize) };
            (text(*args), inputs.iter().find(|i| text(i.Key).as_deref() == Some(BOX)).and_then(|i| text(i.Value)))
        };
        if let Some(args) = args {
            self.0.pressed(&args, typed);
        }
        Ok(())
    }
}

/// Tell Windows who we are: our app id's name and class, and what starts
/// us for a press while we're not running.
pub(super) fn introduce() {
    let class = format!("{{{CLASS:?}}}");
    let app = format!(r"Software\Classes\AppUserModelId\{APP_ID}");
    set(&app, "DisplayName", APP_NAME);
    set(&app, "CustomActivator", &class);
    if let Ok(exe) = std::env::current_exe() {
        set(&format!(r"Software\Classes\CLSID\{class}\LocalServer32"), "", &format!("\"{}\" {STARTED_FOR_A_PRESS}", exe.display()));
    }
}

/// A string value under the person's own keys, made if it isn't there.
fn set(key: &str, name: &str, value: &str) {
    #[link(name = "advapi32")]
    extern "system" {
        fn RegSetKeyValueW(key: isize, sub: *const u16, name: *const u16, kind: u32, data: *const u16, bytes: u32) -> i32;
    }
    const CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
    const REG_SZ: u32 = 1;
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (sub, name, data) = (wide(key), wide(name), wide(value));
    // SAFETY: NUL-terminated wide strings that outlive the call, the
    // data's size in bytes passed with it.
    let status = unsafe { RegSetKeyValueW(CURRENT_USER, sub.as_ptr(), name.as_ptr(), REG_SZ, data.as_ptr(), (data.len() * 2) as u32) };
    if status != 0 {
        tracing::warn!("notifications: Windows' registry refused {key} ({status})");
    }
}

#[cfg(test)]
mod tests;

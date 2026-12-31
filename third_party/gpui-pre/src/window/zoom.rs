//! sigcord: the app's zoom, one for all its windows (SIGCORD-PATCH.md).
//!
//! A zoomed window lays out in pixels of its own: the system's points over
//! the zoom. Its scale factor is the display's times the zoom, so whatever is
//! drawn comes out at the display's own pixels, sharp at any zoom. What
//! crosses to or from the platform window in points is turned here:
//! [`InPoints::from_points`] on its way in, [`InPoints::to_points`] on its way
//! out. What crosses in the display's pixels (the scene, accessibility's
//! bounds) needs nothing.

use crate::{
    App, Bounds, Corners, Edges, FileDropEvent, Global, Pixels, PlatformInput, Point, ScrollDelta,
    Size, Window, WindowBounds, WindowInsets,
};
use gpui_util::ResultExt as _;

#[derive(Clone, Copy, PartialEq)]
struct AppZoom {
    zoom: f32,
    least: Size<Pixels>,
}

impl Global for AppZoom {}

impl App {
    /// How big the app's windows draw what's in them; 1 is actual size.
    pub fn window_zoom(&self) -> f32 {
        self.try_global::<AppZoom>().map_or(1., |app| app.zoom)
    }

    /// Draw what's in every window `zoom` times its size, from now on. The
    /// windows keep their own size; ones opened later start with it. One
    /// too small to show `least` that big is drawn as big as shows it, or
    /// at its actual size.
    pub fn set_window_zoom(&mut self, zoom: f32, least: Size<Pixels>) {
        let app = AppZoom { zoom, least };
        if !(zoom.is_finite() && zoom > 0.) || self.try_global() == Some(&app) {
            return;
        }
        self.set_global(app);
        // Not here: one of them may be what's calling.
        self.defer(|cx| {
            for window in cx.windows() {
                window
                    .update(cx, |_, window, cx| window.bounds_changed(cx))
                    .log_err();
            }
        });
    }
}

/// The zoom of a window with `content` (in points) to draw in.
pub(super) fn zoom_for(content: Size<Pixels>, cx: &App) -> f32 {
    let Some(app) = cx.try_global::<AppZoom>() else {
        return 1.;
    };
    let fits = (content.width / app.least.width).min(content.height / app.least.height);
    app.zoom.min(fits.max(1.))
}

impl Window {
    /// The zoom this window is laid out at (see [`App::set_window_zoom`]).
    pub fn window_zoom(&self) -> f32 {
        self.zoom
    }

    /// [`Window::window_bounds`] in the system's points, whatever the zoom:
    /// what [`WindowOptions`](crate::WindowOptions) takes.
    pub fn window_bounds_on_screen(&self) -> WindowBounds {
        self.platform_window.window_bounds()
    }
}

/// Something with lengths or places in a window in it.
pub(crate) trait InPoints: Sized {
    fn map_lengths(self, f: impl Fn(Pixels) -> Pixels + Copy) -> Self;

    /// From the system's points to the window's own pixels.
    fn from_points(self, zoom: f32) -> Self {
        if zoom == 1. {
            return self;
        }
        self.map_lengths(|length| length / zoom)
    }

    /// From the window's own pixels to the system's points.
    fn to_points(self, zoom: f32) -> Self {
        if zoom == 1. {
            return self;
        }
        self.map_lengths(|length| length * zoom)
    }
}

impl InPoints for Pixels {
    fn map_lengths(self, f: impl Fn(Pixels) -> Pixels + Copy) -> Self {
        f(self)
    }
}

impl InPoints for Point<Pixels> {
    fn map_lengths(self, f: impl Fn(Pixels) -> Pixels + Copy) -> Self {
        self.map(f)
    }
}

impl InPoints for Size<Pixels> {
    fn map_lengths(self, f: impl Fn(Pixels) -> Pixels + Copy) -> Self {
        self.map(f)
    }
}

impl InPoints for Bounds<Pixels> {
    fn map_lengths(self, f: impl Fn(Pixels) -> Pixels + Copy) -> Self {
        self.map(f)
    }
}

impl InPoints for Edges<Pixels> {
    fn map_lengths(self, f: impl Fn(Pixels) -> Pixels + Copy) -> Self {
        self.map(|length| f(*length))
    }
}

impl InPoints for Corners<Pixels> {
    fn map_lengths(self, f: impl Fn(Pixels) -> Pixels + Copy) -> Self {
        self.map(|length| f(*length))
    }
}

impl InPoints for WindowBounds {
    fn map_lengths(self, f: impl Fn(Pixels) -> Pixels + Copy) -> Self {
        match self {
            Self::Windowed(bounds) => Self::Windowed(bounds.map_lengths(f)),
            Self::Maximized(bounds) => Self::Maximized(bounds.map_lengths(f)),
            Self::Fullscreen(bounds) => Self::Fullscreen(bounds.map_lengths(f)),
        }
    }
}

impl InPoints for WindowInsets {
    fn map_lengths(self, f: impl Fn(Pixels) -> Pixels + Copy) -> Self {
        Self {
            safe_area: self.safe_area.map_lengths(f),
            ime: self.ime.map_lengths(f),
            corner_radii: self.corner_radii.map_lengths(f),
        }
    }
}

/// Every kind is named, so that a new one in GPUI doesn't build until it's
/// decided what's in it.
impl InPoints for PlatformInput {
    fn map_lengths(mut self, f: impl Fn(Pixels) -> Pixels + Copy) -> Self {
        let turn = |position: &mut Point<Pixels>| *position = position.map(f);
        match &mut self {
            Self::KeyDown(_) | Self::KeyUp(_) | Self::ModifiersChanged(_) => {}
            Self::MouseDown(event) => turn(&mut event.position),
            Self::MouseUp(event) => turn(&mut event.position),
            Self::MousePressure(event) => turn(&mut event.position),
            Self::MouseMove(event) => turn(&mut event.position),
            Self::MouseExited(event) => turn(&mut event.position),
            Self::Scroll(event) => {
                turn(&mut event.position);
                match &mut event.delta {
                    ScrollDelta::Pixels(delta) => turn(delta),
                    // So many lines of the text under it, whatever its size.
                    ScrollDelta::Lines(_) => {}
                }
            }
            Self::Pinch(event) => turn(&mut event.position),
            Self::LongPress(event) => {
                turn(&mut event.start_position);
                turn(&mut event.position);
            }
            Self::TouchDrag(event) => {
                turn(&mut event.start_position);
                turn(&mut event.position);
            }
            Self::BackGesture(event) => turn(&mut event.start_position),
            Self::FileDrop(event) => match event {
                FileDropEvent::Entered { position, .. }
                | FileDropEvent::Pending { position }
                | FileDropEvent::Submit { position } => turn(position),
                FileDropEvent::Exited | FileDropEvent::Ended => {}
            },
            Self::Touch(event) => {
                turn(&mut event.position);
                if let Some(position) = &mut event.predicted_position {
                    turn(position);
                }
            }
        }
        self
    }
}

//! The player in a browser: none yet, and core says so. Core's decodes on
//! threads of its own, which a page hasn't got; the browser's own decoder
//! is the way there (docs/design/web.md, What's missing).

use super::{Opts, Probe, Status};
use gpui_kit::RenderImage;
use guild_core::desktop_os::{DesktopOs, Feature};
use std::path::Path;
use std::sync::Arc;

pub type Frame = Arc<RenderImage>;

/// Never made.
pub enum Player {}

fn none<T>() -> Result<T, String> {
    Err(DesktopOs::Web.missing(Feature::VideoPlayback).unwrap_or_default())
}

pub fn probe(_: &Path, _: (u32, u32)) -> Result<Probe, String> {
    none()
}

impl Player {
    pub fn open(_: &Path, _: Opts) -> Result<Player, String> {
        none()
    }
    pub fn play(&self) {
        match *self {}
    }
    pub fn pause(&self) {
        match *self {}
    }
    pub fn seek(&self, _: f64) {
        match *self {}
    }
    pub fn set_muted(&self, _: bool) {
        match *self {}
    }
    pub fn status(&self) -> Status {
        match *self {}
    }
    pub fn tick(&self) {
        match *self {}
    }
    pub fn frame(&self) -> Option<Frame> {
        match *self {}
    }
    pub fn waiting(&self) -> bool {
        match *self {}
    }
    pub fn why(&self) -> Option<String> {
        match *self {}
    }
    pub fn silent(&self) -> Option<String> {
        match *self {}
    }
}

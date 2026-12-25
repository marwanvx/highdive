//! The one place the live session asks for this Windows desktop.
//!
//! The screen, mouse and keyboard adapter is not here yet. Until it is, connecting fails with a
//! reason, so no request reaches a model; `connect` is what the adapter replaces.
use crate::{
    desktop::{Desktop, View},
    serve::Link,
};
use highdive_core::action::{Authorized, Context};
use highdive_desktop::{
    adapters::HeldButton, capture::filter::Rect, elements::Element, open_windows::Window,
};
use std::io;

/// No value of this exists, so none of it can pretend to work.
pub(crate) enum Screen {}

impl Desktop for Screen {
    type FrameTarget = ();

    async fn capture(&mut self, _: Vec<(u32, Rect)>) -> io::Result<(View, ())> {
        match *self {}
    }
    fn show_frame(&mut self, _: ()) {
        match *self {}
    }
    async fn locate(&mut self, _: f64, _: f64) -> io::Result<(f64, f64)> {
        match *self {}
    }
    async fn context(&mut self, _: Option<(f64, f64)>) -> Context {
        match *self {}
    }
    fn key_code(&mut self, _: char) -> io::Result<u32> {
        match *self {}
    }
    async fn elements(&mut self) -> io::Result<Vec<Element>> {
        match *self {}
    }
    async fn dispatch(&mut self, _: Authorized) -> io::Result<Option<HeldButton>> {
        match *self {}
    }
    async fn windows(&mut self) -> io::Result<Vec<Window>> {
        match *self {}
    }
    async fn activate(&mut self, _: Authorized) -> io::Result<()> {
        match *self {}
    }
}

pub(crate) fn connect(_link: &Link) -> Result<Screen, String> {
    too_old().map_or_else(
        || Err("Highdive cannot see or control this Windows desktop yet".into()),
        Err,
    )
}

/// Windows 10 version 2004 is the first that can leave Highdive's own windows out of a screenshot.
fn too_old() -> Option<String> {
    let build = super::version().2;
    (build < 19041)
        .then(|| format!("Highdive needs Windows 10 version 2004 or newer; this is build {build}"))
}

//! Where no program plays a video yet, the cover stays as it is.
use crate::GoOn;
use std::path::PathBuf;

pub enum Film {}

pub enum Picture {}

impl Picture {
    pub fn memory(&self) -> i32 {
        match *self {}
    }
    pub fn shape(&self) -> [i32; 8] {
        match *self {}
    }
    pub fn modern(&self) -> bool {
        match *self {}
    }
    pub fn full(&self) -> bool {
        match *self {}
    }
}

impl Film {
    pub fn start(
        _program: PathBuf,
        _node: PathBuf,
        _find: impl FnOnce(GoOn) -> Option<PathBuf> + Send + 'static,
        mut show: impl FnMut(Option<Picture>) + Send + 'static,
    ) -> Option<Self> {
        show(None);
        None
    }
    pub fn pause(&self, _paused: bool) {
        match *self {}
    }
    pub fn taken(&self) {
        match *self {}
    }
}

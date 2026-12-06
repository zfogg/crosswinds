use glam::Vec2;

use crate::MATCH_TICK_HZ;

pub mod checks;
mod look;
pub use look::{
    AimPose, CAMERA_FOCUS_HEIGHT, LookAngles, YAW_SPEED, camera_distance, clip_boom, scroll_zoom,
    shoulder_offset,
};
mod objective;
pub use objective::{Goal, Objective, ObjectiveInput, ObjectiveView, Target};
mod playback;
pub use playback::{BatchStep, Program, ScriptBatch, ScriptExit};

pub const MAX_SCRIPT_BYTES: usize = 16 * 1024;

#[derive(Default)]
pub struct TickSleep(u64);

impl TickSleep {
    pub fn new(seconds: f64) -> Self {
        Self((seconds * f64::from(MATCH_TICK_HZ)).ceil() as u64)
    }

    pub fn advance(&mut self) {
        self.0 = self.0.saturating_sub(1);
    }

    pub fn pending(&self) -> bool {
        self.0 != 0
    }

    pub fn seconds_left(&self) -> f64 {
        self.0 as f64 / f64::from(MATCH_TICK_HZ)
    }
}

pub fn parse_sleep_seconds(value: &str) -> Result<f64, String> {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|seconds| seconds.is_finite() && *seconds >= 0.0)
        .ok_or_else(|| "sleep needs finite, non-negative seconds".into())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Speed {
    Timed(f64),
    Uncapped,
}

impl Default for Speed {
    fn default() -> Self {
        Self::Timed(1.0)
    }
}

impl Speed {
    pub fn parse(value: &str) -> Result<Self, String> {
        let value = value.trim();
        if value.eq_ignore_ascii_case("uncapped") {
            return Ok(Self::Uncapped);
        }
        let ratio = value
            .strip_suffix('x')
            .unwrap_or(value)
            .parse::<f64>()
            .ok()
            .filter(|ratio| *ratio == 0.0 || (0.1..=32.0).contains(ratio))
            .ok_or("speed needs a multiplier from 0.1 to 32, or uncapped (0)")?;
        Ok(if ratio == 0.0 {
            Self::Uncapped
        } else {
            Self::Timed(ratio)
        })
    }
}

pub fn inline_segments(input: &str) -> Vec<&str> {
    let mut segments = Vec::new();
    let mut start = 0;
    let mut bytes = input.bytes().enumerate().peekable();
    while let Some((offset, byte)) = bytes.next() {
        if byte != b'|' {
            continue;
        }
        if bytes.peek().is_some_and(|&(_, next)| next == b'|') {
            bytes.next();
        } else {
            segments.push(&input[start..offset]);
            start = offset + 1;
        }
    }
    segments.push(&input[start..]);
    segments
}

pub fn parse_point(value: &str, axes: [&str; 2]) -> Result<Vec2, String> {
    let expected = || format!("expected {}=NUMBER {}=NUMBER", axes[0], axes[1]);
    let mut point = [None; 2];
    for field in value.split_whitespace() {
        let (axis, coordinate) = field.split_once('=').ok_or_else(expected)?;
        let axis = axes
            .iter()
            .position(|&candidate| candidate == axis)
            .ok_or_else(expected)?;
        let coordinate = coordinate
            .parse::<f32>()
            .ok()
            .filter(|number| number.is_finite())
            .ok_or("coordinates must be finite numbers")?;
        if point[axis].replace(coordinate).is_some() {
            return Err("each coordinate must occur once".into());
        }
    }
    match point {
        [Some(x), Some(y)] => Ok(Vec2::new(x, y)),
        _ => Err(expected()),
    }
}

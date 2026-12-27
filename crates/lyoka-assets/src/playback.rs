//! Clip-local playback. Each controller has its own cursor and never edits the asset.
use crate::{Mesh, Model, Result};
use glam::Mat4;

/// Number of passages through a cue on each leg of a clip.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MarkerCrossings {
    /// Arrivals while playing toward the last key, including loop wraps.
    pub forward: u64,
    /// Arrivals while returning toward the first key.
    pub reverse: u64,
}

/// How to traverse the keyframes after reaching the final key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClipMode {
    /// Hold the last key.
    Once,
    /// Restart at the first key.
    Loop,
    /// Return to the first key and hold it.
    OnceAndBack,
    /// Repeat complete forward and backward cycles.
    PingPong,
}

/// Current playback state.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClipState {
    /// The cursor advances with the clock.
    Playing,
    /// The current pose is held until resumed.
    Paused,
    /// A finite clip reached its endpoint.
    Completed,
    /// Playback was stopped and rewound.
    Stopped,
}

/// A transition crossed in one call to advance.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClipEvent {
    /// Number of complete cycles crossed, including skipped frames.
    Looped(u64),
    /// A finite clip reached its endpoint for the first time.
    Completed,
}

/// Independent playback of one glTF animation, measured in seconds.
pub struct ClipController<'a> {
    model: &'a Model,
    clip: gltf::Animation<'a>,
    mode: ClipMode,
    state: ClipState,
    source_duration: f64,
    start: f64,
    duration: f64,
    phase: f64,
    speed: f64,
}

impl Model {
    fn duration(&self, animation: &gltf::Animation<'_>) -> Result<f64> {
        let mut duration = 0_f32;
        for channel in animation.channels() {
            let last = channel
                .reader(|b| Some(&self.buffers[b.index()]))
                .read_inputs()
                .ok_or("missing animation inputs")?
                .last()
                .ok_or("empty animation")?;
            if !last.is_finite() || last < 0. {
                return Err("invalid animation duration".into());
            }
            duration = duration.max(last);
        }
        Ok(duration.into())
    }

    /// Unique nonempty glTF node names usable as subtree masks.
    pub fn mask_roots(&self) -> Vec<&str> {
        let nodes: Vec<_> = self.document.nodes().collect();
        let mut counts = std::collections::BTreeMap::new();
        for &(idx, _) in &self.order {
            if let Some(name) = nodes[idx].name().filter(|s| !s.trim().is_empty()) {
                *counts.entry(name).or_insert(0usize) += 1;
            }
        }
        counts
            .into_iter()
            .filter_map(|(name, n)| (n == 1).then_some(name))
            .collect()
    }

    /// One-way lengths in the same order as clip_names.
    pub fn clip_durations(&self) -> Result<Vec<f64>> {
        self.document
            .animations()
            .map(|a| self.duration(&a))
            .collect()
    }

    /// Select a clip by name or zero-based index and start at its first key.
    pub fn play(&self, key: &str, mode: ClipMode) -> Result<ClipController<'_>> {
        let clip = self
            .document
            .animations()
            .find(|a| a.name() == Some(key) || key.parse::<usize>() == Ok(a.index()))
            .ok_or_else(|| format!("unknown animation {key}"))?;
        let duration = self.duration(&clip)?;
        Ok(ClipController {
            model: self,
            clip,
            mode,
            state: ClipState::Playing,
            source_duration: duration,
            start: 0.,
            duration,
            phase: 0.,
            speed: 1.,
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Blend {
    Replace,
    Keyed,
    Additive(Option<f32>),
}

/// A snapshot of one controller, mixed in declaration order before skinning.
pub struct ClipLayer<'a> {
    pub(crate) model: &'a Model,
    pub(crate) clip: gltf::Animation<'a>,
    pub(crate) time: f32,
    pub(crate) weight: f32,
    pub(crate) blend: Blend,
    pub(crate) mask: Option<Vec<bool>>,
    duration: f64,
}

impl ClipLayer<'_> {
    /// Add changes relative to the model's rest pose. Only keyed channels contribute.
    pub fn additive(mut self) -> Self {
        self.blend = Blend::Additive(None);
        self
    }

    /// Add changes relative to an absolute sample of this same clip.
    /// The reference is independent of playback speed, looping and direction.
    pub fn additive_from(mut self, seconds: f64) -> Result<Self> {
        if !(0. ..=self.duration).contains(&seconds) {
            return Err("referenceTime must lie within the clip".into());
        }
        self.blend = Blend::Additive(Some(seconds as f32));
        Ok(self)
    }

    /// Limit changes to a named glTF node and its descendants in the selected scene.
    pub fn subtree(mut self, name: &str) -> Result<Self> {
        let nodes: Vec<_> = self.model.document.nodes().collect();
        let mut mask = vec![false; nodes.len()];
        let mut found = false;
        for &(idx, parent) in &self.model.order {
            let root = nodes[idx].name() == Some(name);
            if root && found {
                return Err(format!("ambiguous animation mask root: {name}"));
            }
            found |= root;
            mask[idx] = root || parent.is_some_and(|p| mask[p]);
        }
        if !found || name.trim().is_empty() {
            return Err(format!("unknown animation mask root: {name}"));
        }
        self.mask = Some(mask);
        Ok(self)
    }

    /// Affect only channels keyed by this clip. By default, missing channels
    /// fade toward the model's rest pose as part of a full crossfade.
    pub fn keyed_only(mut self) -> Self {
        if self.blend == Blend::Replace {
            self.blend = Blend::Keyed;
        }
        self
    }
}

impl<'a> ClipController<'a> {
    /// Select a nonempty interval of the original clip and restart playback.
    /// Both bounds are absolute source seconds. Speed and mode are preserved.
    pub fn set_range(&mut self, start: f64, end: f64) -> Result<()> {
        if !(0. <= start && start < end && end <= self.source_duration) {
            return Err("expected 0 <= trimStart < trimEnd <= clip duration".into());
        }
        self.start = start;
        self.duration = end - start;
        self.restart();
        Ok(())
    }

    /// Length of the original animation, independent of the playback range.
    pub fn source_duration(&self) -> f64 {
        self.source_duration
    }

    /// One-way playback range duration before speed scaling.
    pub fn duration(&self) -> f64 {
        self.duration
    }
    /// State of the playback clock.
    pub fn state(&self) -> ClipState {
        self.state
    }
    /// Sample position within the source clip, accounting for the return leg.
    pub fn time(&self) -> f64 {
        self.start
            + if self.phase > self.duration {
                self.period() - self.phase
            } else {
                self.phase
            }
    }
    fn period(&self) -> f64 {
        match self.mode {
            ClipMode::OnceAndBack | ClipMode::PingPong => self.duration * 2.,
            _ => self.duration,
        }
    }
    fn repeats(&self) -> bool {
        matches!(self.mode, ClipMode::Loop | ClipMode::PingPong)
    }
    /// Set a finite nonnegative rate. Zero freezes the current pose.
    pub fn set_speed(&mut self, speed: f64) -> Result<()> {
        if !speed.is_finite() || speed < 0. {
            return Err("invalid clip speed".into());
        }
        self.speed = speed;
        Ok(())
    }
    /// Freeze a playing clip.
    pub fn pause(&mut self) {
        if self.state == ClipState::Playing {
            self.state = ClipState::Paused
        }
    }
    /// Continue a paused clip without resetting its phase.
    pub fn resume(&mut self) {
        if self.state == ClipState::Paused {
            self.state = ClipState::Playing
        }
    }
    /// Rewind and stop. Sampling now returns the first key.
    pub fn stop(&mut self) {
        self.phase = 0.;
        self.state = ClipState::Stopped
    }
    /// Replay from the beginning with the current speed.
    pub fn restart(&mut self) {
        self.phase = 0.;
        self.state = ClipState::Playing
    }
    /// Set seconds relative to the selected start without emitting events. Finite modes
    /// clamp to the endpoint. Seeking from stopped or completed holds the pose.
    pub fn seek(&mut self, seconds: f64) -> Result<()> {
        if !seconds.is_finite() || seconds < 0. {
            return Err("invalid clip position".into());
        }
        let period = self.period();
        self.phase = if self.repeats() && period > 0. {
            seconds % period
        } else {
            seconds.min(period)
        };
        if !self.repeats() && self.phase == period {
            self.state = ClipState::Completed
        } else if self.state != ClipState::Playing {
            self.state = ClipState::Paused
        }
        Ok(())
    }
    /// Advance by elapsed wall time. Backward jumps use seek instead.
    pub fn advance(&mut self, delta: f64) -> Result<Option<ClipEvent>> {
        if !delta.is_finite() || delta < 0. {
            return Err("invalid playback delta".into());
        }
        if self.state != ClipState::Playing || delta == 0. || self.speed == 0. {
            return Ok(None);
        }
        let next = self.phase + delta * self.speed;
        if !next.is_finite() {
            return Err("clip time overflow".into());
        }
        let event = self.event_between(self.phase, next)?;
        self.seek(next)?;
        Ok(event)
    }
    /// Report crossings in (from, to] on an unwrapped clip timeline,
    /// without changing playback state. Backward seeks emit no transition.
    pub fn event_between(&self, from: f64, to: f64) -> Result<Option<ClipEvent>> {
        if !from.is_finite() || !to.is_finite() || from < 0. || to < 0. {
            return Err("invalid clip interval".into());
        }
        if to <= from {
            return Ok(None);
        }
        let period = self.period();
        if self.repeats() {
            if period == 0. {
                return Ok(None);
            }
            let cycles = (to / period).floor() - (from / period).floor();
            if !cycles.is_finite() || cycles >= u64::MAX as f64 {
                return Err("clip loop count overflow".into());
            }
            Ok((cycles >= 1.).then_some(ClipEvent::Looped(cycles as u64)))
        } else {
            Ok(
                ((from < period || period == 0. && from == 0.) && to >= period)
                    .then_some(ClipEvent::Completed),
            )
        }
    }
    /// Count visits to a source time in (from, to] on the unwrapped timeline.
    /// The initial pose is silent. A turnaround belongs to the arriving leg.
    pub fn marker_between(&self, at: f64, from: f64, to: f64) -> Result<MarkerCrossings> {
        if !(0. ..=self.source_duration).contains(&at) {
            return Err("marker must lie within the clip".into());
        }
        if !from.is_finite() || !to.is_finite() || from < 0. || to < 0. {
            return Err("invalid marker interval".into());
        }
        let period = self.period();
        let mut hits = MarkerCrossings::default();
        let at = at - self.start;
        if !(0. ..=self.duration).contains(&at) {
            return Ok(hits);
        }
        if to <= from || period == 0. {
            return Ok(hits);
        }
        let count = |phase: f64| -> Result<u64> {
            if !self.repeats() {
                return Ok(u64::from(from < phase && phase <= to));
            }
            // Count whole cycles and compare the two partial cycles. Never
            // allocate one event per loop after a long pause.
            let cycles = (to / period).floor() - (from / period).floor();
            if !cycles.is_finite() || cycles >= u64::MAX as f64 {
                return Err("marker count overflow".into());
            }
            let partial = |t: f64| u64::from(t % period >= phase);
            (cycles as u64 + partial(to))
                .checked_sub(partial(from))
                .ok_or_else(|| "invalid marker count".into())
        };
        if at > 0. {
            hits.forward = count(at)?;
        } else if self.mode == ClipMode::Loop {
            hits.forward = count(period)?;
        }
        if period > self.duration && at < self.duration {
            hits.reverse = count(period - at)?;
        }
        Ok(hits)
    }

    /// Capture the current pose and its contribution from zero to one.
    pub fn layer(&self, weight: f32) -> Result<ClipLayer<'a>> {
        if !(0. ..=1.).contains(&weight) {
            return Err("invalid animation layer weight".into());
        }
        Ok(ClipLayer {
            model: self.model,
            clip: self.clip.clone(),
            time: self.time() as f32,
            weight,
            blend: Blend::Replace,
            mask: None,
            duration: self.source_duration,
        })
    }

    /// Resolve the current pose, with optional per-instance morph weights.
    pub fn sample(&self, world: Mat4, weights: Option<&[f32]>) -> Result<Vec<Mesh>> {
        self.model.sample_layers(world, &[self.layer(1.)?], weights)
    }
}

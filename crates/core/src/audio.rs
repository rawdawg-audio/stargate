//! The audio path: an exact copy and an optional capture tap.
//!
//! Stargate never changes audio (TDD §2.2): output samples are the input
//! samples' bit patterns, including signed zeros, subnormals, infinities and
//! NaN payloads. Nothing on this path mixes, scales, clips, flushes
//! denormals, filters or sanitizes. Sanitizing happens only on the analysis
//! copy, in the worker.
//!
//! Everything here is real-time safe: no allocation, no locks, no waiting,
//! no I/O, no formatting, bounded work proportional to the block.

use crate::capture::{CaptureProducer, CaptureRing};

/// Copies `input` into `output` bit for bit. Lengths must match (the
/// adapters validate the host's buffers first). `copy_from_slice` is a
/// `memcpy`: no floating-point operation touches the samples.
#[inline]
pub fn copy_exact(input: &[f32], output: &mut [f32]) {
    output.copy_from_slice(input);
}

/// Audio-thread state of one plugin instance (besides the shared ring).
#[derive(Debug, Default)]
pub struct AudioTap {
    producer: CaptureProducer,
    /// Frames processed since activation (the capture's time base).
    frames: u64,
    /// Bumped on every reset, so the analyzer never joins audio across a
    /// discontinuity.
    generation: u32,
    /// Capture state seen in the previous block.
    capturing: bool,
}

impl AudioTap {
    /// A tap for a new activation. `generation` must differ from the
    /// previous activation's (the adapters keep a counter).
    pub fn new(ring: &CaptureRing, generation: u32) -> Self {
        let mut producer = CaptureProducer::new();
        producer.attach(ring);
        AudioTap { producer, frames: 0, generation, capturing: false }
    }

    /// The host signalled a discontinuity (CLAP `reset`, VST3 processing
    /// restart): later audio is not contiguous with earlier audio.
    pub fn reset(&mut self) {
        self.producer.abandon();
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn generation(&self) -> u32 {
        self.generation
    }

    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// Called once per block after the output has been written. `left` and
    /// `right` are the block's samples (input or, identically, output).
    /// With `bypassed` set or the capture inactive, nothing is captured.
    #[inline]
    pub fn after_block(&mut self, ring: &CaptureRing, left: &[f32], right: &[f32], bypassed: bool) {
        let n = left.len().min(right.len()) as u64;
        let want = !bypassed && ring.is_active();
        if want {
            self.producer.push(ring, left, right, self.frames, self.generation);
        } else if self.capturing {
            // Leaving capture: the open chunk is complete as far as it goes.
            self.producer.flush(ring);
        }
        self.capturing = want;
        self.frames = self.frames.wrapping_add(n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_preserves_every_bit_pattern() {
        let input: Vec<f32> =
            [0x0000_0000u32, 0x8000_0000, 0x7f80_0000, 0xff80_0000, 0x7fc0_1234, 0xffbf_ffff, 0x0000_0001, 0x8000_0001, 0x3f80_0000]
                .iter()
                .map(|b| f32::from_bits(*b))
                .collect();
        let mut out = vec![0f32; input.len()];
        copy_exact(&input, &mut out);
        for (a, b) in input.iter().zip(&out) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
    }

    #[test]
    fn inactive_or_bypassed_tap_captures_nothing() {
        let ring = CaptureRing::new();
        let mut tap = AudioTap::new(&ring, 1);
        tap.after_block(&ring, &[1.0; 128], &[1.0; 128], false);
        assert_eq!(ring.captured_frames(), 0);
        ring.set_active(true);
        tap.after_block(&ring, &[1.0; 128], &[1.0; 128], true);
        assert_eq!(ring.captured_frames(), 0);
        tap.after_block(&ring, &[1.0; 128], &[1.0; 128], false);
        assert_eq!(ring.captured_frames(), 128);
        assert_eq!(tap.frames(), 384);
    }
}

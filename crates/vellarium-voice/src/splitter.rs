//! Splitting microphone audio into utterances at the pauses.
//!
//! Whisper works on whole stretches of speech, so the microphone stream is cut where the speaker
//! pauses: each 30 ms frame's loudness is compared with a running estimate of the room's
//! background noise, and once there has been speech, a long enough quiet ends the utterance. A
//! very long stretch without a pause is cut anyway, so text keeps arriving.

/// Samples per second of the audio the splitter takes (16 kHz mono, what Whisper wants).
pub const RATE: usize = 16_000;
const FRAME: usize = RATE * 30 / 1000;
/// Quiet that ends an utterance.
const END_SILENCE_FRAMES: usize = 700 / 30;
/// Speech shorter than this is a click or a cough, not words.
const MIN_SPEECH_FRAMES: usize = 250 / 30;
/// The longest utterance (Whisper's window is 30 s); longer speech is cut here.
const MAX_FRAMES: usize = 20_000 / 30;
/// Audio kept from before the speech started, so the first syllable isn't clipped.
const LEAD_FRAMES: usize = 300 / 30;
/// The quietest a frame can be and still count as speech, whatever the noise estimate says.
const MIN_SPEECH_RMS: f32 = 0.012;

/// One stretch of speech, as 16 kHz mono samples in -1.0..=1.0.
#[derive(Debug, Clone, PartialEq)]
pub struct Utterance {
    pub samples: Vec<f32>,
}

/// Cuts a 16 kHz mono stream into [`Utterance`]s.
#[derive(Debug, Clone)]
pub struct Splitter {
    pending: Vec<f32>,
    lead: std::collections::VecDeque<Vec<f32>>,
    current: Vec<f32>,
    speech_frames: usize,
    frames: usize,
    quiet_run: usize,
    noise: f32,
    level: f32,
}

impl Default for Splitter {
    fn default() -> Self {
        Splitter {
            pending: Vec::new(),
            lead: std::collections::VecDeque::new(),
            current: Vec::new(),
            speech_frames: 0,
            frames: 0,
            quiet_run: 0,
            noise: 0.005,
            level: 0.0,
        }
    }
}

impl Splitter {
    pub fn new() -> Self {
        Self::default()
    }

    /// The last frame's loudness, 0.0..=1.0, for a level meter.
    pub fn level(&self) -> f32 {
        self.level
    }

    /// Whether speech is being collected right now.
    pub fn in_speech(&self) -> bool {
        self.speech_frames > 0
    }

    /// Add 16-bit little-endian PCM bytes (an odd trailing byte is kept for the next call).
    pub fn push_pcm16(&mut self, bytes: &[u8], carry: &mut Option<u8>) -> Vec<Utterance> {
        let mut samples = Vec::with_capacity(bytes.len() / 2 + 1);
        let mut rest = bytes;
        if let Some(low) = carry.take() {
            if let Some((&high, tail)) = rest.split_first() {
                samples.push(f32::from(i16::from_le_bytes([low, high])) / 32768.0);
                rest = tail;
            } else {
                *carry = Some(low);
            }
        }
        let mut pairs = rest.chunks_exact(2);
        for pair in &mut pairs {
            samples.push(f32::from(i16::from_le_bytes([pair[0], pair[1]])) / 32768.0);
        }
        if let [last] = pairs.remainder() {
            *carry = Some(*last);
        }
        self.push(&samples)
    }

    /// Add samples; returns the utterances they completed.
    pub fn push(&mut self, samples: &[f32]) -> Vec<Utterance> {
        let mut out = Vec::new();
        self.pending.extend(samples.iter().map(|s| if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 }));
        while self.pending.len() >= FRAME {
            let frame: Vec<f32> = self.pending.drain(..FRAME).collect();
            if let Some(u) = self.frame(frame) {
                out.push(u);
            }
        }
        out
    }

    /// End of the stream: whatever speech was being collected is an utterance.
    pub fn finish(&mut self) -> Option<Utterance> {
        let rest = std::mem::take(&mut self.pending);
        if !rest.is_empty() && self.speech_frames > 0 {
            self.current.extend(rest);
        }
        self.cut()
    }

    fn frame(&mut self, frame: Vec<f32>) -> Option<Utterance> {
        let rms = (frame.iter().map(|s| s * s).sum::<f32>() / frame.len() as f32).sqrt();
        self.level = (rms * 6.0).min(1.0);
        let loud = rms > MIN_SPEECH_RMS.max(self.noise * 3.0);
        if self.speech_frames == 0 {
            // Waiting for speech: learn the room's noise from the quiet frames, keep a short lead.
            if !loud {
                self.noise = self.noise * 0.95 + rms * 0.05;
            }
            self.lead.push_back(frame);
            if self.lead.len() > LEAD_FRAMES {
                self.lead.pop_front();
            }
            if loud {
                self.current = self.lead.drain(..).flatten().collect();
                self.speech_frames = 1;
                self.frames = self.current.len() / FRAME;
                self.quiet_run = 0;
            }
            return None;
        }
        self.current.extend_from_slice(&frame);
        self.frames += 1;
        if loud {
            self.speech_frames += 1;
            self.quiet_run = 0;
        } else {
            self.quiet_run += 1;
        }
        if self.quiet_run >= END_SILENCE_FRAMES || self.frames >= MAX_FRAMES {
            return self.cut();
        }
        None
    }

    fn cut(&mut self) -> Option<Utterance> {
        let speech = self.speech_frames;
        self.speech_frames = 0;
        self.frames = 0;
        self.quiet_run = 0;
        let samples = std::mem::take(&mut self.current);
        (speech >= MIN_SPEECH_FRAMES).then_some(Utterance { samples })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(ms: usize, amp: f32) -> Vec<f32> {
        (0..RATE * ms / 1000).map(|i| amp * (i as f32 * 0.07).sin()).collect()
    }
    fn hiss(ms: usize) -> Vec<f32> {
        (0..RATE * ms / 1000).map(|i| 0.002 * ((i * 7919 % 13) as f32 - 6.0) / 6.0).collect()
    }

    #[test]
    fn speech_between_pauses_becomes_one_utterance_each() {
        let mut s = Splitter::new();
        let mut got = Vec::new();
        for part in [hiss(500), tone(800, 0.3), hiss(1000), tone(600, 0.3), hiss(1000)] {
            got.extend(s.push(&part));
        }
        assert_eq!(got.len(), 2, "two stretches of speech");
        assert!(got[0].samples.len() > RATE * 800 / 1000, "an utterance keeps its speech and a little lead-in");
    }

    #[test]
    fn clicks_and_quiet_rooms_make_nothing() {
        let mut s = Splitter::new();
        let mut got = s.push(&hiss(2000));
        got.extend(s.push(&tone(60, 0.4)));
        got.extend(s.push(&hiss(1500)));
        assert!(got.is_empty());
        assert!(s.finish().is_none());
    }

    #[test]
    fn talking_without_a_pause_is_still_cut() {
        let mut s = Splitter::new();
        let got = s.push(&tone(45_000, 0.3));
        assert!(!got.is_empty(), "text keeps coming during long speech");
        assert!(got.iter().all(|u| u.samples.len() <= RATE * 21));
    }

    #[test]
    fn bytes_split_mid_sample_are_joined() {
        let pcm: Vec<u8> = tone(900, 0.3).iter().flat_map(|s| ((s * 32767.0) as i16).to_le_bytes()).collect();
        let (mut a, mut b) = (Splitter::new(), Splitter::new());
        let mut carry = None;
        let mut whole = a.push_pcm16(&pcm, &mut None);
        whole.extend(a.finish());
        let mut pieces = Vec::new();
        for chunk in pcm.chunks(333) {
            pieces.extend(b.push_pcm16(chunk, &mut carry));
        }
        pieces.extend(b.finish());
        assert_eq!(whole, pieces);
    }
}

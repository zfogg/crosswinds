use cpal::traits::{DeviceTrait, StreamTrait};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

use crate::devices::{DeviceSelection, open_input_device};

pub(super) const SAMPLE_RATE: u32 = 16_000;
pub(super) const FRAME_BYTES: usize = 640;

pub(super) fn input(
    talking: Arc<AtomicBool>,
    send: mpsc::SyncSender<[u8; FRAME_BYTES]>,
    failed: Arc<AtomicBool>,
    microphone: Option<&DeviceSelection>,
    cli_override: Option<&str>,
) -> Result<cpal::Stream, &'static str> {
    let (device, _fallback) =
        open_input_device(microphone, cli_override).ok_or("No microphone is available.")?;
    let settings = device
        .default_input_config()
        .map_err(|_| "Could not read the microphone settings.")?;
    let config = settings.config();
    let channels = usize::from(config.channels);
    let rate = config.sample_rate;
    if rate < SAMPLE_RATE || channels == 0 {
        return Err("The microphone sample rate is unsupported.");
    }
    let capture = Capture {
        talking,
        send,
        packet: [0; FRAME_BYTES],
        written: 0,
        channels,
        rate,
        phase: 0,
        sum: 0.0,
        frames: 0,
    };
    let stream = match settings.sample_format() {
        cpal::SampleFormat::F32 => build(&device, &config, capture, |sample: f32| sample, failed),
        cpal::SampleFormat::I16 => build(
            &device,
            &config,
            capture,
            |sample: i16| f32::from(sample) / 32768.0,
            failed,
        ),
        cpal::SampleFormat::I32 => build(
            &device,
            &config,
            capture,
            |sample: i32| sample as f32 / 2147483648.0,
            failed,
        ),
        cpal::SampleFormat::U16 => build(
            &device,
            &config,
            capture,
            |sample: u16| (f32::from(sample) - 32768.0) / 32768.0,
            failed,
        ),
        _ => return Err("The microphone sample format is unsupported."),
    }
    .map_err(|_| "Could not open the microphone.")?;
    stream
        .play()
        .map_err(|_| "Could not start the microphone.")?;
    Ok(stream)
}

fn build<S: cpal::SizedSample>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mut capture: Capture,
    convert: impl Fn(S) -> f32 + Send + 'static,
    failed: Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::BuildStreamError> {
    device.build_input_stream(
        config,
        move |samples: &[S], _| capture.samples(samples, &convert),
        move |_| failed.store(true, Ordering::Release),
        None,
    )
}

struct Capture {
    talking: Arc<AtomicBool>,
    send: mpsc::SyncSender<[u8; FRAME_BYTES]>,
    packet: [u8; FRAME_BYTES],
    written: usize,
    channels: usize,
    rate: u32,
    phase: u32,
    sum: f32,
    frames: u32,
}

impl Capture {
    fn samples<S: Copy>(&mut self, input: &[S], convert: impl Fn(S) -> f32) {
        if !self.talking.load(Ordering::Acquire) {
            self.written = 0;
            self.phase = 0;
            self.sum = 0.0;
            self.frames = 0;
            return;
        }
        for frame in input.chunks_exact(self.channels) {
            self.sum += frame.iter().copied().map(&convert).sum::<f32>() / self.channels as f32;
            self.frames += 1;
            self.phase += SAMPLE_RATE;
            if self.phase >= self.rate {
                self.phase -= self.rate;
                let sample = (self.sum / self.frames as f32 * 32767.0) as i16;
                self.sum = 0.0;
                self.frames = 0;
                self.packet[self.written..self.written + 2].copy_from_slice(&sample.to_le_bytes());
                self.written += 2;
            }
            if self.written == FRAME_BYTES {
                let _ = self.send.try_send(self.packet);
                self.written = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_to_talk_opens_audio_and_downsamples_stereo_to_a_twenty_ms_frame() {
        let talking = Arc::new(AtomicBool::new(false));
        let (send, receive) = mpsc::sync_channel(1);
        let mut capture = Capture {
            talking: talking.clone(),
            send,
            packet: [0; FRAME_BYTES],
            written: 0,
            channels: 2,
            rate: 48_000,
            phase: 0,
            sum: 0.0,
            frames: 0,
        };
        let samples = [0.5_f32; 1920];
        capture.samples(&samples, |sample| sample);
        assert!(receive.try_recv().is_err());
        talking.store(true, Ordering::Release);
        capture.samples(&samples, |sample| sample);
        let frame = receive.try_recv().unwrap();
        assert_eq!(frame.len(), FRAME_BYTES);
        assert_eq!(i16::from_le_bytes([frame[0], frame[1]]), 16_383);
    }
}

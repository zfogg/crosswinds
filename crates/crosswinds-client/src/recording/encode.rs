use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::Receiver,
    },
};

use bevy::prelude::Image;
use mp4::{AvcConfig, MediaConfig, Mp4Config, Mp4Sample, Mp4Writer, TrackConfig};
use openh264::{
    OpenH264API,
    encoder::{BitRate, Encoder, EncoderConfig, FrameRate, FrameType, IntraFramePeriod},
    formats::{RgbSliceU8, YUVBuffer},
};

use super::{Format, RecordingSpec, buffer::Reservation};

pub(super) type EncodeError = Box<dyn std::error::Error>;

pub(super) struct Frame {
    pub width: u16,
    pub height: u16,
    pub rgb: Vec<u8>,
    _reservation: Option<Reservation>,
}

pub(super) enum Input {
    #[cfg(test)]
    Frame(Frame),
    Image(Box<Image>, Reservation),
    Finish,
}

struct Frames<'a> {
    input: Receiver<Input>,
    cancelled: &'a AtomicBool,
}

impl Frames<'_> {
    fn next(&self) -> Result<Option<Frame>, EncodeError> {
        if self.cancelled.load(Ordering::Relaxed) {
            return Err("recording cancelled".into());
        }
        match self.input.recv()? {
            Input::Finish => Ok(None),
            #[cfg(test)]
            Input::Frame(frame) => Ok(Some(frame)),
            Input::Image(image, reservation) => {
                let rgb = image.try_into_dynamic()?.into_rgb8();
                Ok(Some(Frame {
                    width: u16::try_from(rgb.width())?,
                    height: u16::try_from(rgb.height())?,
                    rgb: rgb.into_raw(),
                    _reservation: Some(reservation),
                }))
            }
        }
    }
}

pub(super) fn write_recording(
    spec: &RecordingSpec,
    input: Receiver<Input>,
    cancelled: &AtomicBool,
    temporary: &Mutex<Option<std::path::PathBuf>>,
) -> Result<(), EncodeError> {
    let input = Frames { input, cancelled };
    let first = input
        .next()?
        .ok_or("recording ended before the first frame")?;
    let parent = spec
        .path
        .parent()
        .filter(|path| !path.as_os_str().is_empty());
    let parent = parent.unwrap_or_else(|| Path::new("."));
    if cancelled.load(Ordering::Acquire) {
        return Err("recording cancelled".into());
    }
    fs::create_dir_all(parent)?;
    let mut guard = temporary
        .lock()
        .map_err(|_| "recording temporary file lock poisoned")?;
    if cancelled.load(Ordering::Acquire) {
        return Err("recording cancelled".into());
    }
    let mut output = tempfile::NamedTempFile::new_in(parent)?;
    *guard = Some(output.path().to_path_buf());
    drop(guard);
    {
        let mut file = BufWriter::new(output.as_file_mut());
        match spec.format {
            Format::Gif => write_gif(&mut file, spec.fps, first, input)?,
            Format::Mp4 => write_mp4(&mut file, spec.fps, first, input)?,
        }
        file.flush()?;
    }
    let mut guard = temporary
        .lock()
        .map_err(|_| "recording temporary file lock poisoned")?;
    if cancelled.load(Ordering::Acquire) {
        return Err("recording cancelled".into());
    }
    output.persist_noclobber(&spec.path)?;
    *guard = None;
    Ok(())
}

fn write_gif(
    file: &mut BufWriter<&mut File>,
    fps: u32,
    first: Frame,
    input: Frames<'_>,
) -> Result<(), EncodeError> {
    let size = (first.width, first.height);
    let mut encoder = gif::Encoder::new(file, first.width, first.height, &[])?;
    encoder.set_repeat(gif::Repeat::Infinite)?;
    let fps = u64::from(fps);
    each_frame(first, input, size, |frame, index| {
        let mut frame = gif::Frame::from_rgb_speed(size.0, size.1, &frame.rgb, 10);
        frame.delay = (((index + 1) * 100 / fps) - (index * 100 / fps)) as u16;
        encoder.write_frame(&frame)?;
        Ok(())
    })?;
    encoder.into_inner()?;
    Ok(())
}

fn write_mp4(
    file: &mut BufWriter<&mut File>,
    fps: u32,
    first: Frame,
    input: Frames<'_>,
) -> Result<(), EncodeError> {
    let size = (first.width, first.height);
    // I420 uses 2x2 chroma blocks. Crop at most one pixel at each trailing edge.
    let width = size.0 & !1;
    let height = size.1 & !1;
    if width < 16 || height < 16 || width > 3840 || height > 2160 {
        return Err("MP4 frames must be between 16x16 and 3840x2160".into());
    }
    let config = EncoderConfig::new()
        .skip_frames(false)
        .max_frame_rate(FrameRate::from_hz(fps as f32))
        .bitrate(BitRate::from_bps(8_000_000))
        .intra_frame_period(IntraFramePeriod::from_num_frames(fps * 2));
    let mut encoder = Encoder::with_api_config(OpenH264API::from_source(), config)?;
    let mut yuv = YUVBuffer::new(width.into(), height.into());
    let mut cropped = Vec::new();
    let mut mp4 = Mp4Writer::write_start(
        file,
        &Mp4Config {
            major_brand: "isom".parse()?,
            minor_version: 512,
            compatible_brands: vec!["isom".parse()?, "avc1".parse()?, "mp41".parse()?],
            timescale: fps,
        },
    )?;
    each_frame(first, input, size, |frame, index| {
        let rgb = if size == (width, height) {
            &frame.rgb
        } else {
            cropped.clear();
            for row in frame
                .rgb
                .chunks_exact(usize::from(size.0) * 3)
                .take(height.into())
            {
                cropped.extend_from_slice(&row[..usize::from(width) * 3]);
            }
            &cropped
        };
        yuv.read_rgb8(RgbSliceU8::new(rgb, (width.into(), height.into())));
        let encoded = encoder.encode(&yuv)?;
        let mut sample = Vec::new();
        let mut sps = None;
        let mut pps = None;
        for layer in (0..encoded.num_layers()).filter_map(|index| encoded.layer(index)) {
            for unit_index in 0..layer.nal_count() {
                let unit = layer.nal_unit(unit_index).ok_or("invalid H.264 NAL unit")?;
                let nal = unit
                    .strip_prefix(&[0, 0, 0, 1])
                    .or_else(|| unit.strip_prefix(&[0, 0, 1]))
                    .filter(|nal| !nal.is_empty())
                    .ok_or("invalid H.264 start code")?;
                match nal[0] & 0x1f {
                    7 if index == 0 => sps = Some(nal.to_vec()),
                    8 if index == 0 => pps = Some(nal.to_vec()),
                    7 | 8 => {}
                    _ => {
                        sample.extend_from_slice(&u32::try_from(nal.len())?.to_be_bytes());
                        sample.extend_from_slice(nal);
                    }
                }
            }
        }
        if sample.is_empty() {
            return Err("H.264 encoder returned an empty frame".into());
        }
        if index == 0 {
            let mut track = TrackConfig::from(MediaConfig::AvcConfig(AvcConfig {
                width,
                height,
                seq_param_set: sps.ok_or("missing H.264 SPS")?,
                pic_param_set: pps.ok_or("missing H.264 PPS")?,
            }));
            track.timescale = fps;
            mp4.add_track(&track)?;
        }
        mp4.write_sample(
            1,
            &Mp4Sample {
                start_time: index,
                duration: 1,
                rendering_offset: 0,
                is_sync: encoded.frame_type() == FrameType::IDR,
                bytes: sample.into(),
            },
        )?;
        Ok(())
    })?;
    mp4.write_end()?;
    Ok(())
}

fn each_frame(
    mut frame: Frame,
    input: Frames<'_>,
    size: (u16, u16),
    mut encode: impl FnMut(Frame, u64) -> Result<(), EncodeError>,
) -> Result<(), EncodeError> {
    let mut index = 0;
    loop {
        if (frame.width, frame.height) != size {
            return Err("the window resolution changed during recording".into());
        }
        encode(frame, index)?;
        index += 1;
        match input.next()? {
            Some(next) => frame = next,
            None => return Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{io::BufReader, sync::mpsc};

    use super::*;

    fn frame(width: u16, tone: u8) -> Input {
        Input::Frame(Frame {
            width,
            height: 49,
            rgb: vec![tone; usize::from(width) * 49 * 3],
            _reservation: None,
        })
    }

    fn write(
        spec: &RecordingSpec,
        frames: impl IntoIterator<Item = Input>,
    ) -> Result<(), EncodeError> {
        let (sender, receiver) = mpsc::channel();
        for frame in frames {
            sender.send(frame).unwrap();
        }
        sender.send(Input::Finish).unwrap();
        write_recording(spec, receiver, &AtomicBool::new(false), &Mutex::new(None))
    }

    #[test]
    fn cancelled_encoder_removes_its_inflight_file() {
        let output = tempfile::tempdir().unwrap();
        let spec = RecordingSpec::new(output.path().join("clip.gif"), None).unwrap();
        let mut worker = super::super::Worker::spawn(spec).unwrap();
        worker.sender.as_ref().unwrap().send(frame(65, 10)).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if worker.temporary.lock().unwrap().is_some() {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "worker did not create its temporary output"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        worker.cancel();
        assert!(worker.result().is_ok());
        assert_eq!(fs::read_dir(output.path()).unwrap().count(), 0);
    }

    #[test]
    fn writes_looping_gif_with_fractional_frame_delays() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("animation.gif");
        let spec = RecordingSpec::new(path.clone(), Some(30)).unwrap();
        write(&spec, [frame(65, 10), frame(65, 80), frame(65, 160)]).unwrap();

        let mut gif = gif::DecodeOptions::new()
            .read_info(File::open(path).unwrap())
            .unwrap();
        assert_eq!((gif.width(), gif.height()), (65, 49));
        assert_eq!(gif.repeat(), gif::Repeat::Infinite);
        for delay in [3, 3, 4] {
            assert_eq!(gif.read_next_frame().unwrap().unwrap().delay, delay);
        }
        assert!(gif.read_next_frame().unwrap().is_none());
    }

    #[test]
    fn writes_three_timed_h264_samples_with_even_dimensions() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("clip.mp4");
        let spec = RecordingSpec::new(path.clone(), None).unwrap();
        write(&spec, [frame(65, 10), frame(65, 80), frame(65, 160)]).unwrap();

        let file = File::open(path).unwrap();
        let size = file.metadata().unwrap().len();
        let mut reader = mp4::Mp4Reader::read_header(BufReader::new(file), size).unwrap();
        let track = reader.tracks().get(&1).unwrap();
        assert_eq!(track.media_type().unwrap(), mp4::MediaType::H264);
        assert_eq!(
            (track.width(), track.height(), track.sample_count()),
            (64, 48, 3)
        );
        assert_eq!(track.timescale(), 30);
        for index in 1..=3 {
            let sample = reader.read_sample(1, index).unwrap().unwrap();
            assert_eq!(
                (sample.start_time, sample.duration),
                (u64::from(index - 1), 1)
            );
            assert!(index != 1 || sample.is_sync);
        }
    }

    #[test]
    fn failed_recordings_do_not_publish_or_overwrite_output() {
        let output = tempfile::tempdir().unwrap();
        let path = output.path().join("clip.gif");
        let spec = RecordingSpec::new(path.clone(), None).unwrap();
        assert!(write(&spec, [frame(65, 10), frame(64, 80)]).is_err());
        assert_eq!(fs::read_dir(output.path()).unwrap().count(), 0);

        fs::write(&path, b"existing").unwrap();
        assert!(write(&spec, [frame(65, 10)]).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"existing");
        assert_eq!(fs::read_dir(output.path()).unwrap().count(), 1);
    }
}

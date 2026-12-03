//! The microphone and speakers through cpal (WASAPI, CoreAudio, ALSA with
//! PulseAudio or PipeWire behind it). Their streams live on a thread of
//! their own, because on some systems a stream may not move between
//! threads; samples pass through two queues in the call's 48 kHz mono.

use std::collections::VecDeque;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};
use serde::Serialize;

use super::codec::RATE;
use super::mix::{Resampler, to_mono};
use crate::sync::lock;

/// A queue holds at most one second.
const MOST: usize = RATE as usize;
/// Longest device ID or name kept.
const MAX_TEXT: usize = 512;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceProblem {
    NoMicrophone,
    NoSpeakers,
    /// The system does not let the launcher use the microphone.
    MicrophoneDenied,
    /// Another program holds the device.
    Busy,
    /// The device was unplugged.
    Gone,
    Failed,
}

fn problem(error: &cpal::Error, missing: DeviceProblem) -> DeviceProblem {
    match error.kind() {
        cpal::ErrorKind::PermissionDenied => DeviceProblem::MicrophoneDenied,
        cpal::ErrorKind::DeviceBusy => DeviceProblem::Busy,
        cpal::ErrorKind::DeviceNotAvailable => DeviceProblem::Gone,
        cpal::ErrorKind::HostUnavailable => missing,
        _ => DeviceProblem::Failed,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub default: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Devices {
    pub inputs: Vec<DeviceInfo>,
    pub outputs: Vec<DeviceInfo>,
}

fn clip(text: String) -> String {
    text.chars().take(MAX_TEXT).collect()
}

fn info(device: &cpal::Device, default: Option<&cpal::DeviceId>) -> Option<DeviceInfo> {
    let id = device.id().ok()?;
    let name = device
        .description()
        .map(|d| d.name().to_owned())
        .unwrap_or_else(|_| device.to_string());
    Some(DeviceInfo {
        default: default == Some(&id),
        id: clip(id.to_string()),
        name: clip(name),
    })
}

/// The devices there are now (blocking: some systems take a while).
pub fn list() -> Devices {
    let host = cpal::default_host();
    let default_in = host.default_input_device().and_then(|d| d.id().ok());
    let default_out = host.default_output_device().and_then(|d| d.id().ok());
    Devices {
        inputs: host
            .input_devices()
            .map(|d| {
                d.filter_map(|d| info(&d, default_in.as_ref()))
                    .take(64)
                    .collect()
            })
            .unwrap_or_default(),
        outputs: host
            .output_devices()
            .map(|d| {
                d.filter_map(|d| info(&d, default_out.as_ref()))
                    .take(64)
                    .collect()
            })
            .unwrap_or_default(),
    }
}

/// The chosen device, or the system's default when none is chosen or the
/// chosen one is gone.
fn pick(host: &cpal::Host, chosen: Option<&str>, input: bool) -> Option<cpal::Device> {
    let chosen = chosen
        .filter(|id| id.len() <= MAX_TEXT)
        .and_then(|id| id.parse::<cpal::DeviceId>().ok())
        .and_then(|id| host.device_by_id(&id));
    chosen.or_else(|| {
        if input {
            host.default_input_device()
        } else {
            host.default_output_device()
        }
    })
}

/// The queues between the devices and the call.
#[derive(Clone, Default)]
pub struct Queues {
    /// From the microphone.
    pub input: Arc<Mutex<VecDeque<f32>>>,
    /// To the speakers.
    pub output: Arc<Mutex<VecDeque<f32>>>,
    /// What went wrong with a device while it ran.
    pub problem: Arc<Mutex<Option<DeviceProblem>>>,
}

impl Queues {
    pub fn take_input(&self) -> Vec<f32> {
        lock(&self.input).drain(..).collect()
    }

    pub fn queued_output(&self) -> usize {
        lock(&self.output).len()
    }

    pub fn play(&self, samples: &[f32]) {
        let mut queue = lock(&self.output);
        queue.extend(samples);
        let over = queue.len().saturating_sub(MOST);
        queue.drain(..over);
    }
}

/// Open devices; dropping it closes them.
pub struct Audio {
    stop: Option<mpsc::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.stop.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(target_os = "android")]
struct CallAudioGuard;

#[cfg(target_os = "android")]
impl CallAudioGuard {
    fn enter() -> Self {
        super::phone::start_call_audio();
        Self
    }
}

#[cfg(target_os = "android")]
impl Drop for CallAudioGuard {
    fn drop(&mut self) {
        super::phone::stop_call_audio();
    }
}

#[cfg(target_os = "android")]
#[allow(dead_code)]
enum AndroidOpened {
    Voice(android_voice::Streams),
    Cpal(cpal::Stream, cpal::Stream),
}

#[cfg(target_os = "android")]
fn open_android(
    input: Option<&str>,
    output: Option<&str>,
    queues: &Queues,
) -> Result<AndroidOpened, DeviceProblem> {
    let slot = Arc::clone(&queues.problem);
    let on_error: Arc<dyn Fn(bool) + Send + Sync> = Arc::new(move |disconnected| {
        if disconnected {
            *lock(&slot) = Some(DeviceProblem::Gone);
        } else {
            *lock(&slot) = Some(DeviceProblem::Failed);
        }
    });
    if let Ok(opened) = android_voice::open(
        Arc::clone(&queues.input),
        Arc::clone(&queues.output),
        on_error,
    ) {
        super::phone::attach_echo_canceler(opened.session_id());
        return Ok(AndroidOpened::Voice(opened));
    }
    streams(input, output, queues)
        .map(|(in_stream, out_stream)| AndroidOpened::Cpal(in_stream, out_stream))
}

/// Opens the microphone and the speakers into `queues`.
pub fn open(
    input: Option<String>,
    output: Option<String>,
    queues: Queues,
) -> Result<Audio, DeviceProblem> {
    // A phone records only once the player allows it (`phone.rs`): asked here, before
    // anything opens.
    #[cfg(target_os = "android")]
    if !super::phone::microphone_allowed() {
        return Err(DeviceProblem::MicrophoneDenied);
    }
    let (ready_tx, ready) = mpsc::channel();
    let (stop, stopped) = mpsc::channel::<()>();
    let thread = std::thread::Builder::new()
        .name("voice-devices".into())
        .spawn(move || {
            #[cfg(target_os = "android")]
            let _call_audio = CallAudioGuard::enter();
            #[cfg(target_os = "android")]
            let opened = open_android(input.as_deref(), output.as_deref(), &queues);
            #[cfg(not(target_os = "android"))]
            let opened = streams(input.as_deref(), output.as_deref(), &queues);
            let ok = opened.is_ok();
            let _ = ready_tx.send(opened.as_ref().map(|_| ()).map_err(|p| *p));
            if ok {
                // Until the call drops its `Audio`.
                let _ = stopped.recv();
            }
            drop(opened);
        })
        .map_err(|_| DeviceProblem::Failed)?;
    match ready.recv() {
        Ok(Ok(())) => Ok(Audio {
            stop: Some(stop),
            thread: Some(thread),
        }),
        Ok(Err(problem)) => {
            let _ = thread.join();
            Err(problem)
        }
        Err(_) => Err(DeviceProblem::Failed),
    }
}

fn streams(
    input: Option<&str>,
    output: Option<&str>,
    queues: &Queues,
) -> Result<(cpal::Stream, cpal::Stream), DeviceProblem> {
    let host = cpal::default_host();
    let mic = pick(&host, input, true).ok_or(DeviceProblem::NoMicrophone)?;
    let speakers = pick(&host, output, false).ok_or(DeviceProblem::NoSpeakers)?;
    let input = input_stream(&mic, queues)?;
    let output = output_stream(&speakers, queues)?;
    input
        .play()
        .map_err(|e| problem(&e, DeviceProblem::NoMicrophone))?;
    output
        .play()
        .map_err(|e| problem(&e, DeviceProblem::NoSpeakers))?;
    Ok((input, output))
}

/// Maps a running stream's error to a problem to show, or `None` when the
/// stream keeps running (buffer glitches, rerouting, scheduling priority).
fn stream_problem(error: &cpal::Error) -> Option<DeviceProblem> {
    match error.kind() {
        cpal::ErrorKind::DeviceChanged
        | cpal::ErrorKind::Xrun
        | cpal::ErrorKind::RealtimeDenied => None,
        _ => Some(problem(error, DeviceProblem::Gone)),
    }
}

fn on_error(queues: &Queues) -> impl FnMut(cpal::Error) + Send + 'static {
    let slot = Arc::clone(&queues.problem);
    move |error| {
        if let Some(found) = stream_problem(&error) {
            *lock(&slot) = Some(found);
        }
    }
}

fn input_stream(device: &cpal::Device, queues: &Queues) -> Result<cpal::Stream, DeviceProblem> {
    let missing = DeviceProblem::NoMicrophone;
    let supported = device
        .default_input_config()
        .map_err(|e| problem(&e, missing))?;
    let config = supported.config();
    macro_rules! build {
        ($t:ty) => {
            capture::<$t>(device, config, queues)
        };
    }
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build!(f32),
        SampleFormat::I16 => build!(i16),
        SampleFormat::U16 => build!(u16),
        SampleFormat::I32 => build!(i32),
        SampleFormat::I8 => build!(i8),
        SampleFormat::U8 => build!(u8),
        _ => return Err(DeviceProblem::Failed),
    };
    stream.map_err(|e| problem(&e, missing))
}

fn capture<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    queues: &Queues,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels.max(1));
    let mut resampler = Resampler::new(config.sample_rate, RATE);
    let queue = Arc::clone(&queues.input);
    let mut out = Vec::new();
    device.build_input_stream::<T, _, _>(
        config,
        move |data: &[T], _| {
            let samples: Vec<f32> = data.iter().map(|s| f32::from_sample(*s)).collect();
            out.clear();
            resampler.push(&to_mono(&samples, channels), &mut out);
            let mut queue = lock(&queue);
            queue.extend(&out);
            let over = queue.len().saturating_sub(MOST);
            queue.drain(..over);
        },
        on_error(queues),
        None,
    )
}

fn output_stream(device: &cpal::Device, queues: &Queues) -> Result<cpal::Stream, DeviceProblem> {
    let missing = DeviceProblem::NoSpeakers;
    let supported = device
        .default_output_config()
        .map_err(|e| problem(&e, missing))?;
    let config = supported.config();
    macro_rules! build {
        ($t:ty) => {
            playback::<$t>(device, config, queues)
        };
    }
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build!(f32),
        SampleFormat::I16 => build!(i16),
        SampleFormat::U16 => build!(u16),
        SampleFormat::I32 => build!(i32),
        SampleFormat::I8 => build!(i8),
        SampleFormat::U8 => build!(u8),
        _ => return Err(DeviceProblem::Failed),
    };
    stream.map_err(|e| problem(&e, missing))
}

fn playback<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    queues: &Queues,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = usize::from(config.channels.max(1));
    let mut resampler = Resampler::new(RATE, config.sample_rate);
    let queue = Arc::clone(&queues.output);
    let mut ready: VecDeque<f32> = VecDeque::new();
    let mut chunk = Vec::new();
    device.build_output_stream::<T, _, _>(
        config,
        move |data: &mut [T], _| {
            let frames = data.len() / channels;
            // Enough of the call's sound, at the device's rate, to fill it.
            if ready.len() < frames {
                let mut queue = lock(&queue);
                let needed = frames.saturating_sub(ready.len());
                let take = (needed * RATE as usize / config.sample_rate.max(1) as usize + 2)
                    .min(queue.len());
                let pcm: Vec<f32> = queue.drain(..take).collect();
                drop(queue);
                chunk.clear();
                resampler.push(&pcm, &mut chunk);
                ready.extend(&chunk);
            }
            for frame in data.chunks_mut(channels) {
                let sample = ready.pop_front().unwrap_or(0.0);
                for out in frame {
                    *out = T::from_sample(sample);
                }
            }
        },
        on_error(queues),
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_fatal_stream_notifications_leave_no_problem() {
        let queues = Queues::default();
        let mut handle = on_error(&queues);
        for kind in [
            cpal::ErrorKind::Xrun,
            cpal::ErrorKind::DeviceChanged,
            cpal::ErrorKind::RealtimeDenied,
        ] {
            handle(cpal::Error::new(kind));
            assert_eq!(*lock(&queues.problem), None, "{kind:?}");
        }
    }

    #[test]
    fn fatal_stream_errors_record_their_problem() {
        for (kind, expected) in [
            (cpal::ErrorKind::DeviceNotAvailable, DeviceProblem::Gone),
            (cpal::ErrorKind::HostUnavailable, DeviceProblem::Gone),
            (cpal::ErrorKind::DeviceBusy, DeviceProblem::Busy),
            (
                cpal::ErrorKind::PermissionDenied,
                DeviceProblem::MicrophoneDenied,
            ),
            (cpal::ErrorKind::StreamInvalidated, DeviceProblem::Failed),
            (cpal::ErrorKind::BackendError, DeviceProblem::Failed),
        ] {
            assert_eq!(
                stream_problem(&cpal::Error::new(kind)),
                Some(expected),
                "{kind:?}"
            );
        }
    }
}

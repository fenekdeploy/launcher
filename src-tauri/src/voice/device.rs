//! The microphone and speakers through cpal (WASAPI, CoreAudio, ALSA with
//! PulseAudio or PipeWire behind it). Their streams live on a thread of
//! their own, because on some systems a stream may not move between
//! threads; samples pass through two queues in the call's 48 kHz mono.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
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
    /// Set when the system moved or ended a stream (headphones plugged in or out, a
    /// Bluetooth headset switching to its call mode): the device thread opens both
    /// streams again on what the system uses now.
    reopen: Arc<AtomicBool>,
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

/// How often the device thread looks for streams the system moved or ended, how long it
/// lets the new device settle, and how many times a call opens them again.
const REOPEN_LOOK: std::time::Duration = std::time::Duration::from_millis(250);
const REOPEN_PAUSE: std::time::Duration = std::time::Duration::from_millis(300);
const MAX_REOPENS: u32 = 20;
/// Opens tried for one change of device, the pause doubling after each refusal.
const OPEN_TRIES: u32 = 3;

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
    let again = Arc::clone(&queues.reopen);
    let on_error: Arc<dyn Fn(bool) + Send + Sync> = Arc::new(move |disconnected| {
        // Headphones plugged in or out end Android's streams: the device thread opens
        // them again on what the phone plays and records through now (`open`).
        if disconnected {
            again.store(true, Ordering::SeqCst);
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

/// Reads macOS's microphone permission (`AVCaptureDevice`'s status for audio, "soun").
/// JavaScript for Automation leaves `$.AVCaptureDevice` and `$.AVMediaTypeAudio` undefined
/// even after the import, so the class is looked up by name; on our Mac this gave the
/// same answer as Swift (workflow "macOS microphone permission").
#[cfg(target_os = "macos")]
const MAC_MICROPHONE_STATUS: &str = "ObjC.import('AVFoundation'); Number($.NSClassFromString('AVCaptureDevice').authorizationStatusForMediaType('soun'))";

/// Whether macOS said no to the launcher's microphone (Privacy & Security, Microphone).
/// CoreAudio then starts the stream anyway and hands it silence, so the call would sit
/// quiet with no word why. The answer comes through `osascript`, which macOS asks for
/// the program that started it: the launcher. Not asked yet is no refusal, as the first
/// stream makes macOS ask the player.
#[cfg(target_os = "macos")]
fn mac_microphone_refused() -> bool {
    use std::io::Read;
    use std::process::{Command, Stdio};
    let Ok(mut child) = Command::new("/usr/bin/osascript")
        .args(["-l", "JavaScript", "-e", MAC_MICROPHONE_STATUS])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < until => {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
    let mut answer = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.by_ref().take(64).read_to_string(&mut answer);
    }
    refused_status(&answer)
}

/// `AVAuthorizationStatus` restricted (1) or denied (2).
#[cfg(any(target_os = "macos", test))]
fn refused_status(answer: &str) -> bool {
    matches!(answer.trim(), "1" | "2")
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
    #[cfg(target_os = "macos")]
    if mac_microphone_refused() {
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
            let open_now = || open_android(input.as_deref(), output.as_deref(), &queues);
            #[cfg(not(target_os = "android"))]
            let open_now = || streams(input.as_deref(), output.as_deref(), &queues);
            let opened = open_now();
            let _ = ready_tx.send(opened.as_ref().map(|_| ()).map_err(|p| *p));
            if let Ok(opened) = opened {
                keep_open(opened, open_now, &stopped, &queues);
            }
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

/// Holds the streams until the call drops its `Audio`, opening them again whenever the
/// system moved or ended them for a change of device, at most [`MAX_REOPENS`] times.
///
/// The old streams' own errors as they end, and the device's settling, belong to the
/// change being handled: the flag is cleared after the pause, not before the drop, so they
/// do not ask for a second reopen. A device still settling (a Bluetooth profile switch)
/// can refuse the first open, so each change tries [`OPEN_TRIES`] times, waiting longer
/// each time, before the call shows the problem.
fn keep_open<T>(
    opened: T,
    mut open_now: impl FnMut() -> Result<T, DeviceProblem>,
    stopped: &mpsc::Receiver<()>,
    queues: &Queues,
) {
    // False once the call has ended during a pause.
    let wait = |pause| {
        matches!(
            stopped.recv_timeout(pause),
            Err(mpsc::RecvTimeoutError::Timeout)
        )
    };
    let mut current = Some(opened);
    let mut reopened = 0;
    while wait(REOPEN_LOOK) {
        if !queues.reopen.load(Ordering::SeqCst) {
            continue;
        }
        drop(current.take());
        if !wait(REOPEN_PAUSE) {
            return;
        }
        queues.reopen.store(false, Ordering::SeqCst);
        if reopened >= MAX_REOPENS {
            *lock(&queues.problem) = Some(DeviceProblem::Gone);
            continue;
        }
        reopened += 1;
        let mut failed = None;
        for attempt in 0..OPEN_TRIES {
            if attempt > 0 && !wait(REOPEN_PAUSE * (1 << attempt)) {
                return;
            }
            match open_now() {
                Ok(again) => {
                    current = Some(again);
                    failed = None;
                    break;
                }
                Err(problem) => failed = Some(problem),
            }
        }
        *lock(&queues.problem) = failed;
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

/// What a running stream's error asks for.
#[derive(Debug, PartialEq, Eq)]
enum StreamEvent {
    /// The stream keeps running (a buffer glitch, no real-time priority).
    Keep,
    /// The system moved the stream to another device, ended it for one (Windows ends
    /// it when the default changes) or changed the device's rate (a Bluetooth headset
    /// switching to its call mode on macOS): open both streams again on what the system
    /// uses now, so the microphone and the speakers follow it together.
    Reopen,
    Problem(DeviceProblem),
}

fn stream_event(error: &cpal::Error) -> StreamEvent {
    match error.kind() {
        cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied => StreamEvent::Keep,
        cpal::ErrorKind::DeviceChanged
        | cpal::ErrorKind::DeviceNotAvailable
        | cpal::ErrorKind::StreamInvalidated => StreamEvent::Reopen,
        _ => StreamEvent::Problem(problem(error, DeviceProblem::Gone)),
    }
}

fn on_error(queues: &Queues) -> impl FnMut(cpal::Error) + Send + 'static {
    let slot = Arc::clone(&queues.problem);
    let reopen = Arc::clone(&queues.reopen);
    move |error| match stream_event(&error) {
        StreamEvent::Keep => {}
        StreamEvent::Reopen => reopen.store(true, Ordering::SeqCst),
        StreamEvent::Problem(found) => *lock(&slot) = Some(found),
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
    fn only_restricted_and_denied_refuse_the_microphone() {
        for (answer, refused) in [
            ("0\n", false),
            ("1\n", true),
            ("2\n", true),
            ("3\n", false),
            ("", false),
            ("error", false),
            ("22", false),
        ] {
            assert_eq!(refused_status(answer), refused, "{answer:?}");
        }
    }

    #[test]
    fn glitches_leave_the_streams_alone() {
        let queues = Queues::default();
        let mut handle = on_error(&queues);
        for kind in [cpal::ErrorKind::Xrun, cpal::ErrorKind::RealtimeDenied] {
            handle(cpal::Error::new(kind));
            assert_eq!(*lock(&queues.problem), None, "{kind:?}");
            assert!(!queues.reopen.load(Ordering::SeqCst), "{kind:?}");
        }
    }

    #[test]
    fn a_change_of_device_opens_the_streams_again_without_a_problem() {
        for kind in [
            cpal::ErrorKind::DeviceChanged,
            cpal::ErrorKind::DeviceNotAvailable,
            cpal::ErrorKind::StreamInvalidated,
        ] {
            let queues = Queues::default();
            on_error(&queues)(cpal::Error::new(kind));
            assert_eq!(*lock(&queues.problem), None, "{kind:?}");
            assert!(queues.reopen.load(Ordering::SeqCst), "{kind:?}");
        }
    }

    #[test]
    fn fatal_stream_errors_record_their_problem() {
        for (kind, expected) in [
            (cpal::ErrorKind::HostUnavailable, DeviceProblem::Gone),
            (cpal::ErrorKind::DeviceBusy, DeviceProblem::Busy),
            (
                cpal::ErrorKind::PermissionDenied,
                DeviceProblem::MicrophoneDenied,
            ),
            (cpal::ErrorKind::BackendError, DeviceProblem::Failed),
        ] {
            assert_eq!(
                stream_event(&cpal::Error::new(kind)),
                StreamEvent::Problem(expected),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn keep_open_opens_again_and_clears_the_shown_problem() {
        let queues = Queues::default();
        let (stop, stopped) = mpsc::channel::<()>();
        let opens = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let counted = Arc::clone(&opens);
        let watched = queues.clone();
        let thread = std::thread::spawn(move || {
            keep_open(
                (),
                || {
                    counted.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                },
                &stopped,
                &watched,
            );
        });
        *lock(&queues.problem) = Some(DeviceProblem::Gone);
        queues.reopen.store(true, Ordering::SeqCst);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while opens.load(Ordering::SeqCst) == 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        drop(stop);
        thread.join().unwrap();
        assert_eq!(opens.load(Ordering::SeqCst), 1);
        assert_eq!(*lock(&queues.problem), None);
    }

    #[test]
    fn keep_open_tries_again_when_the_device_is_still_settling() {
        let queues = Queues::default();
        let (stop, stopped) = mpsc::channel::<()>();
        let opens = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let counted = Arc::clone(&opens);
        let watched = queues.clone();
        let thread = std::thread::spawn(move || {
            keep_open(
                (),
                || match counted.fetch_add(1, Ordering::SeqCst) {
                    0 => Err(DeviceProblem::NoSpeakers),
                    _ => Ok(()),
                },
                &stopped,
                &watched,
            );
        });
        queues.reopen.store(true, Ordering::SeqCst);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while opens.load(Ordering::SeqCst) < 2 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // Long enough for a wrongly shown problem to be seen.
        std::thread::sleep(std::time::Duration::from_millis(100));
        drop(stop);
        thread.join().unwrap();
        assert_eq!(opens.load(Ordering::SeqCst), 2);
        assert_eq!(*lock(&queues.problem), None);
    }

    /// Streams whose end reports an error, as a device switch does.
    struct Noisy(Queues);
    impl Drop for Noisy {
        fn drop(&mut self) {
            self.0.reopen.store(true, Ordering::SeqCst);
        }
    }

    #[test]
    fn keep_open_reopens_once_for_one_change() {
        let queues = Queues::default();
        let (stop, stopped) = mpsc::channel::<()>();
        let opens = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let counted = Arc::clone(&opens);
        let watched = queues.clone();
        let made = queues.clone();
        let thread = std::thread::spawn(move || {
            keep_open(
                Noisy(made.clone()),
                || {
                    counted.fetch_add(1, Ordering::SeqCst);
                    Ok(Noisy(made.clone()))
                },
                &stopped,
                &watched,
            );
        });
        queues.reopen.store(true, Ordering::SeqCst);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while opens.load(Ordering::SeqCst) == 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        // A few more looks, in which a second reopen would show.
        std::thread::sleep(REOPEN_LOOK * 4);
        drop(stop);
        thread.join().unwrap();
        assert_eq!(opens.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn keep_open_stops_after_too_many_changes() {
        let queues = Queues::default();
        let (stop, stopped) = mpsc::channel::<()>();
        let watched = queues.clone();
        let thread = std::thread::spawn(move || {
            keep_open((), || Err(DeviceProblem::NoMicrophone), &stopped, &watched);
        });
        queues.reopen.store(true, Ordering::SeqCst);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while *lock(&queues.problem) != Some(DeviceProblem::NoMicrophone)
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        drop(stop);
        thread.join().unwrap();
        assert_eq!(*lock(&queues.problem), Some(DeviceProblem::NoMicrophone));
    }
}

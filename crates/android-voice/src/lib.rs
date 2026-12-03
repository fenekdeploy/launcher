//! Voice-communication AAudio streams on Android.
//!
//! cpal's AAudio host opens generic/media streams without setting Android's
//! `VOICE_COMMUNICATION` preset or allocating an audio session ID, so the phone's
//! hardware acoustic echo canceller stays inactive during speakerphone calls.
//! This small crate isolates the AAudio C FFI outside `src-tauri` (which forbids
//! unsafe code), loading the API 28 voice-communication
//! setters dynamically via `dlsym` so the binary stays compatible with minSdk 26
//! while enabling hardware AEC on Android 9+.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

/// The call's internal sample rate, Hz (matches `voice::codec::RATE`).
pub const RATE: u32 = 48_000;
/// At most one second buffered in either queue.
pub const MOST: usize = RATE as usize;

/// Linear resampler between device sample rate and 48 kHz voice rate.
pub struct Resampler {
    step: f64,
    at: f64,
    last: f32,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        Self {
            step: f64::from(from.max(1)) / f64::from(to.max(1)),
            at: 0.0,
            last: 0.0,
        }
    }

    pub fn push(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if (self.step - 1.0).abs() < f64::EPSILON {
            out.extend_from_slice(input);
            return;
        }
        for &sample in input {
            while self.at < 1.0 {
                let t = self.at as f32;
                out.push(self.last + (sample - self.last) * t);
                self.at += self.step;
            }
            self.at -= 1.0;
            self.last = sample;
        }
    }
}

/// Folds interleaved `channels` into mono samples in `out`.
pub fn fold_mono(input: &[f32], channels: usize, out: &mut Vec<f32>) {
    out.clear();
    let channels = channels.max(1);
    if channels == 1 {
        out.extend_from_slice(input);
        return;
    }
    let scale = 1.0 / channels as f32;
    for frame in input.chunks_exact(channels) {
        out.push(frame.iter().sum::<f32>() * scale);
    }
}

#[cfg(target_os = "android")]
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(not(target_os = "android"))]
#[allow(dead_code)]
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reason opening Android voice streams failed; callers fall back to cpal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenError {
    Unavailable,
    Failed,
}

#[cfg(target_os = "android")]
mod aaudio {
    use super::*;
    use std::ffi::{CStr, c_void};
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::ptr::null_mut;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

    // Stable Android NDK AAudio C ABI constants (AAudio.h, API 26 / API 28).
    const AAUDIO_OK: i32 = 0;
    const AAUDIO_DIRECTION_OUTPUT: i32 = 0;
    const AAUDIO_DIRECTION_INPUT: i32 = 1;
    const AAUDIO_FORMAT_PCM_FLOAT: i32 = 2;
    const AAUDIO_PERFORMANCE_MODE_NONE: i32 = 10;
    const AAUDIO_PERFORMANCE_MODE_LOW_LATENCY: i32 = 12;
    const AAUDIO_USAGE_VOICE_COMMUNICATION: i32 = 2;
    const AAUDIO_CONTENT_TYPE_SPEECH: i32 = 1;
    const AAUDIO_INPUT_PRESET_VOICE_COMMUNICATION: i32 = 7;
    const AAUDIO_SESSION_ID_ALLOCATE: i32 = 0;
    const AAUDIO_CALLBACK_RESULT_CONTINUE: i32 = 0;
    const AAUDIO_CALLBACK_RESULT_STOP: i32 = 1;
    const AAUDIO_ERROR_DISCONNECTED: i32 = -899;

    #[repr(C)]
    struct AAudioStreamBuilder {
        _private: [u8; 0],
    }

    #[repr(C)]
    struct AAudioStream {
        _private: [u8; 0],
    }

    type DataCallback = extern "C" fn(
        stream: *mut AAudioStream,
        user_data: *mut c_void,
        audio_data: *mut c_void,
        num_frames: i32,
    ) -> i32;

    type ErrorCallback =
        extern "C" fn(stream: *mut AAudioStream, user_data: *mut c_void, error: i32);

    struct Api {
        create_builder: unsafe extern "C" fn(*mut *mut AAudioStreamBuilder) -> i32,
        delete_builder: unsafe extern "C" fn(*mut AAudioStreamBuilder) -> i32,
        set_direction: unsafe extern "C" fn(*mut AAudioStreamBuilder, i32),
        set_sample_rate: unsafe extern "C" fn(*mut AAudioStreamBuilder, i32),
        set_channel_count: unsafe extern "C" fn(*mut AAudioStreamBuilder, i32),
        set_format: unsafe extern "C" fn(*mut AAudioStreamBuilder, i32),
        set_performance_mode: unsafe extern "C" fn(*mut AAudioStreamBuilder, i32),
        set_data_callback:
            unsafe extern "C" fn(*mut AAudioStreamBuilder, DataCallback, *mut c_void),
        set_error_callback:
            unsafe extern "C" fn(*mut AAudioStreamBuilder, ErrorCallback, *mut c_void),
        open_stream: unsafe extern "C" fn(*mut AAudioStreamBuilder, *mut *mut AAudioStream) -> i32,
        request_start: unsafe extern "C" fn(*mut AAudioStream) -> i32,
        request_stop: unsafe extern "C" fn(*mut AAudioStream) -> i32,
        close_stream: unsafe extern "C" fn(*mut AAudioStream) -> i32,
        get_sample_rate: unsafe extern "C" fn(*mut AAudioStream) -> i32,
        get_channel_count: unsafe extern "C" fn(*mut AAudioStream) -> i32,
        get_format: unsafe extern "C" fn(*mut AAudioStream) -> i32,
        // API 28+ optional symbols: present on Android 9+ for hardware AEC.
        set_usage: Option<unsafe extern "C" fn(*mut AAudioStreamBuilder, i32)>,
        set_content_type: Option<unsafe extern "C" fn(*mut AAudioStreamBuilder, i32)>,
        set_input_preset: Option<unsafe extern "C" fn(*mut AAudioStreamBuilder, i32)>,
        set_session_id: Option<unsafe extern "C" fn(*mut AAudioStreamBuilder, i32)>,
        get_session_id: Option<unsafe extern "C" fn(*mut AAudioStream) -> i32>,
    }

    // SAFETY: Function pointers resolved from libaaudio.so live for the process lifetime
    // and are safe to invoke from any thread per the AAudio C API.
    #[allow(unsafe_code)]
    unsafe impl Send for Api {}
    // SAFETY: Same as `Send`; `Api` is immutable after initialization.
    #[allow(unsafe_code)]
    unsafe impl Sync for Api {}

    #[allow(unsafe_code)]
    unsafe fn sym<T: Copy>(lib: *mut c_void, name: &CStr) -> Option<T> {
        // SAFETY: `lib` is a valid dlopen handle and `name` is a NUL-terminated C string.
        let ptr = unsafe { libc::dlsym(lib, name.as_ptr()) };
        if ptr.is_null() {
            return None;
        }
        // SAFETY: `T` is a C function pointer matching the AAudio ABI for `name`.
        Some(unsafe { std::mem::transmute_copy(&ptr) })
    }

    #[allow(unsafe_code)]
    fn api() -> Option<&'static Api> {
        static API: OnceLock<Option<Api>> = OnceLock::new();
        API.get_or_init(|| {
            // SAFETY: Loading the system AAudio shared library by constant NUL-terminated name.
            // Kept loaded for the lifetime of the process so resolved function pointers stay valid.
            let lib = unsafe {
                libc::dlopen(c"libaaudio.so".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL)
            };
            if lib.is_null() {
                return None;
            }
            // SAFETY: Each symbol signature matches Android NDK `AAudio.h`.
            unsafe {
                Some(Api {
                    create_builder: sym(lib, c"AAudio_createStreamBuilder")?,
                    delete_builder: sym(lib, c"AAudioStreamBuilder_delete")?,
                    set_direction: sym(lib, c"AAudioStreamBuilder_setDirection")?,
                    set_sample_rate: sym(lib, c"AAudioStreamBuilder_setSampleRate")?,
                    set_channel_count: sym(lib, c"AAudioStreamBuilder_setChannelCount")?,
                    set_format: sym(lib, c"AAudioStreamBuilder_setFormat")?,
                    set_performance_mode: sym(lib, c"AAudioStreamBuilder_setPerformanceMode")?,
                    set_data_callback: sym(lib, c"AAudioStreamBuilder_setDataCallback")?,
                    set_error_callback: sym(lib, c"AAudioStreamBuilder_setErrorCallback")?,
                    open_stream: sym(lib, c"AAudioStreamBuilder_openStream")?,
                    request_start: sym(lib, c"AAudioStream_requestStart")?,
                    request_stop: sym(lib, c"AAudioStream_requestStop")?,
                    close_stream: sym(lib, c"AAudioStream_close")?,
                    get_sample_rate: sym(lib, c"AAudioStream_getSampleRate")?,
                    get_channel_count: sym(lib, c"AAudioStream_getChannelCount")?,
                    get_format: sym(lib, c"AAudioStream_getFormat")?,
                    set_usage: sym(lib, c"AAudioStreamBuilder_setUsage"),
                    set_content_type: sym(lib, c"AAudioStreamBuilder_setContentType"),
                    set_input_preset: sym(lib, c"AAudioStreamBuilder_setInputPreset"),
                    set_session_id: sym(lib, c"AAudioStreamBuilder_setSessionId"),
                    get_session_id: sym(lib, c"AAudioStream_getSessionId"),
                })
            }
        })
        .as_ref()
    }

    struct InputState {
        queue: Arc<Mutex<VecDeque<f32>>>,
        on_error: Arc<dyn Fn(bool) + Send + Sync>,
        rate: AtomicU32,
        channels: AtomicUsize,
        resampler: Mutex<Option<Resampler>>,
        mono: Mutex<Vec<f32>>,
        out: Mutex<Vec<f32>>,
    }

    struct OutputState {
        queue: Arc<Mutex<VecDeque<f32>>>,
        on_error: Arc<dyn Fn(bool) + Send + Sync>,
        rate: AtomicU32,
        channels: AtomicUsize,
        resampler: Mutex<Option<Resampler>>,
        ready: Mutex<VecDeque<f32>>,
        chunk: Mutex<Vec<f32>>,
    }

    #[allow(unsafe_code)]
    extern "C" fn input_data_cb(
        _stream: *mut AAudioStream,
        user_data: *mut c_void,
        audio_data: *mut c_void,
        num_frames: i32,
    ) -> i32 {
        if user_data.is_null() || audio_data.is_null() || num_frames <= 0 {
            return AAUDIO_CALLBACK_RESULT_CONTINUE;
        }
        let result = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: `user_data` points to a live `InputState` owned by `Stream` until
            // after `AAudioStream_close` completes.
            let state = unsafe { &*(user_data as *const InputState) };
            let channels = state.channels.load(Ordering::Acquire).max(1);
            let rate = state.rate.load(Ordering::Acquire).max(1);
            let Some(samples_len) = usize::try_from(num_frames)
                .ok()
                .and_then(|f| f.checked_mul(channels))
            else {
                return AAUDIO_CALLBACK_RESULT_STOP;
            };
            // SAFETY: AAudio guarantees `audio_data` holds `num_frames * channels` `f32`
            // samples because the stream format was verified to be `AAUDIO_FORMAT_PCM_FLOAT`.
            let samples =
                unsafe { std::slice::from_raw_parts(audio_data.cast::<f32>(), samples_len) };
            let mut mono = lock(&state.mono);
            fold_mono(samples, channels, &mut mono);
            let mut out = lock(&state.out);
            out.clear();
            let mut resampler = lock(&state.resampler);
            resampler
                .get_or_insert_with(|| Resampler::new(rate, RATE))
                .push(&mono, &mut out);
            let mut queue = lock(&state.queue);
            queue.extend(out.iter().copied());
            let over = queue.len().saturating_sub(MOST);
            queue.drain(..over);
            AAUDIO_CALLBACK_RESULT_CONTINUE
        }));
        result.unwrap_or(AAUDIO_CALLBACK_RESULT_STOP)
    }

    #[allow(unsafe_code)]
    extern "C" fn input_error_cb(_stream: *mut AAudioStream, user_data: *mut c_void, error: i32) {
        if user_data.is_null() {
            return;
        }
        let _ = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: `user_data` points to `InputState` kept alive until `AAudioStream_close`.
            let state = unsafe { &*(user_data as *const InputState) };
            (state.on_error)(error == AAUDIO_ERROR_DISCONNECTED);
        }));
    }

    #[allow(unsafe_code)]
    extern "C" fn output_data_cb(
        _stream: *mut AAudioStream,
        user_data: *mut c_void,
        audio_data: *mut c_void,
        num_frames: i32,
    ) -> i32 {
        if user_data.is_null() || audio_data.is_null() || num_frames <= 0 {
            return AAUDIO_CALLBACK_RESULT_CONTINUE;
        }
        let result = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: `user_data` points to a live `OutputState` owned by `Stream` until
            // after `AAudioStream_close` completes.
            let state = unsafe { &*(user_data as *const OutputState) };
            let channels = state.channels.load(Ordering::Acquire).max(1);
            let rate = state.rate.load(Ordering::Acquire).max(1);
            let Ok(frames) = usize::try_from(num_frames) else {
                return AAUDIO_CALLBACK_RESULT_STOP;
            };
            let Some(samples_len) = frames.checked_mul(channels) else {
                return AAUDIO_CALLBACK_RESULT_STOP;
            };
            // SAFETY: AAudio guarantees `audio_data` holds `num_frames * channels` writable
            // `f32` samples because the stream format was verified to be `AAUDIO_FORMAT_PCM_FLOAT`.
            let data =
                unsafe { std::slice::from_raw_parts_mut(audio_data.cast::<f32>(), samples_len) };
            let mut ready = lock(&state.ready);
            if ready.len() < frames {
                let mut queue = lock(&state.queue);
                let needed = frames.saturating_sub(ready.len());
                let take = (needed * RATE as usize / rate as usize + 2).min(queue.len());
                let pcm: Vec<f32> = queue.drain(..take).collect();
                drop(queue);
                let mut chunk = lock(&state.chunk);
                chunk.clear();
                let mut resampler = lock(&state.resampler);
                resampler
                    .get_or_insert_with(|| Resampler::new(RATE, rate))
                    .push(&pcm, &mut chunk);
                ready.extend(chunk.iter().copied());
            }
            for frame in data.chunks_exact_mut(channels) {
                let sample = ready.pop_front().unwrap_or(0.0);
                for slot in frame {
                    *slot = sample;
                }
            }
            AAUDIO_CALLBACK_RESULT_CONTINUE
        }));
        result.unwrap_or(AAUDIO_CALLBACK_RESULT_STOP)
    }

    #[allow(unsafe_code)]
    extern "C" fn output_error_cb(_stream: *mut AAudioStream, user_data: *mut c_void, error: i32) {
        if user_data.is_null() {
            return;
        }
        let _ = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: `user_data` points to `OutputState` kept alive until `AAudioStream_close`.
            let state = unsafe { &*(user_data as *const OutputState) };
            (state.on_error)(error == AAUDIO_ERROR_DISCONNECTED);
        }));
    }

    struct RawStream<S> {
        api: &'static Api,
        stream: *mut AAudioStream,
        state: *mut S,
    }

    impl<S> Drop for RawStream<S> {
        #[allow(unsafe_code)]
        fn drop(&mut self) {
            // SAFETY: Stopping and closing the AAudio stream waits for all callbacks to
            // finish before we reclaim the heap-allocated callback state.
            unsafe {
                let _ = (self.api.request_stop)(self.stream);
                let _ = (self.api.close_stream)(self.stream);
                drop(Box::from_raw(self.state));
            }
        }
    }

    #[allow(unsafe_code)]
    fn open_stream_with_fallback<S>(
        api: &'static Api,
        direction: i32,
        data_cb: DataCallback,
        error_cb: ErrorCallback,
        make_state: impl Fn() -> Box<S>,
    ) -> Result<(RawStream<S>, u32, usize, i32), OpenError> {
        for perf_mode in [
            AAUDIO_PERFORMANCE_MODE_LOW_LATENCY,
            AAUDIO_PERFORMANCE_MODE_NONE,
        ] {
            let mut builder: *mut AAudioStreamBuilder = null_mut();
            // SAFETY: Passing a valid out-pointer to `AAudio_createStreamBuilder`.
            if unsafe { (api.create_builder)(&mut builder) } != AAUDIO_OK || builder.is_null() {
                return Err(OpenError::Failed);
            }
            let state_ptr = Box::into_raw(make_state());
            // SAFETY: `builder` is valid until `delete_builder` below.
            let (code, stream) = unsafe {
                (api.set_direction)(builder, direction);
                (api.set_sample_rate)(builder, RATE as i32);
                (api.set_channel_count)(builder, 1);
                (api.set_format)(builder, AAUDIO_FORMAT_PCM_FLOAT);
                (api.set_performance_mode)(builder, perf_mode);
                if let Some(set_usage) = api.set_usage {
                    set_usage(builder, AAUDIO_USAGE_VOICE_COMMUNICATION);
                }
                if let Some(set_content) = api.set_content_type {
                    set_content(builder, AAUDIO_CONTENT_TYPE_SPEECH);
                }
                if direction == AAUDIO_DIRECTION_INPUT {
                    if let Some(set_preset) = api.set_input_preset {
                        set_preset(builder, AAUDIO_INPUT_PRESET_VOICE_COMMUNICATION);
                    }
                    if let Some(set_session) = api.set_session_id {
                        set_session(builder, AAUDIO_SESSION_ID_ALLOCATE);
                    }
                }
                (api.set_data_callback)(builder, data_cb, state_ptr.cast());
                (api.set_error_callback)(builder, error_cb, state_ptr.cast());
                let mut stream: *mut AAudioStream = null_mut();
                let code = (api.open_stream)(builder, &mut stream);
                let _ = (api.delete_builder)(builder);
                (code, stream)
            };
            if code != AAUDIO_OK || stream.is_null() {
                // SAFETY: Stream was not opened, so no callbacks exist and we still own `state_ptr`.
                unsafe { drop(Box::from_raw(state_ptr)) };
                continue;
            }
            // SAFETY: `stream` is a freshly opened AAudio stream.
            let (format, rate, channels, session_id) = unsafe {
                (
                    (api.get_format)(stream),
                    (api.get_sample_rate)(stream),
                    (api.get_channel_count)(stream),
                    api.get_session_id.map_or(0, |f| f(stream)),
                )
            };
            let raw = RawStream {
                api,
                stream,
                state: state_ptr,
            };
            if format != AAUDIO_FORMAT_PCM_FLOAT || rate <= 0 || channels <= 0 {
                drop(raw);
                continue;
            }
            return Ok((raw, rate as u32, channels as usize, session_id));
        }
        Err(OpenError::Failed)
    }

    /// Running AAudio voice-communication streams; dropping stops and closes both.
    pub struct Streams {
        _input: RawStream<InputState>,
        _output: RawStream<OutputState>,
        session_id: i32,
    }

    impl Streams {
        /// Audio session ID allocated for the input stream (positive on Android 9+, 0 otherwise).
        pub fn session_id(&self) -> i32 {
            self.session_id
        }
    }

    /// Opens and starts Android AAudio voice-communication input and output streams.
    /// `on_error` receives `true` when AAudio reports `AAUDIO_ERROR_DISCONNECTED`
    /// (e.g. headphones plugged/unplugged) and `false` for other stream errors.
    #[allow(unsafe_code)]
    pub fn open(
        input_queue: Arc<Mutex<VecDeque<f32>>>,
        output_queue: Arc<Mutex<VecDeque<f32>>>,
        on_error: Arc<dyn Fn(bool) + Send + Sync>,
    ) -> Result<Streams, OpenError> {
        let api = api().ok_or(OpenError::Unavailable)?;
        let (input, in_rate, in_channels, session_id) = open_stream_with_fallback(
            api,
            AAUDIO_DIRECTION_INPUT,
            input_data_cb,
            input_error_cb,
            || {
                Box::new(InputState {
                    queue: Arc::clone(&input_queue),
                    on_error: Arc::clone(&on_error),
                    rate: AtomicU32::new(RATE),
                    channels: AtomicUsize::new(1),
                    resampler: Mutex::new(None),
                    mono: Mutex::new(Vec::new()),
                    out: Mutex::new(Vec::new()),
                })
            },
        )?;
        // SAFETY: `input.state` is alive and the stream has not been started yet.
        unsafe {
            (*input.state).rate.store(in_rate, Ordering::Release);
            (*input.state)
                .channels
                .store(in_channels, Ordering::Release);
        }
        let (output, out_rate, out_channels, _) = open_stream_with_fallback(
            api,
            AAUDIO_DIRECTION_OUTPUT,
            output_data_cb,
            output_error_cb,
            || {
                Box::new(OutputState {
                    queue: Arc::clone(&output_queue),
                    on_error: Arc::clone(&on_error),
                    rate: AtomicU32::new(RATE),
                    channels: AtomicUsize::new(1),
                    resampler: Mutex::new(None),
                    ready: Mutex::new(VecDeque::new()),
                    chunk: Mutex::new(Vec::new()),
                })
            },
        )?;
        // SAFETY: `output.state` is alive and the stream has not been started yet.
        unsafe {
            (*output.state).rate.store(out_rate, Ordering::Release);
            (*output.state)
                .channels
                .store(out_channels, Ordering::Release);
        }
        // SAFETY: Both streams are open and their callback state is fully initialized.
        unsafe {
            if (api.request_start)(input.stream) != AAUDIO_OK {
                return Err(OpenError::Failed);
            }
            if (api.request_start)(output.stream) != AAUDIO_OK {
                return Err(OpenError::Failed);
            }
        }
        Ok(Streams {
            _input: input,
            _output: output,
            session_id,
        })
    }
}

#[cfg(target_os = "android")]
pub use aaudio::{Streams, open};

/// Non-Android stub so workspace-wide checks compile cleanly everywhere.
#[cfg(not(target_os = "android"))]
pub struct Streams;

#[cfg(not(target_os = "android"))]
impl Streams {
    pub fn session_id(&self) -> i32 {
        0
    }
}

#[cfg(not(target_os = "android"))]
pub fn open(
    _input_queue: Arc<Mutex<VecDeque<f32>>>,
    _output_queue: Arc<Mutex<VecDeque<f32>>>,
    _on_error: Arc<dyn Fn(bool) + Send + Sync>,
) -> Result<Streams, OpenError> {
    Err(OpenError::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resampler_matches_target_sample_count() {
        for (from, to) in [(44_100, 48_000), (48_000, 44_100), (48_000, 48_000)] {
            let mut r = Resampler::new(from, to);
            let mut out = Vec::new();
            for _ in 0..10 {
                r.push(&vec![0.25; from as usize / 10], &mut out);
            }
            assert!((out.len() as i64 - to as i64).abs() <= 2);
            assert!(out[10..].iter().all(|s| (s - 0.25).abs() < 1e-4));
        }
    }

    #[test]
    fn fold_mono_averages_channels() {
        let mut out = Vec::new();
        fold_mono(&[1.0, 0.0, 0.5, 0.5, 9.0], 2, &mut out);
        assert_eq!(out, vec![0.5, 0.5]);
        fold_mono(&[0.2, -0.3], 1, &mut out);
        assert_eq!(out, vec![0.2, -0.3]);
    }
}

//! Single `cpal` output stream for the windowed loop (plan §3.6, §4 R7).
//!
//! One stream, one render callback; the callback mixes all active voices through the shared
//! [`AudioEngine`] handle into the device buffer with no per-voice allocations. Headless builds
//! and tests never call [`AudioOutput::open`] and render into `Vec<f32>` instead.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SizedSample};

use super::AudioEngine;

/// Live `cpal` output stream; dropping it stops audio output.
pub struct AudioOutput {
    _stream: cpal::Stream,
}

/// cpal's ALSA worker recovers a buffer underrun/overrun itself (`prepare()` + refill), and these
/// xruns occur sporadically on HDA devices, more often when the CPU is saturated (for example
/// software GL rendering). They are already-recovered glitches, so logging every one floods the
/// terminal with no action item; every other stream error is still reported.
fn should_log_stream_error(kind: cpal::ErrorKind) -> bool {
    !matches!(kind, cpal::ErrorKind::Xrun)
}

impl AudioOutput {
    /// Opens one output stream on the default host/device, configures the engine to the device
    /// sample rate and starts the mixer callback. Returns a descriptive error when no output
    /// device is available (the windowed loop logs it and keeps running without sound).
    pub fn open(engine: AudioEngine) -> Result<Self, String> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| "no default output device".to_owned())?;
        let supported = device
            .default_output_config()
            .map_err(|error| format!("default output config: {error}"))?;
        let sample_rate = supported.sample_rate();
        let channels = usize::from(supported.channels()).max(1);
        let config = supported.config();
        engine.set_sample_rate(sample_rate);
        match supported.sample_format() {
            cpal::SampleFormat::F32 => build::<f32>(&device, config, channels, engine),
            cpal::SampleFormat::I16 => build::<i16>(&device, config, channels, engine),
            cpal::SampleFormat::U16 => build::<u16>(&device, config, channels, engine),
            other => Err(format!("unsupported output sample format: {other}")),
        }
    }
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    channels: usize,
    engine: AudioEngine,
) -> Result<AudioOutput, String>
where
    T: SizedSample + FromSample<f32> + 'static,
{
    let stream = device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                let mut inner = engine.lock_inner();
                for frame in data.chunks_mut(channels) {
                    let sample = inner.next_sample();
                    for out in frame {
                        *out = T::from_sample(sample);
                    }
                }
            },
            |error| {
                if should_log_stream_error(error.kind()) {
                    eprintln!("audio stream error: {error}");
                }
            },
            None,
        )
        .map_err(|error| format!("build output stream: {error}"))?;
    stream
        .play()
        .map_err(|error| format!("start output stream: {error}"))?;
    Ok(AudioOutput { _stream: stream })
}

#[cfg(test)]
mod tests {
    use super::should_log_stream_error;
    use cpal::ErrorKind;

    #[test]
    fn xrun_is_recoverable_and_other_stream_errors_stay_logged() {
        assert!(
            !should_log_stream_error(ErrorKind::Xrun),
            "cpal recovers Xruns itself, so they must not flood the terminal"
        );
        for kind in [
            ErrorKind::DeviceBusy,
            ErrorKind::DeviceChanged,
            ErrorKind::DeviceNotAvailable,
            ErrorKind::HostUnavailable,
            ErrorKind::InvalidInput,
            ErrorKind::PermissionDenied,
            ErrorKind::RealtimeDenied,
            ErrorKind::ResourceExhausted,
            ErrorKind::StreamInvalidated,
            ErrorKind::UnsupportedConfig,
            ErrorKind::UnsupportedOperation,
            ErrorKind::BackendError,
            ErrorKind::Other,
        ] {
            assert!(
                should_log_stream_error(kind),
                "{kind:?} is not a recoverable buffer xrun and must stay logged"
            );
        }
    }
}

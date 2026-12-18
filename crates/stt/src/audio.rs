//! Mikrofon-Aufnahme (cpal) und Audio-Hilfen.
//!
//! Die Aufnahme läuft in einem eigenen Thread, der den cpal-Stream besitzt
//! (Streams sind nicht auf allen Plattformen `Send`). Die UI liest nur den
//! Pegel und stoppt die Aufnahme; das Ergebnis wird auf 16 kHz Mono
//! umgerechnet – das Format, das alle Whisper-Varianten erwarten.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};

use crate::{Result, SttError};

/// Zielrate für die Transkription.
pub const TARGET_RATE: u32 = 16_000;
/// Obergrenze einer Aufnahme (Speicher und Upload-Größe).
pub const MAX_RECORDING: Duration = Duration::from_secs(10 * 60);

/// Aufgenommenes Audio: 16-Bit-PCM, Mono.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioClip {
    pub samples: Vec<i16>,
    pub sample_rate: u32,
}

impl AudioClip {
    pub fn duration(&self) -> Duration {
        if self.sample_rate == 0 {
            return Duration::ZERO;
        }
        Duration::from_secs_f64(self.samples.len() as f64 / f64::from(self.sample_rate))
    }

    /// `true`, wenn praktisch nur Stille aufgenommen wurde.
    pub fn is_silent(&self) -> bool {
        self.samples.iter().all(|s| s.unsigned_abs() < 200)
    }

    /// Kodiert als WAV (RIFF, PCM 16 Bit, Mono).
    pub fn to_wav(&self) -> Vec<u8> {
        let data_len = u32::try_from(self.samples.len() * 2).unwrap_or(u32::MAX);
        let mut out = Vec::with_capacity(44 + data_len as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes()); // Größe des fmt-Blocks
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&1u16.to_le_bytes()); // Mono
        out.extend_from_slice(&self.sample_rate.to_le_bytes());
        out.extend_from_slice(&(self.sample_rate * 2).to_le_bytes()); // Bytes pro Sekunde
        out.extend_from_slice(&2u16.to_le_bytes()); // Block-Ausrichtung
        out.extend_from_slice(&16u16.to_le_bytes()); // Bits pro Sample
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        for s in &self.samples {
            out.extend_from_slice(&s.to_le_bytes());
        }
        out
    }

    /// Baut einen Clip aus Mono-Float-Samples (−1…1) mit beliebiger Rate.
    pub fn from_mono_f32(samples: &[f32], rate: u32) -> Self {
        let resampled = resample_linear(samples, rate, TARGET_RATE);
        Self {
            samples: resampled
                .iter()
                .map(|s| (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16)
                .collect(),
            sample_rate: TARGET_RATE,
        }
    }
}

/// Lineare Interpolation – für Sprache völlig ausreichend.
pub fn resample_linear(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() || from == 0 {
        return input.to_vec();
    }
    let ratio = f64::from(from) / f64::from(to);
    let out_len = (input.len() as f64 / ratio).floor() as usize;
    (0..out_len)
        .map(|i| {
            let pos = i as f64 * ratio;
            let idx = pos as usize;
            let frac = (pos - idx as f64) as f32;
            let a = input[idx];
            let b = *input.get(idx + 1).unwrap_or(&a);
            a + (b - a) * frac
        })
        .collect()
}

/// Mittelt alle Kanäle eines Frames zu Mono.
fn push_mono<T>(data: &[T], channels: usize, out: &mut Vec<f32>) -> f32
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = channels.max(1);
    let mut sum_sq = 0.0f32;
    let mut count = 0usize;
    for frame in data.chunks(channels) {
        let mono = frame.iter().map(|s| f32::from_sample(*s)).sum::<f32>() / frame.len() as f32;
        sum_sq += mono * mono;
        count += 1;
        out.push(mono);
    }
    if count == 0 {
        0.0
    } else {
        (sum_sq / count as f32).sqrt()
    }
}

struct Shared {
    samples: Mutex<Vec<f32>>,
    /// Aktueller RMS-Pegel (f32-Bits).
    level: AtomicU32,
    full: AtomicBool,
}

/// Laufende Mikrofon-Aufnahme. Beenden mit [`Recorder::stop`];
/// ein Drop ohne `stop` verwirft die Aufnahme.
pub struct Recorder {
    shared: Arc<Shared>,
    stop_tx: Option<mpsc::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
    sample_rate: u32,
    started: Instant,
    pub device_name: String,
}

impl Recorder {
    /// Startet die Aufnahme vom Standard-Eingabegerät.
    pub fn start() -> Result<Self> {
        let shared = Arc::new(Shared {
            samples: Mutex::new(Vec::new()),
            level: AtomicU32::new(0),
            full: AtomicBool::new(false),
        });
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(u32, String)>>();
        let thread_shared = shared.clone();

        let thread = std::thread::Builder::new()
            .name("ai-app-recorder".into())
            .spawn(move || {
                let stream = match open_stream(thread_shared) {
                    Ok((stream, rate, name)) => {
                        let _ = ready_tx.send(Ok((rate, name)));
                        stream
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                // Läuft, bis `stop` gesendet oder der Recorder verworfen wird.
                let _ = stop_rx.recv();
                drop(stream);
            })
            .map_err(|e| SttError::Audio(format!("Aufnahme-Thread: {e}")))?;

        let (sample_rate, device_name) = ready_rx
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| SttError::Audio("Mikrofon antwortet nicht".into()))??;
        Ok(Self {
            shared,
            stop_tx: Some(stop_tx),
            thread: Some(thread),
            sample_rate,
            started: Instant::now(),
            device_name,
        })
    }

    /// RMS-Pegel 0…1 (für die Anzeige).
    pub fn level(&self) -> f32 {
        f32::from_bits(self.shared.level.load(Ordering::Relaxed))
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// `true`, sobald [`MAX_RECORDING`] erreicht ist (weitere Samples werden verworfen).
    pub fn is_full(&self) -> bool {
        self.shared.full.load(Ordering::Relaxed)
    }

    /// Beendet die Aufnahme und liefert sie als 16-kHz-Mono-Clip.
    pub fn stop(mut self) -> AudioClip {
        self.halt();
        let samples = std::mem::take(
            &mut *self
                .shared
                .samples
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        AudioClip::from_mono_f32(&samples, self.sample_rate)
    }

    fn halt(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.halt();
    }
}

fn open_stream(shared: Arc<Shared>) -> Result<(cpal::Stream, u32, String)> {
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or_else(|| SttError::Audio("Kein Mikrofon gefunden".into()))?;
    let name = device
        .description()
        .map(|d| d.to_string())
        .unwrap_or_else(|_| "Standard-Mikrofon".into());
    let supported = device
        .default_input_config()
        .map_err(|e| SttError::Audio(format!("Mikrofon-Konfiguration: {e}")))?;
    let config = supported.config();
    let rate = config.sample_rate;
    let channels = usize::from(config.channels);
    let max_samples = rate as usize * MAX_RECORDING.as_secs() as usize;

    let stream = match supported.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, config, channels, max_samples, shared)?,
        SampleFormat::I16 => build::<i16>(&device, config, channels, max_samples, shared)?,
        SampleFormat::I32 => build::<i32>(&device, config, channels, max_samples, shared)?,
        SampleFormat::U16 => build::<u16>(&device, config, channels, max_samples, shared)?,
        SampleFormat::U8 => build::<u8>(&device, config, channels, max_samples, shared)?,
        SampleFormat::F64 => build::<f64>(&device, config, channels, max_samples, shared)?,
        other => {
            return Err(SttError::Audio(format!(
                "Sample-Format {other:?} wird nicht unterstützt"
            )));
        }
    };
    stream
        .play()
        .map_err(|e| SttError::Audio(format!("Aufnahme starten: {e}")))?;
    Ok((stream, rate, name))
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    channels: usize,
    max_samples: usize,
    shared: Arc<Shared>,
) -> Result<cpal::Stream>
where
    T: SizedSample + Send + 'static,
    f32: FromSample<T>,
{
    let mut scratch = Vec::new();
    device
        .build_input_stream::<T, _, _>(
            config,
            move |data: &[T], _| {
                scratch.clear();
                let level = push_mono(data, channels, &mut scratch);
                shared.level.store(level.to_bits(), Ordering::Relaxed);
                if let Ok(mut samples) = shared.samples.lock() {
                    let room = max_samples.saturating_sub(samples.len());
                    if scratch.len() > room {
                        shared.full.store(true, Ordering::Relaxed);
                    }
                    samples.extend_from_slice(&scratch[..scratch.len().min(room)]);
                }
            },
            |e| log::warn!("Aufnahmefehler: {e}"),
            None,
        )
        .map_err(|e| SttError::Audio(format!("Mikrofon öffnen: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_valid_wav_header() {
        let clip = AudioClip {
            samples: vec![0, 1000, -1000],
            sample_rate: 16_000,
        };
        let wav = clip.to_wav();
        assert_eq!(wav.len(), 44 + 6);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(wav[4..8].try_into().unwrap()), 36 + 6);
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(wav[24..28].try_into().unwrap()), 16_000);
        assert_eq!(&wav[36..40], b"data");
        assert_eq!(i16::from_le_bytes([wav[46], wav[47]]), 1000);
    }

    #[test]
    fn resamples_and_downmixes() {
        let input: Vec<f32> = (0..48_000).map(|i| i as f32 / 48_000.0).collect();
        let out = resample_linear(&input, 48_000, 16_000);
        assert_eq!(out.len(), 16_000);
        assert!((out[8_000] - 0.5).abs() < 0.001);

        let mut mono = Vec::new();
        let level = push_mono(&[0.5f32, -0.5, 1.0, 1.0], 2, &mut mono);
        assert_eq!(mono, vec![0.0, 1.0]);
        assert!((level - (0.5f32).sqrt()).abs() < 1e-6);

        let clip = AudioClip::from_mono_f32(&vec![0.0; 48_000], 48_000);
        assert_eq!(clip.sample_rate, TARGET_RATE);
        assert_eq!(clip.duration(), Duration::from_secs(1));
        assert!(clip.is_silent());
    }
}

//! Отпечаток звука: по 32 бита на каждые ~124 мс.

use rusty_chromaprint::Configuration;

/// Частота входного звука, моно.
pub const SAMPLE_RATE: u32 = 11_025;
/// Шаг отпечатка: 1365 отсчётов.
pub const ITEM_MS: f64 = 1365.0 / 11.025;
/// Один элемент описывает примерно столько звука после своего начала.
pub(crate) const WINDOW_MS: f64 = 2600.0;

/// Считает отпечаток потоком: память не зависит от длины серии.
pub struct Fingerprinter {
    inner: rusty_chromaprint::Fingerprinter,
    ready: bool,
}

impl Default for Fingerprinter {
    fn default() -> Self {
        Self::new()
    }
}

impl Fingerprinter {
    pub fn new() -> Self {
        let mut inner = rusty_chromaprint::Fingerprinter::new(&Configuration::preset_test2());
        let ready = inner.start(SAMPLE_RATE, 1).is_ok();
        Self { inner, ready }
    }

    /// Очередной кусок моно PCM 11025 Гц.
    pub fn push(&mut self, samples: &[i16]) {
        if self.ready && !samples.is_empty() {
            self.inner.consume(samples);
        }
    }

    pub fn finish(mut self) -> Vec<u32> {
        if !self.ready {
            return Vec::new();
        }
        self.inner.finish();
        self.inner.fingerprint().to_vec()
    }
}

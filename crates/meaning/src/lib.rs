//! Смысл текста: описание фильма становится вектором, и близкие по смыслу описания оказываются рядом, на каком бы языке
//! они ни были. Работает на процессоре сервера, наружу ничего не уходит.
//!
//! Модель — multilingual-e5-small (MIT) в целых числах, исполняет её tract: чистый Rust, без чужих библиотек.

mod space;

use std::{path::Path, sync::Arc};

use tokenizers::{Tokenizer, TruncationParams};
use tract_onnx::prelude::*;

pub use space::Space;

/// Чисел в векторе
pub const DIM: usize = 384;
/// Описание длиннее почти ничего не добавляет, а время растёт вместе с длиной
const TOKENS: usize = 256;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("модель не открылась: {0}")]
    Load(String),
    #[error("модель не посчитала: {0}")]
    Run(String),
}

/// Что за текст: модель училась различать запрос и то, где ищут.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Text {
    Query,
    Passage,
}

pub struct Meaning {
    tokenizer: Tokenizer,
    plan: Arc<TypedRunnableModel>,
}

impl Meaning {
    /// Папка с `model.onnx` и `tokenizer.json`.
    pub fn open(dir: &Path) -> Result<Self, Error> {
        let load = |e: String| Error::Load(e);
        let mut tokenizer = Tokenizer::from_file(dir.join("tokenizer.json")).map_err(|e| load(e.to_string()))?;
        tokenizer.with_padding(None);
        tokenizer.with_truncation(Some(TruncationParams { max_length: TOKENS, ..Default::default() })).map_err(|e| load(e.to_string()))?;
        let plan = plan(&dir.join("model.onnx")).map_err(|e| load(format!("{e:#}")))?;
        Ok(Self { tokenizer, plan })
    }

    /// Вектор единичной длины: близость двух — их скалярное произведение.
    pub fn vector(&self, kind: Text, text: &str) -> Result<Vec<f32>, Error> {
        let text = match kind {
            Text::Query => format!("query: {text}"),
            Text::Passage => format!("passage: {text}"),
        };
        let ids = self.tokenizer.encode(text, true).map_err(|e| Error::Run(e.to_string()))?;
        self.run(ids.get_ids()).map_err(|e| Error::Run(format!("{e:#}")))
    }

    fn run(&self, ids: &[u32]) -> TractResult<Vec<f32>> {
        let n = ids.len();
        let ids = Tensor::from_shape(&[1, n], &ids.iter().map(|i| i64::from(*i)).collect::<Vec<_>>())?;
        let mask = Tensor::from_shape(&[1, n], &vec![1i64; n])?;
        let types = Tensor::from_shape(&[1, n], &vec![0i64; n])?;
        let out = self.plan.run(tvec!(ids.into(), mask.into(), types.into()))?;
        let words = out[0].to_plain_array_view::<f32>()?;
        let mut mean = vec![0f32; DIM];
        for (i, v) in words.iter().enumerate() {
            mean[i % DIM] += v;
        }
        let long = mean.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
        mean.iter_mut().for_each(|v| *v /= long);
        Ok(mean)
    }
}

fn plan(file: &Path) -> TractResult<Arc<TypedRunnableModel>> {
    let mut model = tract_onnx::onnx().with_ignore_output_shapes(true).with_ignore_value_info(true).model_for_path(file)?;
    let n = model.symbols.sym("N");
    for i in 0..3 {
        model.set_input_fact(i, InferenceFact::dt_shape(i64::datum_type(), tvec!(1.to_dim(), n.to_dim())))?;
    }
    model.into_optimized()?.into_runnable()
}

/// Восемь сумм вместо одной: так процессор считает их разом.
pub fn close(a: &[f32], b: &[f32]) -> f32 {
    let mut sums = [0f32; 8];
    let ((a8, a_rest), (b8, b_rest)) = (a.as_chunks::<8>(), b.as_chunks::<8>());
    let rest: f32 = a_rest.iter().zip(b_rest).map(|(a, b)| a * b).sum();
    for (a, b) in a8.iter().zip(b8) {
        for i in 0..8 {
            sums[i] += a[i] * b[i];
        }
    }
    sums.iter().sum::<f32>() + rest
}

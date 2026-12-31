// SPDX-License-Identifier: LGPL-3.0-or-later
// Copyright (C) 2026 The Architect & Una
//
// INFERCORE's second reference: writes minilm_candle.f32, candle's own vectors for the 100 oracle sentences. Not built with
// the tree (candle is not in it). To run: a new crate with this file as src/main.rs, serde_json, infer_core by path, and
// candle-core, candle-nn, candle-transformers =0.11.1;
//   cargo run --release -- <dir with model.onnx, tokenizer.json, config.json> <.../infer_core/kat> <out.f32>
use candle_core::{DType, Device, Tensor};
use candle_nn::VarBuilder;
use candle_transformers::models::bert::{BertModel, Config};
use infer_core::{bert::graph_from_onnx, json, tokenizer::Tokenizer};
use std::{collections::HashMap, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let a: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let tok = Tokenizer::from_tokenizer_json(&std::fs::read_to_string(a[0].join("tokenizer.json"))?).map_err(|e| format!("{e:?}"))?;
    let config: Config = serde_json::from_slice(&std::fs::read(a[0].join("config.json"))?)?;
    let mut tensors = HashMap::new();
    for (name, t) in graph_from_onnx(&std::fs::read(a[0].join("model.onnx"))?).map_err(|e| format!("{e:?}"))?.initializers {
        tensors.insert(name, Tensor::from_vec(t.data, t.dims.as_slice(), &Device::Cpu)?);
    }
    let bert = BertModel::load(VarBuilder::from_tensors(tensors, DType::F32, &Device::Cpu), &config)?;
    let mut out = Vec::new();
    for line in std::fs::read_to_string(a[1].join("sentences.txt"))?.lines() {
        let ids = tok.encode_truncated(json::parse(line).unwrap().as_str().unwrap(), 256);
        let n = ids.len();
        let (input, zeros, mask) = (Tensor::from_vec(ids, (1, n), &Device::Cpu)?, Tensor::zeros((1, n), DType::U32, &Device::Cpu)?, Tensor::ones((1, n), DType::U32, &Device::Cpu)?);
        let m = mask.to_dtype(DType::F32)?.unsqueeze(2)?;
        let mean = bert.forward(&input, &zeros, Some(&mask))?.broadcast_mul(&m)?.sum(1)?.broadcast_div(&m.sum(1)?)?;
        let v: Vec<f32> = mean.squeeze(0)?.to_vec1()?;
        let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-12);
        out.extend(v.iter().flat_map(|x| (x / norm).to_le_bytes()));
    }
    std::fs::write(&a[2], out)?;
    Ok(())
}

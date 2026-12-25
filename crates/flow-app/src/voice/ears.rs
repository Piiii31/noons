//! Speech into text, on this computer: the model Parakeet of NVIDIA, which knows 25 languages of
//! Europe, in Microsoft's ONNX Runtime. Works as onnx-asr by Ilya Stupakov does (MIT).

use std::path::Path;

use ort::inputs;
use ort::session::{Session, SessionOutputs};
use ort::value::Tensor;

/// What the model hears with, sixteen thousand times a second.
pub(super) const RATE: u32 = 16_000;
/// So many pieces of words at one place are a model that repeats itself.
const MOST_HERE: usize = 10;

pub(super) struct Ears {
    sound: Session,
    hears: Session,
    writes: Session,
    pieces: Vec<String>,
    nothing: usize,
}

type Failed = Box<dyn std::error::Error + Send + Sync>;

fn best(scores: &[f32]) -> usize {
    let best = scores.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1));
    best.map_or(0, |(at, _)| at)
}

impl Ears {
    /// Loads the engine and the model from their folders.
    pub(super) fn new(engine: &Path, model: &Path) -> Result<Self, Failed> {
        // ort waits for ever when the engine cannot be loaded: its error is made by the engine.
        // SAFETY: the file is the one Noon knows by its checksum, and loading it runs nothing else.
        drop(
            unsafe { libloading::Library::new(engine) }.map_err(|e| match cfg!(windows) {
                true => format!("{e}. It needs the Visual C++ Redistributable of Microsoft"),
                false => e.to_string(),
            })?,
        );
        ort::init_from(engine)?.commit();
        let open = |file: &str| -> Result<Session, Failed> {
            Ok(Session::builder()?.commit_from_file(model.join(file))?)
        };
        let pieces = std::fs::read_to_string(model.join("vocab.txt"))?;
        // Each line is a piece and its number.
        let pieces: Vec<String> = pieces
            .lines()
            .filter_map(|line| line.rsplit_once(' '))
            .map(|(piece, _)| piece.replace('\u{2581}', " "))
            .collect();
        let nothing = pieces.iter().position(|piece| piece == "<blk>");
        Ok(Self {
            sound: open("nemo128.onnx")?,
            hears: open("encoder-model.int8.onnx")?,
            writes: open("decoder_joint-model.int8.onnx")?,
            nothing: nothing.ok_or("the model has no piece for silence")?,
            pieces,
        })
    }

    /// What was said.
    pub(super) fn text(&mut self, sound: Vec<f32>) -> Result<String, Failed> {
        let long = sound.len();
        let seen = self.sound.run(inputs![
            "waveforms" => Tensor::from_array(([1, long], sound))?,
            "waveforms_lens" => Tensor::from_array(([1], vec![long as i64]))?,
        ])?;
        let heard = self.hears.run(inputs![
            "audio_signal" => &seen["features"],
            "length" => &seen["features_lens"],
        ])?;
        let (shape, all) = heard["outputs"].try_extract_tensor::<f32>()?;
        let (wide, steps) = (shape[1] as usize, shape[2] as usize);
        let end = heard["encoded_lengths"].try_extract_tensor::<i64>()?.1[0] as usize;

        let start = || Tensor::from_array(([2usize, 1, 640], vec![0f32; 1280]));
        let mut before = (start()?.into_dyn(), start()?.into_dyn());
        let (mut text, mut last) = (String::new(), self.nothing);
        let (mut at, mut here) = (0, 0);
        while at < end.min(steps) {
            let now: Vec<f32> = (0..wide).map(|row| all[row * steps + at]).collect();
            let mut out: SessionOutputs = self.writes.run(inputs![
                "encoder_outputs" => Tensor::from_array(([1, wide, 1], now))?,
                "targets" => Tensor::from_array(([1, 1], vec![last as i32]))?,
                "target_length" => Tensor::from_array(([1], vec![1i32]))?,
                "input_states_1" => &before.0,
                "input_states_2" => &before.1,
            ])?;
            let (piece, goes) = {
                let (_, scores) = out["outputs"].try_extract_tensor::<f32>()?;
                let (pieces, goes) = scores.split_at(self.pieces.len());
                (best(pieces), best(goes))
            };
            if piece != self.nothing {
                text.push_str(&self.pieces[piece]);
                let state = |out: &mut SessionOutputs, name| out.remove(name).ok_or("no state");
                before = (
                    state(&mut out, "output_states_1")?,
                    state(&mut out, "output_states_2")?,
                );
                (last, here) = (piece, here + 1);
            }
            if goes > 0 || piece == self.nothing || here == MOST_HERE {
                (at, here) = (at + goes.max(1), 0);
            }
        }
        Ok(text.trim().to_string())
    }
}

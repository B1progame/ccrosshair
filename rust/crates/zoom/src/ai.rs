//! Checksum-verified 3x super-resolution on the luma channel (same steps as `zoom_ai.py`).

use std::sync::OnceLock;

use ort::environment::Environment;
use ort::session::Session;
use ort::value::TensorRef;
use sha2::{Digest, Sha256};

use crate::image::{resize, rgb_to_ycbcr, ycbcr_to_rgb, Filter};

/// Which upscaler to run. Both are embedded in the binary.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Model {
    /// Tiny 3x network on brightness only.
    Light,
    /// Real-ESRGAN general x4v3 on full colour: sharper, needs a graphics card.
    Max,
}

impl Model {
    fn bytes(self) -> &'static [u8] {
        match self {
            Model::Light => include_bytes!("../assets/super-resolution-10.onnx"),
            Model::Max => include_bytes!("../assets/realesr-general-x4v3.onnx"),
        }
    }
    fn sha256(self) -> &'static str {
        match self {
            Model::Light => "85f36ff88cc504a24af5e0602148bc56a8aa09a58eca8c0da2756f3e8186035e",
            Model::Max => "469e1e76e5def5d37553fc763b2296fc58fe0ea7c0ae3dee521710ee83aac37e",
        }
    }
    pub fn input_side(self) -> usize {
        match self {
            Model::Light => 224,
            Model::Max => 128,
        }
    }
    pub fn output_side(self) -> usize {
        match self {
            Model::Light => 672,
            Model::Max => 512,
        }
    }
}

/// ONNX Runtime allows one environment per process, so it is created once.
/// Its ETW telemetry stays off.
fn environment() -> Result<&'static Environment, String> {
    static ENVIRONMENT: OnceLock<Result<Environment, String>> = OnceLock::new();
    ENVIRONMENT
        .get_or_init(|| {
            ort::init()
                .with_telemetry(false)
                .build()
                .map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(Clone::clone)
}

pub struct SuperResolution {
    pub kind: Model,
    session: Session,
    pub backend: &'static str,
    input: Vec<f32>,
    cb: Vec<u8>,
    cr: Vec<u8>,
    big_cb: Vec<u8>,
    big_cr: Vec<u8>,
    small: Vec<u8>,
}

fn verify(model: &[u8], expected: &str) -> Result<(), String> {
    let digest: String = Sha256::digest(model)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if digest == expected {
        Ok(())
    } else {
        Err("the super-resolution model checksum does not match its manifest".into())
    }
}

fn session(environment: &Environment, model: &[u8], directml: bool) -> Result<Session, String> {
    let text = |e: &dyn std::fmt::Display| e.to_string();
    let mut builder = Session::builder(environment)
        .map_err(|e| text(&e))?
        // Idle ORT threads must sleep, not spin: no CPU use while the zoom is off.
        .with_intra_op_spinning(false)
        .map_err(|e| text(&e))?
        .with_intra_threads(2)
        .map_err(|e| text(&e))?
        .with_parallel_execution(false)
        .map_err(|e| text(&e))?;
    if directml {
        builder = builder
            .with_memory_pattern(false)
            .map_err(|e| text(&e))?
            .with_execution_providers([ort::ep::DirectML::default().build().error_on_failure()])
            .map_err(|e| text(&e))?;
    }
    builder.commit_from_memory(model).map_err(|e| text(&e))
}

impl SuperResolution {
    /// DirectML if it works, otherwise CPU. Runs one warm-up inference.
    pub fn load(kind: Model) -> Result<Self, String> {
        verify(kind.bytes(), kind.sha256())?;
        let environment = environment()?;
        match Self::with(environment, kind, true) {
            Ok(model) => Ok(model),
            // The large network is far too slow for live use on a processor.
            Err(e) if kind == Model::Max => Err(e),
            Err(_) => Self::with(environment, kind, false),
        }
    }

    fn with(environment: &Environment, kind: Model, directml: bool) -> Result<Self, String> {
        let mut model = Self {
            kind,
            session: session(environment, kind.bytes(), directml)?,
            backend: if directml { "DirectML" } else { "CPU" },
            input: vec![0.0; kind.input_side().pow(2) * if kind == Model::Max { 3 } else { 1 }],
            cb: vec![0; kind.input_side().pow(2)],
            cr: vec![0; kind.input_side().pow(2)],
            big_cb: Vec::new(),
            big_cr: Vec::new(),
            small: Vec::new(),
        };
        model.infer()?;
        Ok(model)
    }

    /// Runs the network on `self.input`; values come back in 0..=1.
    fn infer(&mut self) -> Result<Vec<u8>, String> {
        let side = self.kind.input_side();
        let channels = self.input.len() / (side * side);
        let shape = [1usize, channels, side, side];
        let tensor = TensorRef::from_array_view((shape, self.input.as_slice()))
            .map_err(|e| e.to_string())?;
        let outputs = self
            .session
            .run(ort::inputs![tensor])
            .map_err(|e| e.to_string())?;
        let (_, data) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| e.to_string())?;
        if data.len() != self.kind.output_side().pow(2) * channels {
            return Err(format!("unexpected model output length {}", data.len()));
        }
        Ok(data
            .iter()
            .map(|v| (v * 255.0 + 0.5) as u8)
            .collect())
    }

    /// Writes an `output_side`² RGB image to `out`.
    pub fn enhance(&mut self, rgb: &[u8], side: usize, out: &mut Vec<u8>) -> Result<(), String> {
        let (input_side, output_side) = (self.kind.input_side(), self.kind.output_side());
        resize::<3>(
            rgb,
            (side, side),
            (input_side, input_side),
            Filter::Bilinear,
            &mut self.small,
        );
        let pixels = input_side * input_side;
        if self.kind == Model::Max {
            // Planar RGB in, planar RGB out.
            for (i, p) in self.small.chunks_exact(3).enumerate() {
                for c in 0..3 {
                    self.input[c * pixels + i] = p[c] as f32 / 255.0;
                }
            }
            let planes = self.infer()?;
            let (r, rest) = planes.split_at(output_side * output_side);
            let (g, b) = rest.split_at(output_side * output_side);
            out.clear();
            out.reserve(planes.len());
            for ((&r, &g), &b) in r.iter().zip(g).zip(b) {
                out.extend_from_slice(&[r, g, b]);
            }
            return Ok(());
        }
        for (i, p) in self.small.chunks_exact(3).enumerate() {
            let [y, cb, cr] = rgb_to_ycbcr([p[0], p[1], p[2]]);
            self.input[i] = y / 255.0;
            self.cb[i] = cb.round().clamp(0.0, 255.0) as u8;
            self.cr[i] = cr.round().clamp(0.0, 255.0) as u8;
        }
        let y = self.infer()?;
        let (from, to) = ((input_side, input_side), (output_side, output_side));
        resize::<1>(&self.cb, from, to, Filter::Bicubic, &mut self.big_cb);
        resize::<1>(&self.cr, from, to, Filter::Bicubic, &mut self.big_cr);
        out.clear();
        out.reserve(y.len() * 3);
        for ((&y, &cb), &cr) in y.iter().zip(&self.big_cb).zip(&self.big_cr) {
            out.extend_from_slice(&ycbcr_to_rgb(y, cb, cr));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_checksum_matches_and_tampering_is_rejected() {
        for kind in [Model::Light, Model::Max] {
            assert!(verify(kind.bytes(), kind.sha256()).is_ok());
            assert!(verify(&kind.bytes()[1..], kind.sha256()).is_err());
        }
    }

    #[test]
    fn model_loads_and_produces_3x_output() {
        for kind in [Model::Light, Model::Max] {
        let mut model = SuperResolution::load(kind).expect("model load");
        let side = 100;
        let grey = vec![128u8; side * side * 3];
        let mut out = Vec::new();
        model.enhance(&grey, side, &mut out).expect("inference");
        let output = kind.output_side();
        assert_eq!(out.len(), output * output * 3);
        let centre = out[(output * output / 2 + output / 2) * 3];
        assert!(centre.abs_diff(128) < 16, "flat grey became {centre}");
        println!("backend: {}", model.backend);
        }
    }

    #[test]
    fn cpu_fallback_runs() {
        assert_eq!(
            SuperResolution::with(environment().expect("environment"), Model::Light, false)
                .expect("cpu")
                .backend,
            "CPU"
        );
    }
}

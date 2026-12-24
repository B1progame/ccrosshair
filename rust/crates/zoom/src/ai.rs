//! Checksum-verified 3x super-resolution on the luma channel (same steps as `zoom_ai.py`).

use std::sync::OnceLock;

use ort::environment::Environment;
use ort::session::Session;
use ort::value::TensorRef;
use sha2::{Digest, Sha256};

use crate::image::{resize, rgb_to_ycbcr, ycbcr_to_rgb, Filter};

/// Embedded in the binary, so there is no model file to ship.
const MODEL: &[u8] = include_bytes!("../assets/super-resolution-10.onnx");
const MODEL_SHA256: &str = "85f36ff88cc504a24af5e0602148bc56a8aa09a58eca8c0da2756f3e8186035e";
pub const INPUT_SIDE: usize = 224;
pub const OUTPUT_SIDE: usize = 672;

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
    session: Session,
    pub backend: &'static str,
    input: Vec<f32>,
    cb: Vec<u8>,
    cr: Vec<u8>,
    big_cb: Vec<u8>,
    big_cr: Vec<u8>,
    small: Vec<u8>,
}

fn verify(model: &[u8]) -> Result<(), String> {
    let digest: String = Sha256::digest(model)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if digest == MODEL_SHA256 {
        Ok(())
    } else {
        Err("the super-resolution model checksum does not match its manifest".into())
    }
}

fn session(environment: &Environment, directml: bool) -> Result<Session, String> {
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
    builder.commit_from_memory(MODEL).map_err(|e| text(&e))
}

impl SuperResolution {
    /// DirectML if it works, otherwise CPU. Runs one warm-up inference.
    pub fn load() -> Result<Self, String> {
        verify(MODEL)?;
        let environment = environment()?;
        match Self::with(environment, true) {
            Ok(model) => Ok(model),
            Err(_) => Self::with(environment, false),
        }
    }

    fn with(environment: &Environment, directml: bool) -> Result<Self, String> {
        let mut model = Self {
            session: session(environment, directml)?,
            backend: if directml { "DirectML" } else { "CPU" },
            input: vec![0.0; INPUT_SIDE * INPUT_SIDE],
            cb: vec![0; INPUT_SIDE * INPUT_SIDE],
            cr: vec![0; INPUT_SIDE * INPUT_SIDE],
            big_cb: Vec::new(),
            big_cr: Vec::new(),
            small: Vec::new(),
        };
        model.infer()?;
        Ok(model)
    }

    /// Y plane in `self.input` -> OUTPUT_SIDE² Y plane in 0..=1.
    fn infer(&mut self) -> Result<Vec<u8>, String> {
        let shape = [1usize, 1, INPUT_SIDE, INPUT_SIDE];
        let tensor = TensorRef::from_array_view((shape, self.input.as_slice()))
            .map_err(|e| e.to_string())?;
        let outputs = self
            .session
            .run(ort::inputs![tensor])
            .map_err(|e| e.to_string())?;
        let (_, data) = outputs[0]
            .try_extract_tensor::<f32>()
            .map_err(|e| e.to_string())?;
        if data.len() != OUTPUT_SIDE * OUTPUT_SIDE {
            return Err(format!("unexpected model output length {}", data.len()));
        }
        Ok(data
            .iter()
            .map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
            .collect())
    }

    /// Writes an OUTPUT_SIDE² RGB image to `out`.
    pub fn enhance(&mut self, rgb: &[u8], side: usize, out: &mut Vec<u8>) -> Result<(), String> {
        resize::<3>(
            rgb,
            (side, side),
            (INPUT_SIDE, INPUT_SIDE),
            Filter::Bilinear,
            &mut self.small,
        );
        for (i, p) in self.small.chunks_exact(3).enumerate() {
            let [y, cb, cr] = rgb_to_ycbcr([p[0], p[1], p[2]]);
            self.input[i] = y / 255.0;
            self.cb[i] = cb.round().clamp(0.0, 255.0) as u8;
            self.cr[i] = cr.round().clamp(0.0, 255.0) as u8;
        }
        let y = self.infer()?;
        let (from, to) = ((INPUT_SIDE, INPUT_SIDE), (OUTPUT_SIDE, OUTPUT_SIDE));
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
        assert!(verify(MODEL).is_ok());
        assert!(verify(&MODEL[1..]).is_err());
    }

    #[test]
    fn model_loads_and_produces_3x_output() {
        let mut model = SuperResolution::load().expect("model load");
        let side = 100;
        let grey = vec![128u8; side * side * 3];
        let mut out = Vec::new();
        model.enhance(&grey, side, &mut out).expect("inference");
        assert_eq!(OUTPUT_SIDE, INPUT_SIDE * 3);
        assert_eq!(out.len(), OUTPUT_SIDE * OUTPUT_SIDE * 3);
        let centre = out[(OUTPUT_SIDE * OUTPUT_SIDE / 2 + OUTPUT_SIDE / 2) * 3];
        assert!(centre.abs_diff(128) < 16, "flat grey became {centre}");
        println!("backend: {}", model.backend);
    }

    #[test]
    fn cpu_fallback_runs() {
        assert_eq!(
            SuperResolution::with(environment().expect("environment"), false)
                .expect("cpu")
                .backend,
            "CPU"
        );
    }
}

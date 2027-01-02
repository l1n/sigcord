//! Remove background (DESIGN.md, Making sticker packs): an open salient
//! object model, run here on the device by tract (pure Rust), so every app
//! cuts out the same subject from the same picture. It finds the picture's
//! subject and gives its alpha mask; the rest is [`super::art`]'s.
//!
//! The model is a file the app ships beside itself (the Mac app's
//! resources, the phone's assets), loaded once, on first use: binaries
//! that link core without this feature (guild-admind) don't carry it.

use super::{MakerError, Mask};
use crate::{lang, tr};
use image::RgbaImage;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tract_onnx::prelude::*;
use tract_onnx::tract_hir::infer::Factoid as _;

/// How a model wants its picture: a square of `side`, each channel's
/// 0..1 value (scaled by the picture's brightest) less `mean`, over `std`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Recipe {
    side: usize,
    mean: [f32; 3],
    std: [f32; 3],
}

/// U²-Net's (u2netp, silueta: 320 px, ImageNet's statistics).
const U2NET: Recipe = Recipe { side: 320, mean: [0.485, 0.456, 0.406], std: [0.229, 0.224, 0.225] };
/// IS-Net's (DIS, isnet-general-use: 1024 px, centred on ½).
const ISNET: Recipe = Recipe { side: 1024, mean: [0.5, 0.5, 0.5], std: [1.0, 1.0, 1.0] };

/// A loaded model, ready to run.
pub struct Cutter {
    plan: Arc<TypedRunnableModel>,
    recipe: Recipe,
    /// Up to four cores: a phone's big ones, without starving the app.
    threads: tract_linalg::multithread::Executor,
}

impl Cutter {
    /// Load and optimise the model (a second or so; off the UI thread).
    pub fn load(path: &Path) -> Result<Cutter, MakerError> {
        let bad = |e: TractError| MakerError::Cutout(lang::because(tr!("The background remover couldn't start"), &e.to_string()));
        let mut model = tract_onnx::onnx().model_for_path(path).map_err(bad)?;
        // The model says its side in its input's shape: 320 or 1024.
        let side = model
            .input_fact(0)
            .ok()
            .and_then(|f| f.shape.dims().last().and_then(|d| d.concretize()).and_then(|d| d.to_i64().ok()))
            .unwrap_or(320) as usize;
        let recipe = if side >= 1024 { ISNET } else { Recipe { side, ..U2NET } };
        model.set_input_fact(0, f32::fact([1, 3, recipe.side, recipe.side]).into()).map_err(bad)?;
        let plan = model.into_optimized().and_then(|m| m.into_runnable()).map_err(bad)?;
        let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 4);
        let threads = tract_linalg::multithread::Executor::multithread_with_name(n, "cutout");
        Ok(Cutter { plan, recipe, threads })
    }

    /// The model's side, in pixels.
    pub fn side(&self) -> usize {
        self.recipe.side
    }

    /// The subject's mask, the picture's size: 255 where the subject is.
    pub fn mask(&self, picture: &RgbaImage) -> Result<Mask, MakerError> {
        let (w, h) = picture.dimensions();
        let s = self.recipe.side;
        // Squashed to the model's square, as it was trained.
        let small = super::art::resize_premultiplied(picture, s as u32, s as u32);
        // Transparent parts are seen as white paper.
        let rgb: Vec<[f32; 3]> = small
            .pixels()
            .map(|p| {
                let a = p.0[3] as f32 / 255.0;
                [0, 1, 2].map(|c| p.0[c] as f32 * a + 255.0 * (1.0 - a))
            })
            .collect();
        let brightest = rgb.iter().flatten().fold(1f32, |m, &v| m.max(v));
        let mut data = vec![0f32; 3 * s * s];
        for (i, p) in rgb.iter().enumerate() {
            for c in 0..3 {
                data[c * s * s + i] = (p[c] / brightest - self.recipe.mean[c]) / self.recipe.std[c];
            }
        }
        let input = Tensor::from_shape(&[1, 3, s, s], &data).map_err(|e| MakerError::Cutout(e.to_string()))?;
        let t = std::time::Instant::now();
        let out = tract_linalg::multithread::multithread_tract_scope(self.threads.clone(), || self.plan.run(tvec!(input.into()))).map_err(|e| MakerError::Cutout(lang::because(tr!("The background remover failed"), &e.to_string())))?;
        tracing::info!(ms = t.elapsed().as_millis() as u64, "cut-out model run");
        let pred: Vec<f32> = out[0].to_plain_array_view::<f32>().map_err(|e| MakerError::Cutout(e.to_string()))?.iter().copied().take(s * s).collect();
        // Stretched to 0..1, as the model's authors do, then made firmer:
        // a sticker wants a solid subject (a pale belly the model is
        // unsure of stays) and soft edges, not a ghost of the background.
        let (lo, hi) = pred.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
        let span = (hi - lo).max(1e-6);
        let alpha: Vec<u8> = pred.iter().map(|v| (firm((v - lo) / span) * 255.0).round() as u8).collect();
        let g = image::GrayImage::from_raw(s as u32, s as u32, alpha).expect("the model's square");
        let g = image::imageops::resize(&g, w, h, image::imageops::FilterType::CatmullRom);
        Mask::new(w, h, g.into_raw())
    }
}

/// The model's certainty made the mask's alpha: under [`FIRM_LOW`] gone,
/// over [`FIRM_HIGH`] solid, smooth between.
fn firm(p: f32) -> f32 {
    ((p - FIRM_LOW) / (FIRM_HIGH - FIRM_LOW)).clamp(0.0, 1.0)
}
const FIRM_LOW: f32 = 0.2;
const FIRM_HIGH: f32 = 0.7;

/// The model loaded once per file, kept for the next cut-out.
static LOADED: Mutex<Option<(PathBuf, Arc<Cutter>)>> = Mutex::new(None);

/// The model at `path`, loaded on first use.
pub fn cutter(path: &Path) -> Result<Arc<Cutter>, MakerError> {
    let mut l = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((p, c)) = l.as_ref() {
        if p == path {
            return Ok(c.clone());
        }
    }
    let t = std::time::Instant::now();
    let c = Arc::new(Cutter::load(path)?);
    tracing::info!(ms = t.elapsed().as_millis() as u64, "cut-out model loaded");
    *l = Some((path.to_path_buf(), c.clone()));
    Ok(c)
}

/// Whether the model at `path` is loaded already (the first cut-out also
/// loads it, so the app can say it's getting ready).
pub fn is_loaded(path: &Path) -> bool {
    LOADED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|(p, _)| p == path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The model as the apps ship it (assets/cutout).
    pub(crate) fn shipped() -> PathBuf {
        PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../guild-core/../../assets/cutout")).join(super::super::MODEL_FILE)
    }

    /// The test picture (an owl drawn on a busy background): the owl is
    /// kept, the background's corners go, about the owl's share remains.
    pub(crate) fn finds_the_owl(mask: &Mask) {
        let (w, h) = (mask.width as usize, mask.height as usize);
        assert_eq!((w, h), (480, 360), "the picture's size");
        let at = |x: usize, y: usize| mask.alpha[y * w + x];
        assert!(at(w / 2, h / 2) >= 200, "the owl's middle is kept");
        for (x, y) in [(4, 4), (w - 5, 4), (4, h - 5), (w - 5, h - 5)] {
            assert!(at(x, y) <= 30, "the background's corner ({x},{y}) goes");
        }
        let kept = mask.alpha.iter().filter(|&&a| a >= 128).count() as f64 / mask.alpha.len() as f64;
        assert!((0.1..0.6).contains(&kept), "about the owl's share of the picture: {kept:.2}");
    }

    #[test]
    fn the_shipped_model_cuts_the_owl_out() {
        let picture = image::open(concat!(env!("CARGO_MANIFEST_DIR"), "/../guild-core/tests/fixtures/sticker_subject.png")).unwrap().to_rgba8();
        let c = cutter(&shipped()).unwrap();
        assert!(is_loaded(&shipped()) && c.side() == 320);
        finds_the_owl(&c.mask(&picture).unwrap());
        // Loaded once: the same one comes back.
        assert!(Arc::ptr_eq(&c, &cutter(&shipped()).unwrap()));
        assert!(matches!(Cutter::load(Path::new("/nonexistent/model.onnx")), Err(MakerError::Cutout(_))));
    }

    #[test]
    fn the_mask_is_firm_in_the_middle_and_soft_at_the_edge() {
        assert_eq!((firm(0.0), firm(FIRM_LOW), firm(FIRM_HIGH), firm(1.0)), (0.0, 0.0, 1.0, 1.0));
        assert!((firm((FIRM_LOW + FIRM_HIGH) / 2.0) - 0.5).abs() < 1e-6);
    }

    /// The candidates side by side (DESIGN.md, Making sticker packs, The
    /// model): each model in `SG_CUTOUT_MODELS` on each picture in
    /// `SG_CUTOUT_PICTURES`, the cut-outs saved in `SG_CUTOUT_OUT` on a
    /// checkerboard, with the time each took. By hand, in release:
    /// `cargo test --release -p guild-core --features cutout --lib compare_models -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs the candidate models, by hand"]
    fn compare_models() {
        let dir = |k: &str| PathBuf::from(std::env::var(k).unwrap_or_else(|_| panic!("set {k}")));
        let (models, pictures, out) = (dir("SG_CUTOUT_MODELS"), dir("SG_CUTOUT_PICTURES"), dir("SG_CUTOUT_OUT"));
        std::fs::create_dir_all(&out).unwrap();
        let mut names: Vec<PathBuf> = std::fs::read_dir(&pictures).unwrap().flatten().map(|e| e.path()).collect();
        names.sort();
        let mut ms: Vec<PathBuf> = std::fs::read_dir(&models).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "onnx")).collect();
        ms.sort();
        for m in ms {
            let t = std::time::Instant::now();
            let c = Cutter::load(&m).unwrap();
            let stem = m.file_stem().unwrap().to_string_lossy().to_string();
            println!("{stem}: loaded in {} ms ({} px)", t.elapsed().as_millis(), c.side());
            for p in &names {
                let Ok(img) = image::open(p) else { continue };
                let img = super::super::art::fit_within(img.to_rgba8(), 1024);
                let t = std::time::Instant::now();
                let mask = c.mask(&img).unwrap();
                let ms = t.elapsed().as_millis();
                let mut shown = img.clone();
                for (i, px) in shown.pixels_mut().enumerate() {
                    let (x, y) = (i as u32 % img.width(), i as u32 / img.width());
                    let check = if ((x / 16) + (y / 16)) % 2 == 0 { 200.0 } else { 120.0 };
                    let a = mask.alpha[i] as f32 / 255.0;
                    for k in 0..3 {
                        px.0[k] = (px.0[k] as f32 * a + check * (1.0 - a)).round() as u8;
                    }
                    px.0[3] = 255;
                }
                let name = p.file_stem().unwrap().to_string_lossy();
                shown.save(out.join(format!("{name}--{stem}.png"))).unwrap();
                println!("  {name}: {ms} ms");
            }
        }
    }

    /// One row per picture of `compare_models`' cut-outs (and Vision's,
    /// if made), in `SG_CUTOUT_OUT/sheet-N.png`, to look at together.
    #[test]
    #[ignore = "by hand, after compare_models"]
    fn contact_sheet() {
        let out = PathBuf::from(std::env::var("SG_CUTOUT_OUT").expect("set SG_CUTOUT_OUT"));
        let mut files: Vec<PathBuf> = std::fs::read_dir(&out).unwrap().flatten().map(|e| e.path()).filter(|p| p.to_string_lossy().contains("--")).collect();
        files.sort();
        let mut rows: Vec<(String, Vec<PathBuf>)> = vec![];
        for f in files {
            let name = f.file_stem().unwrap().to_string_lossy().split("--").next().unwrap().to_string();
            match rows.last_mut() {
                Some((n, v)) if *n == name => v.push(f),
                _ => rows.push((name, vec![f])),
            }
        }
        const CELL: u32 = 240;
        for (k, chunk) in rows.chunks(4).enumerate() {
            let cols = chunk.iter().map(|(_, v)| v.len()).max().unwrap_or(1) as u32;
            let mut sheet = RgbaImage::from_pixel(cols * CELL, chunk.len() as u32 * CELL, image::Rgba([255, 255, 255, 255]));
            for (r, (_, v)) in chunk.iter().enumerate() {
                for (c, f) in v.iter().enumerate() {
                    let img = image::open(f).unwrap().to_rgba8();
                    let small = image::imageops::resize(&img, CELL - 8, CELL - 8, image::imageops::FilterType::Triangle);
                    image::imageops::replace(&mut sheet, &small, (c as u32 * CELL + 4) as i64, (r as u32 * CELL + 4) as i64);
                }
                println!("row {r}: {}", v.iter().map(|f| f.file_stem().unwrap().to_string_lossy().split("--").nth(1).unwrap_or("").to_string()).collect::<Vec<_>>().join(" | "));
            }
            sheet.save(out.join(format!("sheet-{k}.png"))).unwrap();
        }
    }

    #[test]
    #[ignore = "by hand"]
    fn model_stats() {
        let dir = PathBuf::from(std::env::var("SG_CUTOUT_MODELS").unwrap());
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let m = tract_onnx::onnx().proto_model_for_path(e.path()).unwrap();
            let g = m.graph.unwrap();
            let mut by_type: std::collections::BTreeMap<i32, (usize, usize)> = Default::default();
            for t in &g.initializer {
                let n: i64 = t.dims.iter().product();
                let x = by_type.entry(t.data_type).or_default();
                x.0 += 1;
                x.1 += n as usize;
            }
            let mut ops: std::collections::BTreeMap<String, usize> = Default::default();
            for n in &g.node {
                *ops.entry(n.op_type.clone()).or_default() += 1;
            }
            println!("{:?}: producer {} {} opset {:?}\n  initializers by type (count, elements): {:?}\n  ops: {:?}", e.path().file_name().unwrap(), m.producer_name, m.producer_version, m.opset_import.iter().map(|o| o.version).collect::<Vec<_>>(), by_type, ops);
            let first: Vec<_> = g.initializer.iter().take(3).map(|t| (t.name.clone(), t.dims.clone())).collect();
            println!("  first: {first:?}");
        }
    }

    /// Whether silueta's 8-bit weights are U²-Net's own (`SG_U2NET` the
    /// fp32 release): each tensor dequantised and compared.
    #[test]
    #[ignore = "by hand"]
    fn silueta_is_u2net_quantised() {
        let dir = PathBuf::from(std::env::var("SG_CUTOUT_MODELS").unwrap());
        let q = tract_onnx::onnx().proto_model_for_path(dir.join("silueta.onnx")).unwrap().graph.unwrap();
        let f = tract_onnx::onnx().proto_model_for_path(std::env::var("SG_U2NET").unwrap()).unwrap().graph.unwrap();
        let floats = |t: &tract_onnx::pb::TensorProto| -> Vec<f32> {
            if !t.float_data.is_empty() { t.float_data.clone() } else { t.raw_data.chunks(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect() }
        };
        let bytes = |t: &tract_onnx::pb::TensorProto| -> Vec<u8> { if !t.raw_data.is_empty() { t.raw_data.clone() } else { t.int32_data.iter().map(|v| *v as u8).collect() } };
        let by_name: std::collections::HashMap<&str, &tract_onnx::pb::TensorProto> = q.initializer.iter().map(|t| (t.name.as_str(), t)).collect();
        let (mut matched, mut worst, mut compared) = (0, 0f32, 0);
        for t in f.initializer.iter().filter(|t| t.dims.len() == 4) {
            let (Some(qt), Some(sc), Some(zp)) = (by_name.get(format!("{}_quantized", t.name).as_str()), by_name.get(format!("{}_scale", t.name).as_str()), by_name.get(format!("{}_zero_point", t.name).as_str())) else { continue };
            compared += 1;
            let (w, qv, s, z) = (floats(t), bytes(qt), floats(sc)[0], bytes(zp)[0] as f32);
            if w.len() != qv.len() { continue; }
            let err = w.iter().zip(&qv).map(|(a, b)| (a - (*b as f32 - z) * s).abs()).fold(0f32, f32::max);
            worst = worst.max(err / s);
            if err <= s * 0.51 + 1e-6 { matched += 1; }
        }
        println!("{} fp32 conv weights; {compared} found quantised in silueta; {matched} within half a step; worst {worst:.2} steps", f.initializer.iter().filter(|t| t.dims.len() == 4).count());
        let names: Vec<_> = q.initializer.iter().take(6).map(|t| t.name.clone()).collect();
        println!("silueta's names: {names:?}");
    }
}

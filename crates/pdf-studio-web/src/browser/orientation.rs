use super::*;
use js_sys::{Array, Float32Array, Uint8Array};
use wasm_bindgen::Clamped;
use web_sys::{ImageData, Request, RequestCredentials, RequestInit, RequestMode, Response, Window};

const ORT_CDN: &str = "https://cdn.jsdelivr.net/npm/onnxruntime-web@1.20.1/dist";
const MODEL_URLS: &[&str] = &[
    "/models/PP-LCNet_x1_0_doc_ori.onnx",
    "https://huggingface.co/PaddleOcrNet/PaddleOcrNet-models/resolve/main/PP-LCNet_x1_0_doc_ori.onnx",
    "https://huggingface.co/OllmOne/PP-OCRv5/resolve/main/pp-lcnet_x1_0_doc_ori.onnx",
];
const CACHE_NAME: &str = "pdf-studio-orient-models-v3";
const CACHE_KEY: &str = "https://pdf-studio.local/models/PP-LCNet_x1_0_doc_ori.onnx";
const MIN_MODEL_BYTES: u32 = 1_000_000;
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

thread_local! {
    static SESSION: RefCell<Option<Promise>> = const { RefCell::new(None) };
}

async fn model_cache(window: &Window) -> Option<web_sys::Cache> {
    JsFuture::from(window.caches().ok()?.open(CACHE_NAME))
        .await.ok()?.dyn_into().ok()
}

async fn model_data() -> JsResult<Uint8Array> {
    let window = web_sys::window().ok_or_else(|| JsValue::from_str("Window unavailable"))?;
    let cache = model_cache(&window).await;
    if let Some(data) = async {
        let hit = JsFuture::from(cache.as_ref()?.match_with_str(CACHE_KEY)).await.ok()?.dyn_into::<Response>().ok()?;
        let buffer = JsFuture::from(hit.array_buffer().ok()?).await.ok()?;
        let data = Uint8Array::new(&buffer);
        (data.byte_length() >= MIN_MODEL_BYTES).then_some(data)
    }
    .await
    {
        return Ok(data);
    }

    let mut error = JsValue::from_str("Failed to download orientation model");
    for &url in MODEL_URLS {
        let result = async {
            let init = RequestInit::new();
            if url.starts_with('/') {
                init.set_credentials(RequestCredentials::SameOrigin);
            } else {
                init.set_credentials(RequestCredentials::Omit);
                init.set_mode(RequestMode::Cors);
            }
            let request = Request::new_with_str_and_init(url, &init)?;
            let response = JsFuture::from(window.fetch_with_request(&request)).await?.dyn_into::<Response>()?;
            if !response.ok() {
                return Err(JsValue::from_str(&format!("HTTP {} for {url}", response.status())));
            }
            let buffer = JsFuture::from(response.array_buffer()?).await?;
            let data = Uint8Array::new(&buffer);
            if data.byte_length() < MIN_MODEL_BYTES {
                return Err(JsValue::from_str(&format!("Truncated ONNX model from {url}")));
            }
            if let Some(cache) = &cache {
                let mut bytes = data.to_vec();
                if let Ok(copy) = Response::new_with_opt_u8_array(Some(&mut bytes)) {
                    let _ = JsFuture::from(cache.put_with_str(CACHE_KEY, &copy)).await;
                }
            }
            Ok(data)
        }
        .await;
        match result {
            Ok(data) => return Ok(data),
            Err(err) => error = err,
        }
    }
    Err(error)
}

async fn session() -> JsResult<JsValue> {
    load_once(&SESSION, async {
        let ort = JsFuture::from(import_module(&format!("{ORT_CDN}/ort.wasm.min.mjs"))).await?;
        let env = get(&ort, "env")?;
        let wasm = get(&env, "wasm")?;
        set(&wasm, "wasmPaths", &JsValue::from_str(&format!("{ORT_CDN}/")))?;
        let threads = if is_cross_origin_isolated() {
            hardware_concurrency()
        } else {
            1
        };
        set(&wasm, "numThreads", &JsValue::from(threads))?;
        set(&wasm, "proxy", &JsValue::TRUE)?;
        set(&env, "logLevel", &JsValue::from_str("error"))?;
        let ctor = get(&ort, "InferenceSession")?;
        let backends = Array::of1(&JsValue::from_str("wasm"));
        let config = options(&[
            ("executionProviders", &backends),
            ("graphOptimizationLevel", &JsValue::from_str("all")),
        ])?;
        let model = model_data().await?;
        // Prefer worker-proxied WASM inference to keep the UI thread responsive; fall back to
        // main-thread execution only if the browser blocks cross-origin worker instantiation.
        let session = match resolve(method(&ctor, "create")?.call2(&ctor, &model, &config)?).await {
            Ok(session) => session,
            Err(_) => {
                set(&wasm, "proxy", &JsValue::FALSE)?;
                set(&wasm, "numThreads", &JsValue::from(1))?;
                resolve(method(&ctor, "create")?.call2(&ctor, &model, &config)?).await?
            }
        };
        Ok(options(&[("session", &session), ("tensor", &get(&ort, "Tensor")?)])?.into())
    })
    .await
}

pub(in crate::pdf_interop) fn preload() {
    if web_sys::window().is_some_and(|win| win.navigator().on_line()) {
        wasm_bindgen_futures::spawn_local(async { let _ = session().await; });
    }
}

fn probabilities(mut values: [f64; 4]) -> [f64; 4] {
    let sum: f64 = values.iter().sum();
    if values.iter().all(|v| (-1e-4..=1.001).contains(v)) && (sum - 1.0).abs() < 0.05 {
        return values.map(|v| v.max(0.0) / sum);
    }
    let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    values = values.map(|v| (v - max).exp());
    let sum: f64 = values.iter().sum();
    values.map(|v| v / sum)
}

fn combine(regions: [[f64; 4]; 3]) -> [f64; 4] {
    let mut result = [0.0; 4];
    let mut total = 0.0;
    for region in regions {
        let mut ranked = region;
        ranked.sort_by(|a, b| b.total_cmp(a));
        let weight = (ranked[0] - ranked[1]).powi(2) + 0.02;
        total += weight;
        for (output, value) in result.iter_mut().zip(region) {
            *output += value * weight;
        }
    }
    result.map(|v| v / total)
}

struct Inference {
    session: JsValue,
    tensor: Function,
    input: String,
    output: String,
    crop: CanvasRenderingContext2d,
    source: ScratchCanvas,
    _crop_canvas: ScratchCanvas,
}

impl Inference {
    async fn region(&self, x: f64, y: f64, w: f64, h: f64) -> JsResult<[f64; 4]> {
        // Paddle's preprocessing is resize-short-edge to 256, then center-crop to 224.
        let scale = 256.0 / w.min(h).max(1.0);
        let rw = (w * scale).round().max(224.0);
        let rh = (h * scale).round().max(224.0);
        self.crop.set_fill_style_str("#ffffff");
        self.crop.fill_rect(0.0, 0.0, 224.0, 224.0);
        self.crop.draw_image_with_html_canvas_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
            &self.source.0, x, y, w, h, ((224.0 - rw) / 2.0 + 0.5).floor(), ((224.0 - rh) / 2.0 + 0.5).floor(), rw, rh,
        )?;
        let pixels = self.crop.get_image_data(0.0, 0.0, 224.0, 224.0)?.data().0;
        let plane = 224 * 224;
        let mut tensor = vec![0.0; 3 * plane];
        for (index, pixel) in pixels.chunks_exact(4).enumerate() {
            for channel in 0..3 {
                tensor[channel * plane + index] = (f32::from(pixel[channel]) / 255.0 - MEAN[channel]) / STD[channel];
            }
        }
        let data = Float32Array::from(tensor.as_slice());
        let shape = Array::of4(&1.into(), &3.into(), &224.into(), &224.into());
        let args = Array::of3(&JsValue::from_str("float32"), &data, &shape);
        let input = Reflect::construct(&self.tensor, &args)?;
        let feeds = options(&[(&self.input, &input)])?;
        let output = resolve(method(&self.session, "run")?.call1(&self.session, &feeds)?).await?;
        let out_tensor = get(&output, &self.output)?;
        let data = get(&out_tensor, "data")?;
        let scores = std::array::from_fn(|i| {
            Reflect::get(&data, &JsValue::from(i as u32)).ok().and_then(|v| v.as_f64()).filter(|n| n.is_finite()).unwrap_or(0.0)
        });
        if let Ok(dispose) = method(&input, "dispose") {
            let _ = dispose.call0(&input);
        }
        if let Ok(dispose) = method(&out_tensor, "dispose") {
            let _ = dispose.call0(&out_tensor);
        }
        Ok(probabilities(scores))
    }
}

pub(in crate::pdf_interop) async fn detect(rgba: &[u8], width: u32, height: u32) -> Option<(u16, f64)> {
    async {
        let length = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        if width < 16 || height < 16 || rgba.len() < length {
            return None;
        }
        let cached = session().await.ok()?;
        let session = get(&cached, "session").ok()?;
        let name = |key| get(&session, key).ok()?.dyn_into::<Array>().ok()?.get(0).as_string();
        let source = ScratchCanvas::new(width, height).ok()?;
        let image = ImageData::new_with_u8_clamped_array_and_sh(Clamped(&rgba[..length]), width, height).ok()?;
        canvas_context(&source.0, "willReadFrequently", true).ok()?.put_image_data(&image, 0.0, 0.0).ok()?;
        let crop = ScratchCanvas::new(224, 224).ok()?;
        let inference = Inference {
            tensor: method(&cached, "tensor").ok()?,
            input: name("inputNames")?,
            output: name("outputNames")?,
            session,
            source,
            crop: canvas_context(&crop.0, "willReadFrequently", true).ok()?,
            _crop_canvas: crop,
        };
        let (w, h) = (f64::from(width), f64::from(height));
        let mut scores = inference.region(0.0, 0.0, w, h).await.ok()?;
        if w > h * 1.15 {
            let half = (w / 2.0).floor();
            yield_to_main().await;
            let left = inference.region(0.0, 0.0, half, h).await.ok()?;
            yield_to_main().await;
            let right = inference.region(half, 0.0, w - half, h).await.ok()?;
            scores = combine([scores, left, right]);
        } else if h > w * 1.15 && scores.iter().copied().fold(0.0, f64::max) < 0.72 {
            let half = (h / 2.0).floor();
            yield_to_main().await;
            let top = inference.region(0.0, 0.0, w, half).await.ok()?;
            yield_to_main().await;
            let bottom = inference.region(0.0, half, w, h - half).await.ok()?;
            scores = combine([scores, top, bottom]);
        }
        let best = (1..4).fold(0, |best, i| if scores[i] > scores[best] { i } else { best });
        Some(([0, 270, 180, 90][best], scores[best]))
    }
    .await
}

// Rust-only, web only: everything that has to happen before the client can start in a browser.
//
// The desktop reaches the login screen by opening files and asking the GPU for an adapter, both
// of which it can do on the spot. In a browser neither is true, so the cache is fetched over
// HTTP into memory first and the client is started from the task that finishes it.
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

// The files the client opens by name. Fetched up front rather than on demand because the boot
// sequence reads them the moment it starts and cannot wait for a network round trip mid-read.
const CACHE_FILES: [&str; 6] = [
    "main_file_cache.dat",
    "main_file_cache.idx0",
    "main_file_cache.idx1",
    "main_file_cache.idx2",
    "main_file_cache.idx3",
    "main_file_cache.idx4",
];

pub async fn fetch_bytes(url: &str) -> Option<Vec<u8>> {
    let window = web_sys::window()?;
    let response = JsFuture::from(window.fetch_with_str(url)).await.ok()?;
    let response: web_sys::Response = response.dyn_into().ok()?;
    if !response.ok() {
        super::log(&format!(
            "[web] {url} came back {} {}",
            response.status(),
            response.status_text()
        ));
        return None;
    }
    let buffer = JsFuture::from(response.array_buffer().ok()?).await.ok()?;
    Some(js_sys::Uint8Array::new(&buffer).to_vec())
}

// Pulls the whole cache down before anything reads it. 13 MB, served by the bridge.
pub async fn fetch_cache() -> bool {
    let mut total = 0;
    for name in CACHE_FILES {
        let Some(bytes) = fetch_bytes(&format!("cache/{name}")).await else {
            super::log(&format!("[web] could not fetch cache/{name}"));
            return false;
        };
        total += bytes.len();
        super::store_cache_file(name, bytes);
    }
    super::log(&format!("[web] cache loaded, {} KB", total / 1024));
    true
}

// winit makes its own canvas and leaves putting it on the page to the caller, so the client uses
// the one the page already has - which is also the one the page has sized and styled.
pub fn page_canvas() -> Option<web_sys::HtmlCanvasElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id("client")?
        .dyn_into::<web_sys::HtmlCanvasElement>()
        .ok()
}

// Puts a line in front of the user while the cache is still coming down, and takes it away once
// the client has something of its own to show.
pub fn set_status(message: &str) {
    let Some(element) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.get_element_by_id("status"))
    else {
        return;
    };
    element.set_text_content(Some(message));
}

// A canvas hands out one kind of drawing context and never a second, so asking it for a WebGPU
// one and failing would leave nothing for WebGL to ask for. This settles which of the two the
// browser can actually give before the canvas is touched at all.
//
// Reached by reflection rather than through web-sys, whose WebGPU bindings are still behind an
// unstable-API build flag that the whole crate graph would have to be built with.
pub async fn webgpu_available() -> bool {
    let Some(window) = web_sys::window() else {
        return false;
    };
    let navigator = window.navigator();
    let Ok(gpu) = js_sys::Reflect::get(&navigator, &"gpu".into()) else {
        return false;
    };
    if gpu.is_undefined() || gpu.is_null() {
        return false;
    }
    let Ok(request) = js_sys::Reflect::get(&gpu, &"requestAdapter".into()) else {
        return false;
    };
    let Ok(request) = request.dyn_into::<js_sys::Function>() else {
        return false;
    };
    let Ok(promise) = request.call0(&gpu) else {
        return false;
    };
    let Ok(promise) = promise.dyn_into::<js_sys::Promise>() else {
        return false;
    };
    // Present but handing out nothing is the headless case, and is no better than absent.
    match JsFuture::from(promise).await {
        Ok(adapter) => !adapter.is_null() && !adapter.is_undefined(),
        Err(_) => false,
    }
}

// A canvas gives out one drawing context and never a second, so changing renderer means a new
// canvas - the same bind-once problem the desktop has with GL and its window. The replacement
// goes in where the old one was, with the attributes the page gave it.
pub fn replace_canvas() -> Option<web_sys::HtmlCanvasElement> {
    let document = web_sys::window()?.document()?;
    let old = document.get_element_by_id("client")?;
    let new: web_sys::HtmlCanvasElement = document
        .create_element("canvas")
        .ok()?
        .dyn_into()
        .ok()?;
    new.set_id("client");
    new.set_width(old.get_attribute("width")?.parse().ok()?);
    new.set_height(old.get_attribute("height")?.parse().ok()?);
    let _ = new.set_attribute("tabindex", "0");
    old.replace_with_with_node_1(&new).ok()?;
    Some(new)
}

//! Cross-platform file persistence helper (`std::fs` on Native, Blob download /
//! `FileReader` upload on `wasm32`).

/// Persist `bytes` to `filename` on Native (`std::fs::write`) or trigger a
/// browser file download on `wasm32`.
pub fn save_file_bytes(
    filename: &str,
    bytes: &[u8],
) -> Result<String, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::fs::write(filename, bytes)
            .map(|()| format!("wrote {filename}"))
            .map_err(|e| format!("failed to write {filename}: {e}"))
    }

    #[cfg(target_arch = "wasm32")]
    {
        use wasm_bindgen::JsCast;
        let window = web_sys::window().ok_or("no browser window")?;
        let document = window.document().ok_or("no browser document")?;
        let array = js_sys::Uint8Array::from(bytes);
        let parts = js_sys::Array::new();
        parts.push(&array.buffer());

        let opts = web_sys::BlobPropertyBag::new();
        opts.set_type("application/octet-stream");
        let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(
            &parts, &opts,
        )
        .map_err(|e| format!("Blob error: {e:?}"))?;
        let url = web_sys::Url::create_object_url_with_blob(&blob)
            .map_err(|e| format!("createObjectURL error: {e:?}"))?;

        let anchor: web_sys::HtmlAnchorElement = document
            .create_element("a")
            .map_err(|e| format!("createElement(a) error: {e:?}"))?
            .dyn_into()
            .map_err(|_| "failed to cast HtmlAnchorElement")?;
        anchor.set_href(&url);
        anchor.set_download(filename);
        anchor.click();
        let _ = web_sys::Url::revoke_object_url(&url);
        Ok(format!("downloaded {filename}"))
    }
}

/// Read `filename` from disk on Native (`std::fs::read`).
#[cfg(not(target_arch = "wasm32"))]
pub fn read_file_bytes_native(filename: &str) -> Result<Vec<u8>, String> {
    std::fs::read(filename)
        .map_err(|e| format!("failed to read {filename}: {e}"))
}

/// Trigger a browser `<input type="file">` picker on `wasm32` and invoke
/// `on_loaded(filename, bytes)` when the user selects a file.
#[cfg(target_arch = "wasm32")]
pub fn pick_file_bytes<F: Fn(String, Vec<u8>) + 'static>(
    accept: &str,
    on_loaded: F,
) {
    use std::rc::Rc;
    use wasm_bindgen::{
        closure::Closure,
        JsCast,
    };

    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(document) = window.document() else {
        return;
    };
    let Ok(el) = document.create_element("input") else {
        return;
    };
    let Ok(input) = el.dyn_into::<web_sys::HtmlInputElement>() else {
        return;
    };
    input.set_type("file");
    input.set_accept(accept);

    let on_loaded = Rc::new(on_loaded);
    let input_clone = input.clone();
    let onchange = Closure::<dyn FnMut()>::new(move || {
        let Some(files) = input_clone.files() else {
            return;
        };
        let Some(file) = files.get(0) else {
            return;
        };
        let fname = file.name();
        let Ok(reader) = web_sys::FileReader::new() else {
            return;
        };
        let reader_clone = reader.clone();
        let cb = on_loaded.clone();
        let onload = Closure::<dyn FnMut()>::new(move || {
            if let Ok(result) = reader_clone.result() {
                if let Ok(buf) = result.dyn_into::<js_sys::ArrayBuffer>() {
                    let bytes = js_sys::Uint8Array::new(&buf).to_vec();
                    cb(fname.clone(), bytes);
                }
            }
        });
        reader.set_onload(Some(onload.as_ref().unchecked_ref()));
        onload.forget();
        let _ = reader.read_as_array_buffer(&file);
    });
    input.set_onchange(Some(onchange.as_ref().unchecked_ref()));
    onchange.forget();
    input.click();
}

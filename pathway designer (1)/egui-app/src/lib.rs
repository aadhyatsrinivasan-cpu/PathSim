//! Rust-owned modeling core. Text formats are adapters, never application state.
pub mod antimony;
pub mod model;
pub mod sbml;
pub mod simulation;
#[cfg(target_arch = "wasm32")]
mod ui;
pub mod ui_layout;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn import_antimony(source: &str) -> Result<String, wasm_bindgen::JsValue> {
    antimony::read(source)
        .map(|m| m.to_value().to_string())
        .map_err(|e| wasm_bindgen::JsValue::from_str(&e.to_string()))
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn export_antimony(model: &str) -> Result<String, wasm_bindgen::JsValue> {
    let m: model::Model =
        serde_json::from_str(model).map_err(|e| wasm_bindgen::JsValue::from_str(&e.to_string()))?;
    antimony::write(&m).map_err(|e| wasm_bindgen::JsValue::from_str(&e))
}

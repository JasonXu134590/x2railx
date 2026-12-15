// SPDX-License-Identifier: GPL-3.0-only
//! Standalone converter. No editor, parent-directory or remote runtime dependency.
pub mod rmp;
pub mod aarc;
pub mod cslmap;
pub mod model { pub mod project; }
pub mod geometry { pub mod native_geometry; pub mod sections; }
pub mod assets { pub mod raster_asset; }
pub mod storage { pub mod railx4; pub use railx4 as railx; }
mod text_metrics;

pub const MAX_INPUT: usize = 128 * 1024 * 1024;
pub fn import(bytes: &[u8], name: &str) -> anyhow::Result<rmp::Imported> {
    import_with_mode(bytes, name, cslmap::TransitMode::Both)
}

pub fn import_with_mode(bytes: &[u8], name: &str, mode: cslmap::TransitMode) -> anyhow::Result<rmp::Imported> {
    import_with_options(bytes, name, mode, true)
}

pub fn import_with_options(bytes: &[u8], name: &str, mode: cslmap::TransitMode, simplify_paths: bool) -> anyhow::Result<rmp::Imported> {
    prepare(bytes,name,mode,simplify_paths,None)
}

pub fn prepare(bytes:&[u8],name:&str,mode:cslmap::TransitMode,simplify_paths:bool, request:Option<&mut Option<String>>) -> anyhow::Result<rmp::Imported> {
    anyhow::ensure!(bytes.len() <= MAX_INPUT, "文件超过 128 MiB 限制");
    if bytes.starts_with(&[0x1f, 0x8b]) || name.to_ascii_lowercase().ends_with(".cslmap") || std::str::from_utf8(bytes).is_ok_and(|s| s.trim_start_matches('\u{feff}').trim_start().starts_with('<')) {
        return cslmap::import(bytes, name, mode, simplify_paths);
    }
    let value = model::project::parse_json_text(std::str::from_utf8(bytes)?)?;
    anyhow::ensure!(value["schema"] != "railx.project", "原生 RAILX 项目无需再次转换");
    let lower_name = name.to_ascii_lowercase();
    if aarc::recognizes(&value)
        || value["schema"] == "aarc.project"
        || lower_name.ends_with(".aarc.json")
    {
        return Ok(rmp::Imported {
            project: aarc::import_prepared(&value, name, request)?,
            notes: aarc::import_warnings(&value),
        });
    }
    anyhow::ensure!(value.get("schema").is_none(), "请选择支持的外部地图文件");
    rmp::import_rmp(&value, name)
}

pub fn detect_required_packages(bytes: &[u8], name: &str) -> Vec<&'static str> {
    if bytes.len() > MAX_INPUT
        || bytes.starts_with(&[0x1f, 0x8b])
        || name.to_ascii_lowercase().ends_with(".cslmap")
        || std::str::from_utf8(bytes)
            .is_ok_and(|s| s.trim_start_matches('\u{feff}').trim_start().starts_with('<'))
    {
        return Vec::new();
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Vec::new();
    };
    let Ok(value) = model::project::parse_json_text(text) else {
        return Vec::new();
    };
    if value.get("schema").is_some()
        || aarc::recognizes(&value)
        || name.to_ascii_lowercase().ends_with(".aarc.json")
    {
        return Vec::new();
    }
    rmp::store::detect_required_packages(&value)
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn detect_packages(bytes: &[u8], name: &str) -> js_sys::Array {
    let list = js_sys::Array::new();
    for city in detect_required_packages(bytes, name) {
        list.push(&city.into());
    }
    list
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn register_store_package(city: &str, json: &str) -> Result<(), wasm_bindgen::JsValue> {
    rmp::store::register_package(city, json)
        .map_err(|e| wasm_bindgen::JsValue::from_str(&format!("{e:#}")))
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn convert_rmp(bytes: &[u8], name: &str) -> Result<js_sys::Object, wasm_bindgen::JsValue> {
    convert_map(bytes, name, "both", true)
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn convert_map(bytes: &[u8], name: &str, mode: &str, simplify_paths: bool) -> Result<js_sys::Object, wasm_bindgen::JsValue> {
    use wasm_bindgen::JsValue;
    let imported = cslmap::TransitMode::parse(mode).and_then(|mode| import_with_options(bytes, name, mode, simplify_paths)).map_err(|e| JsValue::from_str(&format!("{e:#}")))?;
    encode_web(imported)
}

#[cfg(target_arch="wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub struct Conversion { imported:rmp::Imported, request:Option<String> }

#[cfg(target_arch="wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
impl Conversion {
    #[wasm_bindgen::prelude::wasm_bindgen(constructor)]
    pub fn new(bytes:&[u8],name:&str,mode:&str,simplify:bool)->Result<Conversion,wasm_bindgen::JsValue>{
        let mut request=None;
        let imported=cslmap::TransitMode::parse(mode).and_then(|m| prepare(bytes,name,m,simplify,Some(&mut request)))
            .map_err(|e| wasm_bindgen::JsValue::from_str(&format!("{e:#}")))?;
        Ok(Self{imported,request})
    }
    pub fn request(&mut self)->Option<String>{self.request.take()}
    pub fn finish(mut self, patch:Option<String>)->Result<js_sys::Object,wasm_bindgen::JsValue>{
        if let Some(raw)=patch {
            if let Err(e)=aarc::vm::apply(&mut self.imported,&raw){
                self.imported.notes.push(format!("车站样式回退：{e}"));
            }
        }
        encode_web(self.imported)
    }
}

#[cfg(target_arch="wasm32")]
fn encode_web(imported:rmp::Imported)->Result<js_sys::Object,wasm_bindgen::JsValue>{
    use wasm_bindgen::JsValue;
    let encoded = storage::railx4::encode(&imported.project).map_err(|e| JsValue::from_str(&format!("{e:#}")))?;
    let result = js_sys::Object::new();
    js_sys::Reflect::set(&result, &"bytes".into(), &js_sys::Uint8Array::from(encoded.as_slice()))?;
    let notes = js_sys::Array::new();
    for note in imported.notes { notes.push(&note.into()); }
    js_sys::Reflect::set(&result, &"notes".into(), &notes)?;
    Ok(result)
}

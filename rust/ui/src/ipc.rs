use serde::de::DeserializeOwned;
use serde_json::Value;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = ["window", "cc"], js_name = call, catch)]
    async fn js_call(command: &str, json: &str) -> Result<JsValue, JsValue>;

    #[wasm_bindgen(js_namespace = ["window", "cc"], js_name = on)]
    fn js_on(event: &str, callback: &js_sys::Function);

    #[wasm_bindgen(js_namespace = ["window", "cc"], js_name = transition)]
    fn js_transition(change: &js_sys::Function);
}

fn message(e: JsValue) -> String {
    e.as_string().unwrap_or_else(|| "Something went wrong".into())
}

pub async fn call<T: DeserializeOwned>(command: &str, args: Value) -> Result<T, String> {
    let out = js_call(command, &args.to_string()).await.map_err(message)?;
    serde_json::from_str(&out.as_string().unwrap_or_default()).map_err(|e| e.to_string())
}

pub fn listen(event: &str, mut handler: impl FnMut(String) + 'static) {
    let closure = Closure::<dyn FnMut(String)>::new(move |json| handler(json));
    js_on(event, closure.as_ref().unchecked_ref());
    closure.forget();
}

pub fn transition(change: impl FnOnce() + 'static) {
    let closure = Closure::once_into_js(change);
    js_transition(closure.unchecked_ref());
}

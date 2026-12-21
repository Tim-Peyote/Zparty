fn main() -> Result<(), Box<dyn std::error::Error>> {
    wasm_bindgen_cli_support::Bindgen::new()
        .input_path("engine/target/wasm32-unknown-unknown/release/zparty_client.wasm")
        .web(true)?
        .typescript(true)
        .generate("src/generated")?;
    Ok(())
}

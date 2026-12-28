fn main() {
    // A assinatura do software (se existir na raiz do projecto) entra no programa ao compilar.
    println!("cargo:rerun-if-changed=../software-assinado.json");
    let assinatura = std::fs::read_to_string("../software-assinado.json").unwrap_or_default();
    let destino = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("software-assinado.json");
    std::fs::write(destino, assinatura).unwrap();
    tauri_build::build()
}

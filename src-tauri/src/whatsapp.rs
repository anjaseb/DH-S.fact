// Passo 5 da fase DH s.fact: abre o WhatsApp (no navegador ou na aplicação) com a mensagem escrita.

fn codificar(t: &str) -> String {
    t.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[tauri::command]
pub fn abrir_whatsapp(texto: String) -> Result<(), String> {
    // O endereço é fixo e o texto vai todo codificado; o limite evita endereços demasiado longos.
    let texto: String = texto.chars().take(600).collect();
    let url = format!("https://wa.me/?text={}", codificar(&texto));
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", &url]).spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(&url).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(&url).spawn();
    r.map(|_| ()).map_err(|e| format!("Não foi possível abrir o WhatsApp: {e}"))
}

#[cfg(test)]
mod testes {
    #[test]
    fn codifica_o_texto() {
        assert_eq!(super::codificar("a b&c\nç"), "a%20b%26c%0A%C3%A7");
    }
}

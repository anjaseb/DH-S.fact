//! Abrir e fechar o sistema: cada dia começa fechado para os balconistas.
use crate::cmds::{bloquear, exigir};
use crate::db::Guarda;
use rusqlite::{params, Connection};
use tauri::State;

/// Aberto só se o administrador o abriu hoje (data do computador).
pub(crate) fn aberto(c: &Connection) -> Result<bool, String> {
    c.query_row(
        "SELECT EXISTS (SELECT 1 FROM configuracao WHERE chave = 'sistema_aberto' AND valor = date('now', 'localtime'))",
        [],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

fn definir(c: &Connection, abrir: bool) -> Result<(), String> {
    c.execute(
        "INSERT INTO configuracao (chave, valor) VALUES ('sistema_aberto', CASE WHEN ?1 THEN date('now', 'localtime') ELSE '' END)
         ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor",
        params![abrir],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn estado_sistema(estado: State<'_, Guarda>) -> Result<bool, String> {
    let g = bloquear(&estado)?;
    aberto(exigir(&g, false)?)
}

#[tauri::command]
pub fn definir_sistema(estado: State<'_, Guarda>, abrir: bool) -> Result<(), String> {
    let g = bloquear(&estado)?;
    definir(exigir(&g, true)?, abrir)
}

#[derive(serde::Serialize)]
pub struct Dispositivo {
    nome: String,
    /// Data e hora do último envio online (vazio: nunca enviado).
    ultimo_envio: String,
}

fn valor(c: &Connection, chave: &str) -> Result<String, String> {
    c.query_row("SELECT COALESCE((SELECT valor FROM configuracao WHERE chave = ?1), '')", params![chave], |r| r.get(0))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn obter_dispositivo(estado: State<'_, Guarda>) -> Result<Dispositivo, String> {
    let g = bloquear(&estado)?;
    let c = exigir(&g, false)?;
    let mut nome = valor(c, "dispositivo_nome")?;
    if nome.is_empty() {
        nome = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Este computador".into());
    }
    Ok(Dispositivo { nome, ultimo_envio: valor(c, "online_ultimo")? })
}

/// Nome vazio: volta ao nome do computador no Windows.
#[tauri::command]
pub fn guardar_dispositivo(estado: State<'_, Guarda>, nome: String) -> Result<(), String> {
    let nome: String = nome.trim().chars().take(40).collect();
    let g = bloquear(&estado)?;
    exigir(&g, true)?
        .execute(
            "INSERT INTO configuracao (chave, valor) VALUES ('dispositivo_nome', ?1)
             ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor",
            params![nome],
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn comeca_fechado_abre_e_fecha() {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::migrar(&mut c).unwrap();
        assert!(!aberto(&c).unwrap());
        definir(&c, true).unwrap();
        assert!(aberto(&c).unwrap());
        definir(&c, false).unwrap();
        assert!(!aberto(&c).unwrap());
    }
}

/// Grava o manual (incluído no programa) na pasta temporária e abre-o no leitor de PDF do computador.
#[tauri::command]
pub fn abrir_manual() -> Result<(), String> {
    let f = std::env::temp_dir().join("DH-sfact-manual.pdf");
    // Se já estiver aberto, a gravação pode falhar: abre-se o que existe.
    let gravado = std::fs::write(&f, include_bytes!("../../docs/manual.pdf"));
    if !f.exists() {
        gravado.map_err(|e| format!("Não foi possível gravar o manual: {e}"))?;
    }
    #[cfg(target_os = "windows")]
    let r = std::process::Command::new("rundll32").arg("url.dll,FileProtocolHandler").arg(&f).spawn();
    #[cfg(target_os = "macos")]
    let r = std::process::Command::new("open").arg(&f).spawn();
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let r = std::process::Command::new("xdg-open").arg(&f).spawn();
    r.map(|_| ()).map_err(|e| format!("Não foi possível abrir o manual: {e}"))
}

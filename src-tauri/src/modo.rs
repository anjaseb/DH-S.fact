//! Modo de experiência (base de dados à parte, sem valor fiscal e sem envios) ou modo real.
use crate::cmds::{bloquear, exigir};
use crate::db::Guarda;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{Manager, State};

/// A existência deste ficheiro na pasta de dados liga o modo de experiência.
const MARCADOR: &str = "modo-experiencia";
static EXPERIENCIA: AtomicBool = AtomicBool::new(false);

/// Lido uma vez no arranque; mudar de modo reinicia o programa.
pub fn carregar(dir: &Path) {
    EXPERIENCIA.store(dir.join(MARCADOR).exists(), Ordering::SeqCst);
}

pub fn experiencia() -> bool {
    EXPERIENCIA.load(Ordering::SeqCst)
}

pub fn base_de_dados(dir: &Path) -> PathBuf {
    dir.join(if experiencia() { "experiencia.db" } else { "fiskora.db" })
}

pub fn pasta_copias(dir: &Path) -> PathBuf {
    dir.join(if experiencia() { "copias-experiencia" } else { "copias-automaticas" })
}

/// Recusa, no modo de experiência, o que sai do computador.
pub fn so_no_real() -> Result<(), String> {
    if experiencia() {
        return Err("No modo de experiência nada é enviado.".into());
    }
    Ok(())
}

#[tauri::command]
pub fn modo_experiencia() -> bool {
    experiencia()
}

#[tauri::command]
pub fn mudar_modo(app: tauri::AppHandle, estado: State<'_, Guarda>, ligar: bool) -> Result<(), String> {
    {
        let g = bloquear(&estado)?;
        // Sem sessão só se muda na primeira utilização, ou para sair da experiência.
        if g.sessao.is_some() {
            exigir(&g, true)?;
        } else if !experiencia() {
            let utilizadores: i64 = g
                .conn
                .as_ref()
                .ok_or("Base de dados indisponível.")?
                .query_row("SELECT count(*) FROM utilizador", [], |r| r.get(0))
                .map_err(|e| e.to_string())?;
            if utilizadores > 0 {
                return Err("Só o administrador pode mudar de modo. Inicie sessão primeiro.".into());
            }
        }
    }
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let marcador = dir.join(MARCADOR);
    if ligar {
        std::fs::write(&marcador, b"1").map_err(|e| e.to_string())?;
    } else if marcador.exists() {
        std::fs::remove_file(&marcador).map_err(|e| e.to_string())?;
    }
    app.restart()
}

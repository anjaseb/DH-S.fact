//! Cópias feitas com o programa aberto: uma local por dia e, se configurada, uma com senha noutro disco.

use std::path::{Path, PathBuf};

use rusqlite::{params, Connection};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::cmds::{bloquear, exigir};
use crate::db::Guarda;
use crate::{copias, db, modo};

const GUARDAR_EXTERNAS: usize = 30;

fn es(e: impl ToString) -> String {
    e.to_string()
}

fn ler(c: &Connection, chave: &str) -> Result<String, String> {
    c.query_row("SELECT COALESCE((SELECT valor FROM configuracao WHERE chave = ?1), '')", params![chave], |r| r.get(0))
        .map_err(es)
}

fn gravar(c: &Connection, chave: &str, valor: &str) -> Result<(), String> {
    c.execute(
        "INSERT INTO configuracao (chave, valor) VALUES (?1, ?2) ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor",
        params![chave, valor],
    )
    .map(|_| ())
    .map_err(es)
}

fn copiar_fora(c: &Connection, db_ficheiro: &Path, pasta: &str, hoje: &str) -> Result<(), String> {
    let pasta = PathBuf::from(pasta);
    // Não se cria a pasta: se o disco externo não estiver ligado, tem de dar erro.
    if !pasta.is_dir() {
        return Err("A pasta de destino não está disponível. Ligue o disco.".into());
    }
    let destino = pasta.join(format!("dh-sfact-diaria-{hoje}.{}", copias::EXTENSAO));
    if destino.exists() {
        return Ok(());
    }
    let chave = db::ler_chave()?.ok_or("A chave de cifra não foi encontrada.")?;
    copias::criar(db_ficheiro, c, &chave, &destino, &ler(c, "copia_externa_senha")?)?;
    copias::registar_copia(c)?;
    let mut nomes: Vec<PathBuf> = std::fs::read_dir(&pasta)
        .map_err(es)?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("dh-sfact-diaria-") && n.ends_with(copias::EXTENSAO)))
        .collect();
    nomes.sort();
    nomes.reverse();
    for velho in nomes.into_iter().skip(GUARDAR_EXTERNAS) {
        let _ = std::fs::remove_file(velho);
    }
    Ok(())
}

fn fazer(app: &AppHandle) -> Result<(), String> {
    let dir = app.path().app_data_dir().map_err(es)?;
    let db_ficheiro = modo::base_de_dados(&dir);
    let estado = app.state::<Guarda>();
    // A base fica bloqueada durante a cópia, para ninguém escrever a meio.
    let g = bloquear(&estado)?;
    let c = g.conn.as_ref().ok_or("Base de dados indisponível.")?;
    crate::integridade::verificar(c, &dir);
    // Com a base comprometida não se fazem cópias: apagariam as boas.
    crate::integridade::exigir_integra()?;
    let hoje = copias::data_hoje();
    let _ = c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
    let local = copias::copia_automatica(&db_ficheiro, &modo::pasta_copias(&dir), &hoje, 7);
    let pasta = ler(c, "copia_externa_pasta")?;
    if !pasta.is_empty() && !modo::experiencia() {
        let erro = copiar_fora(c, &db_ficheiro, &pasta, &hoje).err().unwrap_or_default();
        gravar(c, "copia_externa_erro", &erro)?;
    }
    local
}

/// Verifica pouco depois de abrir e depois de hora a hora.
pub fn iniciar(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(30));
        loop {
            let _ = fazer(&app);
            std::thread::sleep(std::time::Duration::from_secs(3600));
        }
    });
}

#[derive(Serialize)]
pub struct CopiaExterna {
    pasta: String,
    erro: String,
}

#[tauri::command]
pub fn estado_copia_externa(estado: State<'_, Guarda>) -> Result<CopiaExterna, String> {
    let g = bloquear(&estado)?;
    let c = exigir(&g, true)?;
    Ok(CopiaExterna { pasta: ler(c, "copia_externa_pasta")?, erro: ler(c, "copia_externa_erro")? })
}

#[tauri::command(async)]
pub fn escolher_pasta_copia(app: AppHandle) -> Option<String> {
    app.dialog().file().blocking_pick_folder().map(|p| p.to_string())
}

/// Pasta vazia desliga a cópia externa.
#[tauri::command]
pub fn guardar_copia_externa(estado: State<'_, Guarda>, pasta: String, senha: String) -> Result<(), String> {
    let pasta = pasta.trim();
    if !pasta.is_empty() {
        if !Path::new(pasta).is_dir() {
            return Err("Escolha uma pasta que exista.".into());
        }
        copias::validar_senha(&senha)?;
    }
    let g = bloquear(&estado)?;
    let c = exigir(&g, true)?;
    gravar(c, "copia_externa_pasta", pasta)?;
    gravar(c, "copia_externa_senha", if pasta.is_empty() { "" } else { &senha })?;
    gravar(c, "copia_externa_erro", "")
}

//! Actualizações assinadas do programa (passo 11, parte 2).
//!
//! O programa só procura e instala versões quando o administrador o pede. O ficheiro descarregado
//! tem de ter uma assinatura que confira com a chave pública gravada em `tauri.conf.json`
//! (`plugins.updater.pubkey`); se não conferir, o plugin recusa-o e nada é instalado.
//! As chamadas à rede são feitas aqui, em Rust, por isso a política de segurança da interface
//! (CSP) não precisa de abrir nenhum endereço.

use crate::cmds::{bloquear, exigir};
use crate::db::Guarda;
use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_updater::UpdaterExt;

/// Ficheiro deixado na pasta de dados antes de instalar. No arranque seguinte, o programa vê-o
/// e guarda uma cópia automática nova (mesmo que já exista a do dia) antes de migrar a base.
pub const MARCADOR_COPIA: &str = "copia-antes-da-actualizacao";

#[derive(Serialize)]
pub struct InfoActualizacao {
    pub configurada: bool,
    pub versao_actual: String,
    pub nova_versao: Option<String>,
    pub notas: Option<String>,
}

/// A configuração só vale se tiver uma chave pública verdadeira e pelo menos um endereço.
pub fn config_valida(c: &Value) -> bool {
    let chave_ok = c
        .get("pubkey")
        .and_then(|v| v.as_str())
        .map(|p| !p.trim().is_empty() && !p.contains("SUBSTITUIR"))
        .unwrap_or(false);
    let sitio_ok = c
        .get("endpoints")
        .and_then(|v| v.as_array())
        .map(|a| !a.is_empty())
        .unwrap_or(false);
    chave_ok && sitio_ok
}

fn configurada(app: &AppHandle) -> bool {
    app.config()
        .plugins
        .0
        .get("updater")
        .map(config_valida)
        .unwrap_or(false)
}

fn erro_rede(e: impl std::fmt::Display) -> String {
    format!("Não foi possível procurar ou obter a actualização (verifique a ligação à Internet): {e}")
}

/// Pergunta ao servidor se há versão mais recente. Não instala nada.
#[tauri::command]
pub async fn procurar_actualizacao(
    app: AppHandle,
    estado: State<'_, Guarda>,
) -> Result<InfoActualizacao, String> {
    {
        let g = bloquear(&estado)?;
        exigir(&g, true)?;
    }
    let versao_actual = env!("CARGO_PKG_VERSION").to_string();
    if !configurada(&app) {
        return Ok(InfoActualizacao { configurada: false, versao_actual, nova_versao: None, notas: None });
    }
    let updater = app.updater().map_err(erro_rede)?;
    let encontrada = updater.check().await.map_err(erro_rede)?;
    Ok(match encontrada {
        Some(u) => InfoActualizacao {
            configurada: true,
            versao_actual,
            nova_versao: Some(u.version.clone()),
            notas: u.body.clone(),
        },
        None => InfoActualizacao { configurada: true, versao_actual, nova_versao: None, notas: None },
    })
}

/// Descarrega, verifica a assinatura, instala e reinicia. No Windows o instalador fecha o
/// programa; o `restart` cobre os outros sistemas.
#[tauri::command]
pub async fn instalar_actualizacao(app: AppHandle, estado: State<'_, Guarda>) -> Result<(), String> {
    {
        let g = bloquear(&estado)?;
        exigir(&g, true)?;
    }
    if !configurada(&app) {
        return Err("As actualizações ainda não estão configuradas nesta versão do programa.".into());
    }
    let updater = app.updater().map_err(erro_rede)?;
    let update = updater
        .check()
        .await
        .map_err(erro_rede)?
        .ok_or("Já tem a versão mais recente.")?;

    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let marcador = dir.join(MARCADOR_COPIA);
    std::fs::write(&marcador, update.version.as_bytes()).map_err(|e| e.to_string())?;

    if let Err(e) = update.download_and_install(|_, _| {}, || {}).await {
        let _ = std::fs::remove_file(&marcador);
        return Err(erro_rede(e));
    }
    app.restart();
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    #[test]
    fn recusa_chave_de_exemplo() {
        let c = json!({"pubkey": "SUBSTITUIR-PELA-CHAVE-PUBLICA", "endpoints": ["https://exemplo.ao/latest.json"]});
        assert!(!config_valida(&c));
    }

    #[test]
    fn recusa_sem_endereco_ou_sem_chave() {
        assert!(!config_valida(&json!({"pubkey": "dW50cnVzdGVkIGNvbW1lbnQ=", "endpoints": []})));
        assert!(!config_valida(&json!({"endpoints": ["https://exemplo.ao/latest.json"]})));
        assert!(!config_valida(&json!({"pubkey": "  ", "endpoints": ["https://exemplo.ao/latest.json"]})));
    }

    #[test]
    fn aceita_configuracao_completa() {
        let c = json!({"pubkey": "dW50cnVzdGVkIGNvbW1lbnQ=", "endpoints": ["https://exemplo.ao/latest.json"]});
        assert!(config_valida(&c));
    }
}

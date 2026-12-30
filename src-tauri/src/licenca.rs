//! Regras do plano verificadas no Rust. A licença fica na base de dados cifrada e só o Rust a grava.
use crate::cmds::{bloquear, exigir};
use crate::db::Guarda;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use tauri::State;

// Gerado por ferramentas/definir-dominio.mjs.
include!("licenca_dados.rs");

fn gravar(c: &Connection, chave: &str, valor: &str) -> Result<(), String> {
    c.execute(
        "INSERT INTO configuracao (chave, valor) VALUES (?1, ?2)
         ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor",
        params![chave, valor],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// Plano pago em vigor para o NIF actual. Sem servidor configurado ou em experiência não há limites.
pub fn paga(c: &Connection) -> Result<bool, String> {
    if URL.is_empty() || crate::modo::experiencia() {
        return Ok(true);
    }
    // Guarda a data mais alta já vista: atrasar o relógio do computador não prolonga o plano.
    c.execute(
        "INSERT INTO configuracao (chave, valor) VALUES ('licenca_visto', date('now', '+1 hour'))
         ON CONFLICT (chave) DO UPDATE SET valor = max(valor, excluded.valor)",
        [],
    )
    .map_err(|e| e.to_string())?;
    let em_vigor: bool = c.query_row(
        "SELECT EXISTS (SELECT 1 FROM configuracao f, configuracao n, configuracao v, empresa e
          WHERE f.chave = 'licenca_fim' AND n.chave = 'licenca_nif' AND v.chave = 'licenca_visto'
            AND n.valor = upper(trim(e.nif)) AND f.valor > v.valor)",
        [],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())?;
    Ok(em_vigor && COMPUTADOR.get().map_or(Ok(true), |id| pc_activado(c, id))?)
}

/// Recusa mais um utilizador activo quando o plano grátis já está cheio.
pub fn cabe_utilizador(c: &Connection) -> Result<(), String> {
    if LIMITE == 0 || paga(c)? {
        return Ok(());
    }
    let activos: i64 = c
        .query_row("SELECT COUNT(*) FROM utilizador WHERE activo = 1", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if activos >= LIMITE {
        return Err(format!("O plano grátis permite {LIMITE} utilizador(es) activo(s)."));
    }
    Ok(())
}

fn perguntar(nif: String) -> Result<Option<String>, String> {
    std::thread::spawn(move || -> Result<Option<String>, String> {
        let r = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .map_err(|e| e.to_string())?
            .post(format!("{URL}/rest/v1/rpc/estado_licenca"))
            .header("apikey", CHAVE)
            .header("Content-Type", "application/json")
            .body(json!({ "p_nif": nif }).to_string())
            .send()
            .map_err(|e| format!("Sem ligação ao servidor: {e}"))?;
        if !r.status().is_success() {
            return Err("Não foi possível confirmar o plano.".into());
        }
        let v: Value = serde_json::from_str(&r.text().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        Ok(v[0]["fim"].as_str().map(String::from))
    })
    .join()
    .map_err(|_| "Erro interno ao confirmar o plano.".to_string())?
}

/// Diz se há plano pago. Confirma no servidor uma vez por dia, para saber de planos anulados.
/// Sem ligação, vale o que está guardado.
#[tauri::command(async)]
pub fn plano_pago(estado: State<'_, Guarda>) -> Result<bool, String> {
    let (nif, guardado) = {
        let g = bloquear(&estado)?;
        let c = exigir(&g, false)?;
        if URL.is_empty() || crate::modo::experiencia() {
            return Ok(true);
        }
        let guardado = paga(c)?;
        let hoje: bool = c
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM configuracao WHERE chave = 'licenca_confirmado' AND valor = date('now'))",
                [],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if guardado && hoje {
            return Ok(true);
        }
        // Regista a tentativa: sem internet, não se espera pelo servidor a cada operação.
        c.execute(
            "INSERT INTO configuracao (chave, valor) VALUES ('licenca_confirmado', date('now'))
             ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor",
            [],
        )
        .map_err(|e| e.to_string())?;
        let nif: String = c
            .query_row("SELECT upper(trim(nif)) FROM empresa WHERE id = 1", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        (nif, guardado)
    };
    let resposta = match perguntar(nif.clone()) {
        Ok(r) => r,
        Err(_) if guardado => return Ok(true),
        Err(e) => return Err(e),
    };
    let g = bloquear(&estado)?;
    let c = exigir(&g, false)?;
    match resposta {
        Some(fim) => {
            gravar(c, "licenca_nif", &nif)?;
            gravar(c, "licenca_fim", &fim)?;
            // O servidor confirmou o plano: a data vista volta a ser a do computador
            // (um relógio adiantado por engano deixava o plano "expirado" para sempre).
            c.execute("DELETE FROM configuracao WHERE chave = 'licenca_visto'", []).map_err(|e| e.to_string())?;
        }
        // O servidor respondeu que não há plano em vigor: esquece o guardado.
        None => {
            c.execute("DELETE FROM configuracao WHERE chave = 'licenca_fim'", []).map_err(|e| e.to_string())?;
        }
    }
    paga(c)
}

// Identificador deste computador. Fica num ficheiro fora da base de dados, para que restaurar
// uma cópia noutro computador não o leve atrás.
static COMPUTADOR: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn identificador(dir: &std::path::Path) -> Option<String> {
    let f = dir.join("computador-id");
    if let Ok(t) = std::fs::read_to_string(&f) {
        if t.trim().len() >= 16 {
            return Some(t.trim().to_string());
        }
    }
    let novo = crate::agt::uuid_v4();
    std::fs::write(&f, &novo).ok()?;
    Some(novo)
}

/// A facturação nunca é bloqueada pelo plano: sem Premium o programa trabalha como grátis.
/// Só uma instalação alterada é recusada.
pub fn computador_permitido(_c: &Connection) -> Result<(), String> {
    crate::integridade::exigir_integra()
}

/// Este computador foi activado com o código. Com assinatura configurada, exige a licença
/// assinada pelo servidor para este NIF e este computador (vale 30 dias sem internet).
fn pc_activado(c: &Connection, id: &str) -> Result<bool, String> {
    let ler = |chave: &str| -> Result<String, String> {
        c.query_row("SELECT COALESCE((SELECT valor FROM configuracao WHERE chave = ?1), '')", params![chave], |r| r.get(0))
            .map_err(|e| e.to_string())
    };
    if CHAVE_LICENCA.is_empty() {
        return Ok(ler("pc_activo")? == id);
    }
    let nif: String = c
        .query_row("SELECT upper(trim(nif)) FROM empresa WHERE id = 1", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    Ok(token_valido(&ler("licenca_assinada")?, CHAVE_LICENCA, &nif, id, &ler("licenca_visto")?))
}

/// Pergunta ao servidor. Devolve o estado deste computador; sem resposta nada muda.
fn verificar(estado: &Guarda, id: &str) -> Result<String, String> {
    let codigo: String;
    if URL.is_empty() || crate::modo::experiencia() {
        return Ok("ok".into());
    }
    let nif: String = {
        let g = bloquear(estado)?;
        let c = g.conn.as_ref().ok_or("Base de dados indisponível.")?;
        codigo = c
            .query_row("SELECT COALESCE((SELECT valor FROM configuracao WHERE chave = 'codigo_activacao'), '')", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        c.query_row("SELECT upper(trim(nif)) FROM empresa WHERE id = 1", [], |r| r.get(0))
            .map_err(|e| e.to_string())?
    };
    let r = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?
        .post(if CHAVE_LICENCA.is_empty() { format!("{URL}/rest/v1/rpc/activar_computador") } else { format!("{URL}/functions/v1/licenca") })
        .header("apikey", CHAVE)
        .header("Content-Type", "application/json")
        .body(json!({ "p_nif": nif, "p_id": id, "p_codigo": codigo }).to_string())
        .send()
        .map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err("Não foi possível confirmar o computador.".into());
    }
    let v: Value = serde_json::from_str(&r.text().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    // Sem assinatura o servidor devolve só o estado; a função "licenca" devolve também a licença.
    let resposta = v.as_str().or_else(|| v["estado"].as_str()).ok_or("Resposta inesperada do servidor.")?.to_string();
    let g = bloquear(estado)?;
    let c = g.conn.as_ref().ok_or("Base de dados indisponível.")?;
    if resposta == "ok" {
        gravar(c, "pc_activo", id)?;
        if let Some(token) = v["licenca"].as_str() {
            gravar(c, "licenca_assinada", token)?;
        }
    } else {
        c.execute("DELETE FROM configuracao WHERE chave IN ('pc_activo', 'licenca_assinada')", []).map_err(|e| e.to_string())?;
    }
    Ok(resposta)
}

/// Guarda o código de activação e regista logo este computador.
#[tauri::command(async)]
pub fn activar_codigo(estado: State<'_, Guarda>, codigo: String) -> Result<(), String> {
    let codigo = codigo.trim().to_uppercase();
    if codigo.len() != 12 || !codigo.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("O código tem 12 letras e algarismos.".into());
    }
    crate::modo::so_no_real()?;
    let id = COMPUTADOR.get().ok_or("Não foi possível identificar este computador.")?;
    {
        let g = bloquear(&estado)?;
        gravar(exigir(&g, true)?, "codigo_activacao", &codigo)?;
    }
    let guarda: &Guarda = &estado;
    let resposta = std::thread::scope(|s| s.spawn(|| verificar(guarda, id)).join())
        .map_err(|_| "Erro interno na activação.".to_string())??;
    match resposta.as_str() {
        "ok" => Ok(()),
        "limite" => Err("Este computador passa o limite do plano (6 meses: 6, anual: 10). Substitua um computador ou peça ao produtor para libertar.".into()),
        "codigo" => Err("Código de activação errado.".into()),
        _ => Err("Não há plano em vigor para este NIF.".into()),
    }
}

/// Liberta o computador há mais tempo sem contacto, para este ocupar o lugar (2 vezes por ano).
#[tauri::command(async)]
pub fn substituir_computador(estado: State<'_, Guarda>, codigo: String) -> Result<(), String> {
    crate::modo::so_no_real()?;
    let id = COMPUTADOR.get().ok_or("Não foi possível identificar este computador.")?;
    let nif: String = {
        let g = bloquear(&estado)?;
        exigir(&g, true)?
            .query_row("SELECT upper(trim(nif)) FROM empresa WHERE id = 1", [], |r| r.get(0))
            .map_err(|e| e.to_string())?
    };
    let corpo = json!({ "p_nif": nif, "p_id": id, "p_codigo": codigo.trim().to_uppercase() }).to_string();
    std::thread::spawn(move || -> Result<(), String> {
        let r = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(15))
            .build()
            .map_err(|e| e.to_string())?
            .post(format!("{URL}/rest/v1/rpc/substituir_computador"))
            .header("apikey", CHAVE)
            .header("Content-Type", "application/json")
            .body(corpo)
            .send()
            .map_err(|e| format!("Sem ligação ao servidor: {e}"))?;
        if !r.status().is_success() {
            let v: Value = serde_json::from_str(&r.text().unwrap_or_default()).unwrap_or(Value::Null);
            return Err(v["message"].as_str().unwrap_or("Não foi possível substituir o computador.").to_string());
        }
        Ok(())
    })
    .join()
    .map_err(|_| "Erro interno.".to_string())??;
    activar_codigo(estado, codigo)
}

/// Verifica ao abrir e depois de hora a hora (de 10 em 10 minutos se o código for recusado).
pub fn iniciar_verificacao(app: tauri::AppHandle) {
    use tauri::Manager;
    let Some(id) = app.path().app_data_dir().ok().and_then(|d| identificador(&d)) else { return };
    let _ = COMPUTADOR.set(id.clone());
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(5));
        let recusado = matches!(verificar(&app.state::<Guarda>(), &id).as_deref(), Ok("codigo" | "limite"));
        let _ = sincronizar_conta(&app.state::<Guarda>(), &id);
        std::thread::sleep(std::time::Duration::from_secs(if recusado { 595 } else { 3595 }));
    });
}

/// Na primeira emissão a série fica deste computador; outro computador tem de usar outra.
/// Sem identificador (testes) ou em experiência não há restrição.
pub fn serie_deste_computador(c: &Connection, serie: i64) -> Result<(), String> {
    // Conta suspensa pelo produtor: não se emite, mas consulta, impressão e SAF-T continuam.
    if !URL.is_empty() && !crate::modo::experiencia() && matches!(suspensao(c)?, Some((_, true))) {
        return Err("A emissão está suspensa para esta empresa. Contacte o produtor do DH s.fact.".into());
    }
    match COMPUTADOR.get() {
        Some(id) if !crate::modo::experiencia() => reservar_serie(c, serie, id),
        _ => Ok(()),
    }
}

/// Data a partir da qual a emissão fica suspensa, e se essa data já chegou.
fn suspensao(c: &Connection) -> Result<Option<(String, bool)>, String> {
    use rusqlite::OptionalExtension;
    c.query_row(
        "SELECT valor, valor <= date('now', '+1 hour') FROM configuracao WHERE chave = 'suspensa_desde'",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn estado_suspensao(estado: State<'_, Guarda>) -> Result<Option<(String, bool)>, String> {
    let g = bloquear(&estado)?;
    suspensao(exigir(&g, false)?)
}

/// Regista a empresa e os contactos no servidor e guarda a data de suspensão, se houver.
/// Sem resposta, vale o que já está guardado.
fn sincronizar_conta(estado: &Guarda, id: &str) -> Result<(), String> {
    if URL.is_empty() || crate::modo::experiencia() {
        return Ok(());
    }
    let corpo = {
        let g = bloquear(estado)?;
        let c = g.conn.as_ref().ok_or("Base de dados indisponível.")?;
        c.query_row("SELECT upper(trim(nif)), nome, email, telefone, morada FROM empresa WHERE id = 1", [], |r| {
            let nif: String = r.get(0)?;
            let nome: String = r.get(1)?;
            let email: Option<String> = r.get(2)?;
            let telefone: Option<String> = r.get(3)?;
            let morada: String = r.get(4)?;
            Ok(json!({ "p_nif": nif, "p_id": id, "p_nome": nome, "p_email": email,
                "p_telefone": telefone, "p_morada": morada, "p_versao": env!("CARGO_PKG_VERSION") }))
        })
        .map_err(|e| e.to_string())?
        .to_string()
    };
    let r = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?
        .post(format!("{URL}/rest/v1/rpc/registar_conta"))
        .header("apikey", CHAVE)
        .header("Content-Type", "application/json")
        .body(corpo)
        .send()
        .map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err("Não foi possível registar a conta.".into());
    }
    let v: Value = serde_json::from_str(&r.text().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let g = bloquear(estado)?;
    let c = g.conn.as_ref().ok_or("Base de dados indisponível.")?;
    match v.as_str() {
        Some(data) => gravar(c, "suspensa_desde", data),
        None => c.execute("DELETE FROM configuracao WHERE chave = 'suspensa_desde'", []).map(|_| ()).map_err(|e| e.to_string()),
    }
}

fn reservar_serie(c: &Connection, serie: i64, id: &str) -> Result<(), String> {
    c.execute(
        "INSERT OR IGNORE INTO serie_pc (serie_id, computador) SELECT id, ?2 FROM serie WHERE id = ?1",
        params![serie, id],
    )
    .map_err(|e| e.to_string())?;
    let outro: bool = c
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM serie_pc WHERE serie_id = ?1 AND computador <> ?2)",
            params![serie, id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if outro {
        return Err("Esta série pertence a outro computador ou veio de uma cópia restaurada. Registe uma série nova para este computador.".into());
    }
    Ok(())
}

/// Depois de um restauro a numeração pode ter voltado atrás: nenhuma série existente volta a emitir.
pub fn bloquear_series(c: &Connection) -> Result<(), String> {
    c.execute("INSERT OR REPLACE INTO serie_pc (serie_id, computador) SELECT id, 'restaurada' FROM serie", [])
        .and_then(|_| c.execute("UPDATE serie SET activa = 0", []))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod testes_series {
    use super::*;

    #[test]
    fn serie_fica_presa_e_restauro_bloqueia() {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::migrar(&mut c).unwrap();
        c.execute_batch(
            "PRAGMA foreign_keys = OFF;
             INSERT INTO serie (id, estabelecimento_id, tipo_documento, codigo, ano) VALUES (1, 1, 'FT', 'A', 2026);",
        )
        .unwrap();
        reservar_serie(&c, 1, "pc-um").unwrap();
        reservar_serie(&c, 1, "pc-um").unwrap();
        assert!(reservar_serie(&c, 1, "pc-dois").is_err());
        bloquear_series(&c).unwrap();
        assert!(reservar_serie(&c, 1, "pc-um").is_err());
    }
}

fn token_valido(token: &str, publica: &str, nif: &str, id: &str, hoje: &str) -> bool {
    use base64::Engine;
    use rsa::pkcs8::DecodePublicKey;
    let Some(chave) = base64::engine::general_purpose::STANDARD
        .decode(publica)
        .ok()
        .and_then(|der| rsa::RsaPublicKey::from_public_key_der(&der).ok())
    else {
        return false;
    };
    let Ok(dados) = crate::assinatura::verificar_jws(token, &chave) else { return false };
    dados["nif"].as_str() == Some(nif) && dados["id"].as_str() == Some(id) && dados["ate"].as_str().is_some_and(|ate| ate >= hoje)
}

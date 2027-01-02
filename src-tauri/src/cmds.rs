//! Comandos chamados pela interface. Toda a validação é feita aqui, em Rust:
//! a interface (JavaScript) nunca é a única barreira.

use crate::agt;
use crate::emissao;
use crate::marca;
use crate::assinatura;
use crate::copias::{self, EstadoCopia, InfoCopia};
use crate::db::{self, Estado, Guarda, Sessao};
use crate::contratos::{self, AFacturar, ContratoDet, ContratoIn, ContratoResumo};
use crate::documentos::{self, DocumentoDet, DocumentoResumo, LinhaIn};
use crate::impressao::{self, Folha};
use crate::recibos::{self, EmAberto, ItemIn, ReciboDet, ReciboResumo};
use crate::relatorios;
use crate::saft;
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use rusqlite::{params, Connection, OptionalExtension};
use rsa::RsaPublicKey;
use serde_json::Value;
use serde::{Deserialize, Serialize};
use std::sync::MutexGuard;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

// ---------------------------------------------------------------- utilitários

fn es(e: rusqlite::Error) -> String {
    e.to_string()
}

fn erro_ou(e: rusqlite::Error, msg: &str) -> String {
    match e {
        rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::ConstraintViolation => msg.to_string(),
        outro => outro.to_string(),
    }
}

pub(crate) fn bloquear<'a>(g: &'a Guarda) -> Result<MutexGuard<'a, Estado>, String> {
    g.lock().map_err(|_| "Erro interno (estado bloqueado). Reinicie o programa.".to_string())
}

const FECHADO: &str = "O sistema está fechado. Só o administrador o pode abrir.";

/// Exige base de dados aberta e sessão iniciada (e papel de administrador, se pedido).
pub(crate) fn exigir(e: &Estado, admin: bool) -> Result<&Connection, String> {
    let conn = e
        .conn
        .as_ref()
        .ok_or_else(|| e.erro.clone().unwrap_or_else(|| "Base de dados indisponível.".into()))?;
    let s = e.sessao.as_ref().ok_or("Sessão não iniciada.")?;
    if admin && s.papel != "admin" {
        return Err("Só o administrador pode fazer esta operação.".into());
    }
    if s.papel != "admin" && !crate::sistema::aberto(conn)? {
        return Err(FECHADO.into());
    }
    Ok(conn)
}

fn texto(v: &str, campo: &str, max: usize) -> Result<String, String> {
    let t = v.trim();
    if t.is_empty() {
        return Err(format!("{campo}: campo obrigatório."));
    }
    if t.chars().count() > max {
        return Err(format!("{campo}: máximo de {max} caracteres."));
    }
    Ok(t.to_string())
}

fn opcional(v: Option<String>, campo: &str, max: usize) -> Result<Option<String>, String> {
    match v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(t) if t.chars().count() > max => Err(format!("{campo}: máximo de {max} caracteres.")),
        Some(t) => Ok(Some(t)),
    }
}

/// Regra PROVISÓRIA: 9 a 14 letras ou algarismos. A regra oficial virá da especificação da AGT.
fn nif(v: &str) -> Result<String, String> {
    let t = v.trim().to_uppercase();
    let n = t.chars().count();
    if !(9..=14).contains(&n) || !t.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("NIF: use entre 9 e 14 letras ou algarismos, sem espaços.".into());
    }
    Ok(t)
}

fn email(v: Option<String>) -> Result<Option<String>, String> {
    let e = opcional(v, "Email", 120)?;
    if let Some(x) = &e {
        if !x.contains('@') || x.contains(' ') {
            return Err("Email inválido.".into());
        }
    }
    Ok(e)
}

fn hash_senha(senha: &str) -> Result<String, String> {
    let sal = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(senha.as_bytes(), &sal)
        .map(|h| h.to_string())
        .map_err(|e| format!("Erro ao proteger a senha: {e}"))
}

fn verificar_senha(senha: &str, hash: &str) -> bool {
    match PasswordHash::new(hash) {
        Ok(p) => Argon2::default().verify_password(senha.as_bytes(), &p).is_ok(),
        Err(_) => false,
    }
}

fn nome_utilizador(v: &str) -> Result<String, String> {
    let t = v.trim().to_lowercase();
    let n = t.chars().count();
    if !(3..=30).contains(&n) || !t.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-') {
        return Err("Utilizador: 3 a 30 caracteres (letras, algarismos, ponto, hífen ou _).".into());
    }
    Ok(t)
}

// ---------------------------------------------------------------- estado e sessão

#[tauri::command]
pub fn versao() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

#[derive(Serialize)]
pub struct EstadoApp {
    pub versao: String,
    pub bd_ok: bool,
    pub erro: Option<String>,
    pub cifra: Option<String>,
    pub configurada: bool,
    pub sessao: Option<Sessao>,
}

#[tauri::command]
pub fn estado_app(estado: State<'_, Guarda>) -> Result<EstadoApp, String> {
    let e = bloquear(&estado)?;
    let configurada = match &e.conn {
        Some(c) => c
            .query_row("SELECT count(*) FROM utilizador", [], |r| r.get::<_, i64>(0))
            .map_err(es)?
            > 0,
        None => false,
    };
    Ok(EstadoApp {
        versao: env!("CARGO_PKG_VERSION").to_string(),
        bd_ok: e.conn.is_some(),
        erro: e.erro.clone(),
        cifra: e.cifra.clone(),
        configurada,
        sessao: e.sessao.clone(),
    })
}

#[derive(Deserialize)]
pub struct ConfigInicial {
    pub empresa_nome: String,
    pub empresa_nif: String,
    pub empresa_morada: String,
    pub empresa_telefone: Option<String>,
    pub empresa_email: Option<String>,
    pub sede_nome: String,
    pub sede_morada: String,
    pub admin_nome: String,
    pub admin_utilizador: String,
    pub admin_senha: String,
}

#[tauri::command]
pub fn configurar_inicial(estado: State<'_, Guarda>, dados: ConfigInicial) -> Result<Sessao, String> {
    let e_nome = texto(&dados.empresa_nome, "Nome da empresa", 120)?;
    let e_nif = nif(&dados.empresa_nif)?;
    let e_morada = texto(&dados.empresa_morada, "Morada da empresa", 200)?;
    let e_tel = opcional(dados.empresa_telefone, "Telefone", 30)?;
    let e_mail = email(dados.empresa_email)?;
    let s_nome = texto(&dados.sede_nome, "Nome do estabelecimento", 80)?;
    let s_morada = texto(&dados.sede_morada, "Morada do estabelecimento", 200)?;
    let a_nome = texto(&dados.admin_nome, "Nome do administrador", 80)?;
    let a_user = nome_utilizador(&dados.admin_utilizador)?;
    if dados.admin_senha.chars().count() < 10 {
        return Err("A senha deve ter pelo menos 10 caracteres.".into());
    }
    let hash = hash_senha(&dados.admin_senha)?;

    let mut g = bloquear(&estado)?;
    let sessao = {
        let conn = g
            .conn
            .as_ref()
            .ok_or_else(|| g.erro.clone().unwrap_or_else(|| "Base de dados indisponível.".into()))?;
        let n: i64 = conn
            .query_row("SELECT count(*) FROM utilizador", [], |r| r.get(0))
            .map_err(es)?;
        if n > 0 {
            return Err("O DH s.fact já está configurado.".into());
        }
        let tx = conn.unchecked_transaction().map_err(es)?;
        tx.execute(
            "INSERT INTO empresa (id, nome, nif, morada, telefone, email) VALUES (1, ?1, ?2, ?3, ?4, ?5)",
            params![e_nome, e_nif, e_morada, e_tel, e_mail],
        )
        .map_err(es)?;
        tx.execute(
            "INSERT INTO estabelecimento (nome, morada) VALUES (?1, ?2)",
            params![s_nome, s_morada],
        )
        .map_err(es)?;
        tx.execute(
            "INSERT INTO utilizador (nome, utilizador, senha_hash, papel) VALUES (?1, ?2, ?3, 'admin')",
            params![a_nome, a_user, hash],
        )
        .map_err(es)?;
        let id = tx.last_insert_rowid();
        tx.commit().map_err(es)?;
        Sessao { id, nome: a_nome.clone(), utilizador: a_user.clone(), papel: "admin".into() }
    };
    if let Some(c) = g.conn.as_ref() {
        quem_esta(c, &sessao.utilizador)?;
    }
    g.sessao = Some(sessao.clone());
    // Só na experiência: no modo real a chave é a do cliente e as séries pedem-se à AGT.
    if let Some(conn) = g.conn.as_ref().filter(|_| crate::modo::experiencia()) {
        let _ = emissao::garantir(conn, Some(sessao.id));
    }
    Ok(sessao)
}

/// Os gatilhos da auditoria lêem daqui quem está a trabalhar.
fn quem_esta(c: &Connection, utilizador: &str) -> Result<(), String> {
    c.execute(
        "INSERT INTO configuracao (chave, valor) VALUES ('sessao_utilizador', ?1)
         ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor",
        params![utilizador],
    )
    .map(|_| ())
    .map_err(es)
}

#[derive(Serialize)]
pub struct Registo {
    momento: String,
    utilizador: String,
    accao: String,
    detalhe: String,
}

#[tauri::command]
pub fn listar_auditoria(estado: State<'_, Guarda>) -> Result<Vec<Registo>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    let mut q = conn
        .prepare("SELECT momento, utilizador, accao, detalhe FROM auditoria ORDER BY id DESC LIMIT 200")
        .map_err(es)?;
    let v = q
        .query_map([], |r| Ok(Registo { momento: r.get(0)?, utilizador: r.get(1)?, accao: r.get(2)?, detalhe: r.get(3)? }))
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    Ok(v)
}

// O bloqueio fica na base de dados: fechar e abrir o programa não o apaga.
const MAX_FALHAS: i64 = 5;
const BLOQUEIO_SEG: i64 = 60;
const BLOQUEIO_MAX_SEG: i64 = 900;

fn chave_login(tipo: &str, u: &str) -> String {
    format!("login_{tipo}:{}", u.chars().take(40).collect::<String>())
}

fn ler_numero(c: &Connection, chave: &str) -> Result<i64, String> {
    c.query_row(
        "SELECT COALESCE((SELECT CAST(valor AS INTEGER) FROM configuracao WHERE chave = ?1), 0)",
        params![chave],
        |r| r.get(0),
    )
    .map_err(es)
}

fn guardar_numero(c: &Connection, chave: &str, valor: i64) -> Result<(), String> {
    // Apagar e inserir: o registo de auditoria dispara na inserção do bloqueio.
    c.execute("DELETE FROM configuracao WHERE chave = ?1", params![chave]).map_err(es)?;
    c.execute("INSERT INTO configuracao (chave, valor) VALUES (?1, ?2)", params![chave, valor.to_string()])
        .map(|_| ())
        .map_err(es)
}

/// Segundos que faltam para este utilizador poder voltar a tentar.
fn bloqueio_restante(c: &Connection, u: &str) -> Result<Option<i64>, String> {
    let ate = ler_numero(c, &chave_login("ate", u))?;
    let agora: i64 = c.query_row("SELECT CAST(strftime('%s', 'now') AS INTEGER)", [], |r| r.get(0)).map_err(es)?;
    // Se o relógio do computador for atrasado, o bloqueio não passa do máximo.
    Ok((ate > agora).then(|| (ate - agora).min(BLOQUEIO_MAX_SEG)))
}

/// À quinta falha bloqueia só este utilizador; cada bloqueio seguinte dura o dobro, até 15 minutos.
fn registar_falha(c: &Connection, u: &str) -> Result<(), String> {
    let falhas = ler_numero(c, &chave_login("falhas", u))? + 1;
    if falhas < MAX_FALHAS {
        return guardar_numero(c, &chave_login("falhas", u), falhas);
    }
    let nivel = ler_numero(c, &chave_login("nivel", u))?;
    let espera = (BLOQUEIO_SEG << nivel.clamp(0, 4)).min(BLOQUEIO_MAX_SEG);
    let agora: i64 = c.query_row("SELECT CAST(strftime('%s', 'now') AS INTEGER)", [], |r| r.get(0)).map_err(es)?;
    c.execute("DELETE FROM configuracao WHERE chave = ?1", params![chave_login("falhas", u)]).map_err(es)?;
    guardar_numero(c, &chave_login("nivel", u), nivel + 1)?;
    guardar_numero(c, &chave_login("ate", u), agora + espera)
}

fn limpar_falhas(c: &Connection, u: &str) -> Result<(), String> {
    c.execute(
        "DELETE FROM configuracao WHERE chave IN (?1, ?2, ?3)",
        params![chave_login("falhas", u), chave_login("ate", u), chave_login("nivel", u)],
    )
    .map(|_| ())
    .map_err(es)
}

#[cfg(test)]
mod testes_bloqueio {
    use super::*;

    #[test]
    fn bloqueia_so_o_utilizador_e_a_espera_cresce() {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::migrar(&mut c).unwrap();
        for _ in 0..4 {
            registar_falha(&c, "ana").unwrap();
        }
        assert!(bloqueio_restante(&c, "ana").unwrap().is_none());
        registar_falha(&c, "ana").unwrap();
        assert!(bloqueio_restante(&c, "ana").unwrap().unwrap() <= 60);
        assert!(bloqueio_restante(&c, "rui").unwrap().is_none());
        for _ in 0..5 {
            registar_falha(&c, "ana").unwrap();
        }
        assert!(bloqueio_restante(&c, "ana").unwrap().unwrap() > 60);
        limpar_falhas(&c, "ana").unwrap();
        assert!(bloqueio_restante(&c, "ana").unwrap().is_none());
    }
}

/// Aviso quando o relógio do computador não bate com a última emissão.
fn relogio_suspeito(c: &Connection) -> Result<Option<String>, String> {
    let dias: Option<f64> = c
        .query_row(
            "SELECT julianday('now') - julianday(MAX(data_registo))
             FROM (SELECT data_registo FROM documento UNION ALL SELECT data_registo FROM recibo)",
            [],
            |r| r.get(0),
        )
        .map_err(es)?;
    Ok(match dias {
        Some(d) if d < -0.04 => Some("ATENÇÃO: o relógio do computador está atrasado em relação à última emissão. Acerte a data e a hora antes de emitir.".into()),
        Some(d) if d > 7.0 => Some(format!("ATENÇÃO: passaram {} dias desde a última emissão. Confirme que a data do computador está certa.", d as i64)),
        _ => None,
    })
}

#[tauri::command]
pub fn aviso_relogio(estado: State<'_, Guarda>) -> Result<Option<String>, String> {
    let g = bloquear(&estado)?;
    relogio_suspeito(exigir(&g, false)?)
}

#[tauri::command]
pub fn entrar(estado: State<'_, Guarda>, utilizador: String, senha: String) -> Result<Sessao, String> {
    let mut g = bloquear(&estado)?;
    let u = utilizador.trim().to_lowercase();
    if let Some(c) = g.conn.as_ref() {
        if let Some(seg) = bloqueio_restante(c, &u)? {
            return Err(format!("Demasiadas tentativas. Aguarde {seg} segundos."));
        }
    }
    let linha: Option<(i64, String, String, String)> = {
        let conn = g
            .conn
            .as_ref()
            .ok_or_else(|| g.erro.clone().unwrap_or_else(|| "Base de dados indisponível.".into()))?;
        conn.query_row(
            "SELECT id, nome, senha_hash, papel FROM utilizador WHERE utilizador = ?1 AND activo = 1",
            params![u],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(es)?
    };
    let (id, nome, papel) = match linha {
        Some((id, nome, hash, papel)) if verificar_senha(&senha, &hash) => (id, nome, papel),
        _ => {
            if let Some(c) = g.conn.as_ref() {
                registar_falha(c, &u)?;
            }
            return Err("Utilizador ou senha incorrectos.".into());
        }
    };
    if let Some(c) = g.conn.as_ref() {
        limpar_falhas(c, &u)?;
    }
    if papel != "admin" {
        let conn = g.conn.as_ref().ok_or("Base de dados indisponível.")?;
        if !crate::sistema::aberto(conn)? {
            return Err(FECHADO.into());
        }
    }
    let sessao = Sessao { id, nome, utilizador: u, papel };
    if let Some(c) = g.conn.as_ref() {
        quem_esta(c, &sessao.utilizador)?;
    }
    g.sessao = Some(sessao.clone());
    // Só na experiência: cria a chave local e as séries que faltam (primeira vez ou viragem do ano).
    if let Some(conn) = g.conn.as_ref().filter(|_| crate::modo::experiencia()) {
        let _ = emissao::garantir(conn, Some(id));
    }
    Ok(sessao)
}

#[tauri::command]
pub fn sair(estado: State<'_, Guarda>) -> Result<(), String> {
    let mut g = bloquear(&estado)?;
    g.sessao = None;
    if let Some(c) = g.conn.as_ref() {
        quem_esta(c, "")?;
    }
    Ok(())
}

// ---------------------------------------------------------------- utilizadores (só o administrador)

#[derive(Serialize)]
pub struct Utilizador {
    id: i64,
    nome: String,
    utilizador: String,
    papel: String,
    activo: bool,
}

fn senha_nova(senha: &str) -> Result<String, String> {
    if senha.chars().count() < 8 {
        return Err("A senha precisa de pelo menos 8 caracteres.".into());
    }
    hash_senha(senha)
}

#[tauri::command]
pub fn listar_utilizadores(estado: State<'_, Guarda>) -> Result<Vec<Utilizador>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    let mut q = conn
        .prepare("SELECT id, nome, utilizador, papel, activo FROM utilizador ORDER BY nome")
        .map_err(es)?;
    let linhas = q
        .query_map([], |r| {
            Ok(Utilizador { id: r.get(0)?, nome: r.get(1)?, utilizador: r.get(2)?, papel: r.get(3)?, activo: r.get(4)? })
        })
        .map_err(es)?;
    linhas.collect::<Result<_, _>>().map_err(es)
}

#[tauri::command]
pub fn criar_utilizador(estado: State<'_, Guarda>, nome: String, utilizador: String, senha: String, papel: String) -> Result<(), String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    let nome = texto(&nome, "Nome", 80)?;
    let u = texto(&utilizador, "Utilizador", 40)?.to_lowercase();
    if papel != "admin" && papel != "operador" {
        return Err("Perfil inválido.".into());
    }
    crate::licenca::cabe_utilizador(conn)?;
    let hash = senha_nova(&senha)?;
    conn.execute(
        "INSERT INTO utilizador (nome, utilizador, senha_hash, papel) VALUES (?1, ?2, ?3, ?4)",
        params![nome, u, hash, papel],
    )
    .map_err(|e| erro_ou(e, "Já existe um utilizador com esse nome de acesso."))?;
    Ok(())
}

/// Activa ou desactiva. Quem faz a operação não se desactiva, por isso fica sempre um administrador.
#[tauri::command]
pub fn alterar_estado_utilizador(estado: State<'_, Guarda>, id: i64, activo: bool) -> Result<(), String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    if !activo && g.sessao.as_ref().map(|s| s.id) == Some(id) {
        return Err("Não pode desactivar o seu próprio utilizador.".into());
    }
    if activo {
        crate::licenca::cabe_utilizador(conn)?;
    }
    conn.execute("UPDATE utilizador SET activo = ?1 WHERE id = ?2", params![activo, id]).map_err(es)?;
    Ok(())
}

#[tauri::command]
pub fn redefinir_senha(estado: State<'_, Guarda>, id: i64, senha: String) -> Result<(), String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    let hash = senha_nova(&senha)?;
    conn.execute("UPDATE utilizador SET senha_hash = ?1 WHERE id = ?2", params![hash, id]).map_err(es)?;
    Ok(())
}

// ---------------------------------------------------------------- fornecedores (só o administrador)

#[derive(Serialize)]
pub struct Fornecedor {
    id: i64,
    nome: String,
    nif: String,
    morada: String,
    telefone: String,
    activo: bool,
}

#[tauri::command]
pub fn listar_fornecedores(estado: State<'_, Guarda>) -> Result<Vec<Fornecedor>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    let mut q = conn
        .prepare("SELECT id, nome, nif, morada, telefone, activo FROM fornecedor ORDER BY nome")
        .map_err(es)?;
    let linhas = q
        .query_map([], |r| {
            Ok(Fornecedor { id: r.get(0)?, nome: r.get(1)?, nif: r.get(2)?, morada: r.get(3)?, telefone: r.get(4)?, activo: r.get(5)? })
        })
        .map_err(es)?;
    linhas.collect::<Result<_, _>>().map_err(es)
}

/// Sem `id` cria; com `id` altera.
#[tauri::command]
pub fn guardar_fornecedor(estado: State<'_, Guarda>, id: Option<i64>, nome: String, nif: String, morada: String, telefone: String) -> Result<(), String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    let nome = texto(&nome, "Nome", 200)?;
    let nif = texto(&nif, "NIF", 30)?;
    let (morada, telefone) = (morada.trim().to_string(), telefone.trim().to_string());
    let r = match id {
        None => conn.execute(
            "INSERT INTO fornecedor (nome, nif, morada, telefone) VALUES (?1, ?2, ?3, ?4)",
            params![nome, nif, morada, telefone],
        ),
        Some(id) => conn.execute(
            "UPDATE fornecedor SET nome = ?1, nif = ?2, morada = ?3, telefone = ?4 WHERE id = ?5",
            params![nome, nif, morada, telefone, id],
        ),
    };
    r.map_err(|e| erro_ou(e, "Já existe um fornecedor com esse NIF."))?;
    Ok(())
}

#[derive(Serialize)]
pub struct Compra {
    id: i64,
    data: String,
    fornecedor: String,
    artigo: String,
    factura: String,
    quantidade_milesimos: i64,
    custo_unit_cent: i64,
}

#[tauri::command]
pub fn listar_compras(estado: State<'_, Guarda>) -> Result<Vec<Compra>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    let mut q = conn
        .prepare(
            "SELECT c.data, f.nome, a.descricao, c.factura, c.quantidade_milesimos, c.custo_unit_cent, c.id
             FROM compra c JOIN fornecedor f ON f.id = c.fornecedor_id JOIN artigo a ON a.id = c.artigo_id
             ORDER BY c.id DESC LIMIT 200",
        )
        .map_err(es)?;
    let linhas = q
        .query_map([], |r| {
            Ok(Compra { data: r.get(0)?, fornecedor: r.get(1)?, artigo: r.get(2)?, factura: r.get(3)?, quantidade_milesimos: r.get(4)?, custo_unit_cent: r.get(5)?, id: r.get(6)? })
        })
        .map_err(es)?;
    linhas.collect::<Result<_, _>>().map_err(es)
}

#[derive(Deserialize)]
pub struct CompraIn {
    fornecedor_id: i64,
    artigo_id: i64,
    factura: String,
    quantidade_milesimos: i64,
    custo_unit_cent: i64,
}

#[tauri::command]
pub fn registar_compra(estado: State<'_, Guarda>, dados: CompraIn) -> Result<(), String> {
    if !(1..=1_000_000_000_000i64).contains(&dados.quantidade_milesimos) {
        return Err("Quantidade inválida.".into());
    }
    if !(0..=1_000_000_000_000i64).contains(&dados.custo_unit_cent) {
        return Err("Custo inválido.".into());
    }
    let factura: String = dados.factura.trim().chars().take(60).collect();
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    let n = conn
        .execute(
            "INSERT INTO compra (fornecedor_id, artigo_id, factura, quantidade_milesimos, custo_unit_cent)
             SELECT f.id, a.id, ?3, ?4, ?5 FROM fornecedor f, artigo a
             WHERE f.id = ?1 AND f.activo = 1 AND a.id = ?2 AND a.activo = 1 AND a.tipo = 'produto'",
            params![dados.fornecedor_id, dados.artigo_id, factura, dados.quantidade_milesimos, dados.custo_unit_cent],
        )
        .map_err(es)?;
    if n == 0 {
        return Err("Escolha um fornecedor e um produto activos.".into());
    }
    Ok(())
}

#[tauri::command]
pub fn anular_compra(estado: State<'_, Guarda>, id: i64) -> Result<(), String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    conn.execute("DELETE FROM compra WHERE id = ?1", params![id]).map_err(es)?;
    Ok(())
}

#[tauri::command]
pub fn alterar_estado_fornecedor(estado: State<'_, Guarda>, id: i64, activo: bool) -> Result<(), String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    conn.execute("UPDATE fornecedor SET activo = ?1 WHERE id = ?2", params![activo, id]).map_err(es)?;
    Ok(())
}

// ---------------------------------------------------------------- empresa, estabelecimentos, séries

#[derive(Serialize, Deserialize)]
pub struct Empresa {
    pub nome: String,
    pub nif: String,
    pub morada: String,
    pub telefone: Option<String>,
    pub email: Option<String>,
}

#[tauri::command]
pub fn obter_empresa(estado: State<'_, Guarda>) -> Result<Empresa, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    conn.query_row(
        "SELECT nome, nif, morada, telefone, email FROM empresa WHERE id = 1",
        [],
        |r| Ok(Empresa { nome: r.get(0)?, nif: r.get(1)?, morada: r.get(2)?, telefone: r.get(3)?, email: r.get(4)? }),
    )
    .map_err(es)
}

#[tauri::command]
pub fn guardar_empresa(estado: State<'_, Guarda>, dados: Empresa) -> Result<Empresa, String> {
    let nome = texto(&dados.nome, "Nome da empresa", 120)?;
    let n = nif(&dados.nif)?;
    let morada = texto(&dados.morada, "Morada", 200)?;
    let tel = opcional(dados.telefone, "Telefone", 30)?;
    let mail = email(dados.email)?;
    {
        let g = bloquear(&estado)?;
        let conn = exigir(&g, true)?;
        conn.execute(
            "UPDATE empresa SET nome = ?1, nif = ?2, morada = ?3, telefone = ?4, email = ?5 WHERE id = 1",
            params![nome, n, morada, tel, mail],
        )
        .map_err(es)?;
    }
    obter_empresa(estado)
}

#[derive(Serialize)]
pub struct Estabelecimento {
    pub id: i64,
    pub nome: String,
    pub morada: String,
    pub activo: bool,
}

#[tauri::command]
pub fn listar_estabelecimentos(estado: State<'_, Guarda>) -> Result<Vec<Estabelecimento>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    let mut st = conn
        .prepare("SELECT id, nome, morada, activo FROM estabelecimento ORDER BY id")
        .map_err(es)?;
    let v = st
        .query_map([], |r| Ok(Estabelecimento { id: r.get(0)?, nome: r.get(1)?, morada: r.get(2)?, activo: r.get(3)? }))
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    Ok(v)
}

#[derive(Deserialize)]
pub struct EstabelecimentoIn {
    pub nome: String,
    pub morada: String,
}

#[tauri::command]
pub fn criar_estabelecimento(estado: State<'_, Guarda>, dados: EstabelecimentoIn) -> Result<(), String> {
    let nome = texto(&dados.nome, "Nome", 80)?;
    let morada = texto(&dados.morada, "Morada", 200)?;
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    conn.execute(
        "INSERT INTO estabelecimento (nome, morada) VALUES (?1, ?2)",
        params![nome, morada],
    )
    .map_err(|e| erro_ou(e, "Já existe um estabelecimento com este nome."))?;
    Ok(())
}

#[derive(Serialize)]
pub struct Serie {
    pub id: i64,
    pub estabelecimento_id: i64,
    pub estabelecimento: String,
    pub tipo_documento: String,
    pub codigo: String,
    pub ano: i64,
    pub activa: bool,
    pub contingencia: bool,
}

#[tauri::command]
pub fn listar_series(estado: State<'_, Guarda>) -> Result<Vec<Serie>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    let mut st = conn
        .prepare(
            "SELECT s.id, s.estabelecimento_id, e.nome, s.tipo_documento, s.codigo, s.ano, s.activa, s.contingencia
             FROM serie s JOIN estabelecimento e ON e.id = s.estabelecimento_id
             ORDER BY s.ano DESC, e.id, s.tipo_documento,
                 s.contingencia <> (SELECT count(*) FROM configuracao WHERE chave = 'contingencia' AND valor = '1'), s.codigo",
        )
        .map_err(es)?;
    let v = st
        .query_map([], |r| {
            Ok(Serie {
                id: r.get(0)?,
                estabelecimento_id: r.get(1)?,
                estabelecimento: r.get(2)?,
                tipo_documento: r.get(3)?,
                codigo: r.get(4)?,
                ano: r.get(5)?,
                activa: r.get(6)?,
                contingencia: r.get(7)?,
            })
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    Ok(v)
}

#[derive(Deserialize)]
pub struct SerieIn {
    pub estabelecimento_id: i64,
    pub tipo_documento: String,
    pub codigo: String,
    pub ano: i64,
    #[serde(default)]
    pub contingencia: bool,
}

/// Regista uma série tal como foi atribuída pela AGT. A numeração só começa no passo 4.
#[tauri::command]
pub fn registar_serie(estado: State<'_, Guarda>, dados: SerieIn) -> Result<(), String> {
    if !crate::modo::experiencia() {
        return Err("No modo real as séries pedem-se à AGT. Para testar com séries próprias, use o modo de experiência.".into());
    }
    let tipo = dados.tipo_documento.trim().to_uppercase();
    if !(2..=3).contains(&tipo.chars().count()) || !tipo.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err("Tipo de documento: 2 ou 3 letras (ex.: FT).".into());
    }
    let codigo = texto(&dados.codigo, "Série", 20)?;
    if !codigo.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) {
        return Err("Série: use apenas letras, algarismos e . _ -".into());
    }
    if !(2025..=2100).contains(&dados.ano) {
        return Err("Ano inválido.".into());
    }
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    conn.execute(
        "INSERT INTO serie (estabelecimento_id, tipo_documento, codigo, ano, contingencia) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![dados.estabelecimento_id, tipo, codigo, dados.ano, dados.contingencia],
    )
    .map_err(|e| erro_ou(e, "Esta série já está registada (ou o estabelecimento não existe)."))?;
    Ok(())
}

// ---------------------------------------------------------------- clientes

#[derive(Serialize)]
pub struct Cliente {
    pub id: i64,
    pub nome: String,
    pub nif: String,
    pub morada: Option<String>,
    pub cidade: Option<String>,
    pub pais: String,
    pub telefone: Option<String>,
    pub email: Option<String>,
    pub activo: bool,
}

const COLS_CLIENTE: &str = "id, nome, nif, morada, cidade, pais, telefone, email, activo";

fn ler_cliente(r: &rusqlite::Row<'_>) -> rusqlite::Result<Cliente> {
    Ok(Cliente {
        id: r.get(0)?,
        nome: r.get(1)?,
        nif: r.get(2)?,
        morada: r.get(3)?,
        cidade: r.get(4)?,
        pais: r.get(5)?,
        telefone: r.get(6)?,
        email: r.get(7)?,
        activo: r.get(8)?,
    })
}

fn obter_cliente(conn: &Connection, id: i64) -> Result<Cliente, String> {
    conn.query_row(&format!("SELECT {COLS_CLIENTE} FROM cliente WHERE id = ?1"), params![id], ler_cliente)
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => "Cliente não encontrado.".to_string(),
            outro => outro.to_string(),
        })
}

#[tauri::command]
pub fn listar_clientes(
    estado: State<'_, Guarda>,
    pesquisa: Option<String>,
    so_activos: bool,
) -> Result<Vec<Cliente>, String> {
    let p = opcional(pesquisa, "Pesquisa", 80)?;
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    let sql = format!(
        "SELECT {COLS_CLIENTE} FROM cliente
         WHERE (?1 IS NULL OR nome LIKE '%' || ?1 || '%' OR nif LIKE '%' || ?1 || '%')
           AND (?2 = 0 OR activo = 1)
         ORDER BY nome COLLATE NOCASE LIMIT 1000"
    );
    let mut st = conn.prepare(&sql).map_err(es)?;
    let v = st
        .query_map(params![p, so_activos as i64], ler_cliente)
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    Ok(v)
}

#[derive(Deserialize)]
pub struct ClienteIn {
    pub id: Option<i64>,
    pub nome: String,
    pub nif: String,
    pub morada: Option<String>,
    pub cidade: Option<String>,
    pub pais: Option<String>,
    pub telefone: Option<String>,
    pub email: Option<String>,
}

/// Em Angola o NIF de uma empresa tem 10 algarismos e começa por 5.
fn nif_de_empresa(nif: &str) -> bool {
    nif.len() == 10 && nif.starts_with('5') && nif.bytes().all(|b| b.is_ascii_digit())
}

/// Clientes já registados sem morada são travados na emissão.
fn exigir_morada(c: &Connection, cliente: i64) -> Result<(), String> {
    let (nif, morada): (String, String) = c
        .query_row("SELECT nif, COALESCE(trim(morada), '') FROM cliente WHERE id = ?1", params![cliente], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .map_err(es)?;
    if nif_de_empresa(&nif) && morada.is_empty() {
        return Err("Este cliente é uma empresa e não tem morada. Complete a ficha do cliente antes de facturar.".into());
    }
    Ok(())
}

#[tauri::command]
pub fn guardar_cliente(estado: State<'_, Guarda>, dados: ClienteIn) -> Result<Cliente, String> {
    let nome = texto(&dados.nome, "Nome", 120)?;
    let n = nif(&dados.nif)?;
    let morada = opcional(dados.morada, "Morada", 200)?;
    let cidade = opcional(dados.cidade, "Cidade", 80)?;
    if nif_de_empresa(&n) && morada.is_none() {
        return Err("A morada é obrigatória para clientes empresariais.".into());
    }
    let pais = match opcional(dados.pais, "País", 2)? {
        None => "AO".to_string(),
        Some(p) => {
            let p = p.to_uppercase();
            if !p.chars().all(|c| c.is_ascii_alphabetic()) || p.chars().count() != 2 {
                return Err("País: use o código de 2 letras (ex.: AO).".into());
            }
            p
        }
    };
    let tel = opcional(dados.telefone, "Telefone", 30)?;
    let mail = email(dados.email)?;

    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    let msg_dup = "Já existe um cliente com este NIF.";
    let id = match dados.id {
        Some(id) => {
            let linhas = conn
                .execute(
                    "UPDATE cliente SET nome = ?1, nif = ?2, morada = ?3, cidade = ?4, pais = ?5,
                         telefone = ?6, email = ?7, actualizado_em = datetime('now') WHERE id = ?8",
                    params![nome, n, morada, cidade, pais, tel, mail, id],
                )
                .map_err(|e| erro_ou(e, msg_dup))?;
            if linhas == 0 {
                return Err("Cliente não encontrado.".into());
            }
            id
        }
        None => {
            conn.execute(
                "INSERT INTO cliente (nome, nif, morada, cidade, pais, telefone, email)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![nome, n, morada, cidade, pais, tel, mail],
            )
            .map_err(|e| erro_ou(e, msg_dup))?;
            conn.last_insert_rowid()
        }
    };
    obter_cliente(conn, id)
}

/// Os clientes não se apagam: desactivam-se (os documentos futuros vão referi-los).
#[tauri::command]
pub fn alterar_estado_cliente(estado: State<'_, Guarda>, id: i64, activo: bool) -> Result<(), String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    let n = conn
        .execute(
            "UPDATE cliente SET activo = ?1, actualizado_em = datetime('now') WHERE id = ?2",
            params![activo as i64, id],
        )
        .map_err(es)?;
    if n == 0 {
        return Err("Cliente não encontrado.".into());
    }
    Ok(())
}

// ---------------------------------------------------------------- artigos (produtos e serviços)

#[derive(Serialize)]
pub struct Artigo {
    pub id: i64,
    pub codigo: String,
    pub descricao: String,
    pub tipo: String,
    pub unidade: String,
    pub preco_centimos: i64,
    pub taxa_iva_bp: i64,
    pub motivo_isencao: Option<String>,
    pub activo: bool,
    pub codigo_iva: String,
    pub codigo_isencao: Option<String>,
    pub tipo_operacao: String,
    pub custo_centimos: i64,
    pub stock_milesimos: i64,
    pub stock_minimo_milesimos: i64,
}

const COLS_ARTIGO: &str = "id, codigo, descricao, tipo, unidade, preco_centimos, taxa_iva_bp, motivo_isencao, activo, codigo_iva, codigo_isencao, tipo_operacao, custo_centimos, stock_milesimos, stock_minimo_milesimos";

/// Tipos de operação aceites pela AGT (operationType) e códigos de taxa (taxCode).
const TIPOS_OPERACAO: [&str; 12] = ["SE", "SS", "STP", "SR", "SIF", "SHS", "ST", "SG", "TB", "AS", "QT", "RD"];
const CODIGOS_IVA: [&str; 5] = ["NOR", "INT", "RED", "ISE", "OUT"];

fn ler_artigo(r: &rusqlite::Row<'_>) -> rusqlite::Result<Artigo> {
    Ok(Artigo {
        id: r.get(0)?,
        codigo: r.get(1)?,
        descricao: r.get(2)?,
        tipo: r.get(3)?,
        unidade: r.get(4)?,
        preco_centimos: r.get(5)?,
        taxa_iva_bp: r.get(6)?,
        motivo_isencao: r.get(7)?,
        activo: r.get(8)?,
        codigo_iva: r.get(9)?,
        codigo_isencao: r.get(10)?,
        tipo_operacao: r.get(11)?,
        custo_centimos: r.get(12)?,
        stock_milesimos: r.get(13)?,
        stock_minimo_milesimos: r.get(14)?,
    })
}

fn obter_artigo(conn: &Connection, id: i64) -> Result<Artigo, String> {
    conn.query_row(&format!("SELECT {COLS_ARTIGO} FROM artigo WHERE id = ?1"), params![id], ler_artigo)
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => "Artigo não encontrado.".to_string(),
            outro => outro.to_string(),
        })
}

#[tauri::command]
pub fn listar_artigos(
    estado: State<'_, Guarda>,
    pesquisa: Option<String>,
    so_activos: bool,
) -> Result<Vec<Artigo>, String> {
    let p = opcional(pesquisa, "Pesquisa", 80)?;
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    let sql = format!(
        "SELECT {COLS_ARTIGO} FROM artigo
         WHERE (?1 IS NULL OR codigo LIKE '%' || ?1 || '%' OR descricao LIKE '%' || ?1 || '%')
           AND (?2 = 0 OR activo = 1)
         ORDER BY descricao COLLATE NOCASE LIMIT 1000"
    );
    let mut st = conn.prepare(&sql).map_err(es)?;
    let mut v = st
        .query_map(params![p, so_activos as i64], ler_artigo)
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    // O custo é só para o administrador.
    if exigir(&g, true).is_err() {
        v.iter_mut().for_each(|a| a.custo_centimos = 0);
    }
    Ok(v)
}

#[derive(Deserialize)]
pub struct ArtigoIn {
    pub id: Option<i64>,
    pub codigo: String,
    pub descricao: String,
    pub tipo: String,
    pub unidade: Option<String>,
    pub preco_centimos: i64,
    pub taxa_iva_bp: i64,
    pub motivo_isencao: Option<String>,
    pub codigo_iva: String,
    pub codigo_isencao: Option<String>,
    pub tipo_operacao: String,
    #[serde(default)]
    pub custo_centimos: i64,
    #[serde(default)]
    pub stock_milesimos: i64,
    #[serde(default)]
    pub stock_minimo_milesimos: i64,
}

#[tauri::command]
pub fn guardar_artigo(estado: State<'_, Guarda>, dados: ArtigoIn) -> Result<Artigo, String> {
    let codigo = texto(&dados.codigo, "Código", 30)?;
    if !codigo.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) {
        return Err("Código: use apenas letras, algarismos e . _ -".into());
    }
    let descricao = texto(&dados.descricao, "Descrição", 200)?;
    if dados.tipo != "servico" && dados.tipo != "produto" {
        return Err("Tipo: escolha serviço ou produto.".into());
    }
    let unidade = opcional(dados.unidade, "Unidade", 10)?.unwrap_or_else(|| "un".to_string());
    if !(0..=1_000_000_000_000).contains(&dados.preco_centimos) {
        return Err("Preço inválido.".into());
    }
    if !(0..=1_000_000_000_000).contains(&dados.custo_centimos) {
        return Err("Custo inválido.".into());
    }
    let limite = 0..=1_000_000_000_000i64;
    if !(-1_000_000_000_000..=1_000_000_000_000i64).contains(&dados.stock_milesimos) || !limite.contains(&dados.stock_minimo_milesimos) {
        return Err("Quantidade em stock inválida.".into());
    }
    // Serviços não têm stock.
    let (stock, minimo) = if dados.tipo == "produto" {
        (dados.stock_milesimos, dados.stock_minimo_milesimos)
    } else {
        (0, 0)
    };
    if !(0..=10_000).contains(&dados.taxa_iva_bp) {
        return Err("Taxa de IVA inválida (0 a 100%).".into());
    }
    let motivo = opcional(dados.motivo_isencao, "Motivo de isenção", 200)?;
    if !CODIGOS_IVA.contains(&dados.codigo_iva.as_str()) {
        return Err("Tipo de taxa inválido.".into());
    }
    if !TIPOS_OPERACAO.contains(&dados.tipo_operacao.as_str()) {
        return Err("Tipo de operação inválido.".into());
    }
    // Isento: código de isenção de 3 caracteres (a tabela oficial está nos anexos da AGT; aqui só se valida o formato).
    let (motivo, isencao) = if dados.taxa_iva_bp == 0 {
        if dados.codigo_iva != "ISE" {
            return Err("Com IVA a 0% o tipo de taxa deve ser Isento.".into());
        }
        let cod = opcional(dados.codigo_isencao, "Código de isenção", 3)?
            .map(|s| s.to_uppercase())
            .filter(|s| s.chars().count() == 3 && s.chars().all(|c| c.is_ascii_alphanumeric()));
        let cod = cod.ok_or("Com IVA a 0% indique o código de isenção (3 caracteres).")?;
        if motivo.is_none() {
            return Err("Com IVA a 0% é obrigatório indicar o motivo de isenção.".into());
        }
        (motivo, Some(cod))
    } else {
        if dados.codigo_iva == "ISE" {
            return Err("O tipo de taxa Isento só se usa com IVA a 0%.".into());
        }
        (None, None)
    };

    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    let msg_dup = "Já existe um artigo com este código.";
    let id = match dados.id {
        Some(id) => {
            let linhas = conn
                .execute(
                    "UPDATE artigo SET codigo = ?1, descricao = ?2, tipo = ?3, unidade = ?4, preco_centimos = ?5,
                         taxa_iva_bp = ?6, motivo_isencao = ?7, codigo_iva = ?8, codigo_isencao = ?9, tipo_operacao = ?10, custo_centimos = ?12,
                         stock_milesimos = ?13, stock_minimo_milesimos = ?14,
                         actualizado_em = datetime('now') WHERE id = ?11",
                    params![codigo, descricao, dados.tipo, unidade, dados.preco_centimos, dados.taxa_iva_bp, motivo,
                            dados.codigo_iva, isencao, dados.tipo_operacao, id, dados.custo_centimos, stock, minimo],
                )
                .map_err(|e| erro_ou(e, msg_dup))?;
            if linhas == 0 {
                return Err("Artigo não encontrado.".into());
            }
            id
        }
        None => {
            conn.execute(
                "INSERT INTO artigo (codigo, descricao, tipo, unidade, preco_centimos, taxa_iva_bp, motivo_isencao,
                                     codigo_iva, codigo_isencao, tipo_operacao, custo_centimos,
                                     stock_milesimos, stock_minimo_milesimos)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![codigo, descricao, dados.tipo, unidade, dados.preco_centimos, dados.taxa_iva_bp, motivo,
                        dados.codigo_iva, isencao, dados.tipo_operacao, dados.custo_centimos, stock, minimo],
            )
            .map_err(|e| erro_ou(e, msg_dup))?;
            conn.last_insert_rowid()
        }
    };
    obter_artigo(conn, id)
}

#[tauri::command]
pub fn alterar_estado_artigo(estado: State<'_, Guarda>, id: i64, activo: bool) -> Result<(), String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    let n = conn
        .execute(
            "UPDATE artigo SET activo = ?1, actualizado_em = datetime('now') WHERE id = ?2",
            params![activo as i64, id],
        )
        .map_err(es)?;
    if n == 0 {
        return Err("Artigo não encontrado.".into());
    }
    Ok(())
}

// ---------------------------------------------------------------- documentos

#[derive(Deserialize)]
pub struct DocumentoIn {
    pub tipo: String,
    pub serie_id: i64,
    pub data_documento: String,
    pub cliente_id: Option<i64>,
    pub linhas: Vec<LinhaIn>,
    /// Número do documento rejeitado pela AGT que este vem corrigir.
    #[serde(default)]
    pub corrige: Option<String>,
    /// Menção «Repasse de Despesas».
    #[serde(default)]
    pub repasse: bool,
    #[serde(default)]
    pub operacao_em: Option<String>,
    #[serde(default)]
    pub operacao_local: Option<String>,
    /// Obrigatória na factura-recibo.
    #[serde(default)]
    pub forma: Option<String>,
    /// Retenção na fonte: "II" ou "IRT", com a taxa em pontos base (650 = 6,5%).
    #[serde(default)]
    pub retencao_tipo: Option<String>,
    #[serde(default)]
    pub retencao_bp: Option<i64>,
}

#[derive(Serialize)]
pub struct Conhecimento {
    data: String,
    recebido_por: String,
    forma: String,
}

#[tauri::command]
pub fn obter_conhecimento(estado: State<'_, Guarda>, id: i64) -> Result<Option<Conhecimento>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    let mut q = conn
        .prepare("SELECT data, recebido_por, forma FROM nc_conhecimento WHERE documento_id = ?1")
        .map_err(es)?;
    let mut linhas = q
        .query_map(params![id], |r| Ok(Conhecimento { data: r.get(0)?, recebido_por: r.get(1)?, forma: r.get(2)? }))
        .map_err(es)?;
    linhas.next().transpose().map_err(es)
}

#[tauri::command]
pub fn registar_conhecimento(estado: State<'_, Guarda>, id: i64, data: String, recebido_por: String, forma: String) -> Result<(), String> {
    let quem = texto(&recebido_por, "Quem recebeu", 120)?;
    let forma = texto(&forma, "Forma", 60)?;
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    // Só notas de crédito, com data entre a da nota e hoje.
    let n = conn
        .execute(
            "INSERT OR IGNORE INTO nc_conhecimento (documento_id, data, recebido_por, forma)
             SELECT id, ?2, ?3, ?4 FROM documento
             WHERE id = ?1 AND tipo = 'NC' AND date(?2) = ?2 AND ?2 >= data_documento AND ?2 <= date('now', '+1 hour')",
            params![id, data, quem, forma],
        )
        .map_err(es)?;
    if n == 0 {
        return Err("Não foi possível registar. A data tem de ficar entre a da nota de crédito e hoje, e só se regista uma vez.".into());
    }
    Ok(())
}

#[tauri::command]
pub fn emitir_documento(estado: State<'_, Guarda>, dados: DocumentoIn) -> Result<DocumentoResumo, String> {
    let g = bloquear(&estado)?;
    emitir_no(&g, dados)
}

fn autenticar(conn: &Connection, u: &str, senha: &str) -> Result<Sessao, String> {
    if let Some(seg) = bloqueio_restante(conn, u)? {
        return Err(format!("Demasiadas tentativas. Aguarde {seg} segundos."));
    }
    let linha: Option<(i64, String, String, String)> = conn
        .query_row(
            "SELECT id, nome, senha_hash, papel FROM utilizador WHERE utilizador = ?1 AND activo = 1",
            params![u],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(es)?;
    match linha {
        Some((id, nome, hash, papel)) if verificar_senha(senha, &hash) => {
            limpar_falhas(conn, u)?;
            Ok(Sessao { id, nome, utilizador: u.to_string(), papel })
        }
        _ => {
            registar_falha(conn, u)?;
            Err("Utilizador ou senha errados.".into())
        }
    }
}

/// Fecho de caixa pedido por um segundo PC, em nome do próprio utilizador.
pub(crate) fn fecho_remoto(estado: &Guarda, p: &Value) -> Result<Value, String> {
    let g = bloquear(estado)?;
    let conn = g.conn.as_ref().ok_or("Base de dados indisponível.")?;
    let u = p["utilizador"].as_str().unwrap_or("").trim().to_lowercase();
    let s = autenticar(conn, &u, p["senha"].as_str().unwrap_or(""))?;
    let contado = p["contado"].as_i64().ok_or("Valor inválido.")?;
    let esperado = crate::caixa::fechar_de(conn, s.id, contado)?;
    Ok(serde_json::json!({ "esperado": esperado, "contado": contado }))
}

/// Devolução total de uma factura-recibo pedida por um segundo PC: nota de crédito, com o gerente.
pub(crate) fn devolucao_remota(estado: &Guarda, p: &Value) -> Result<Value, String> {
    let g = bloquear(estado)?;
    let conn = g.conn.as_ref().ok_or("Base de dados indisponível.")?;
    let campo = |k: &str| p[k].as_str().unwrap_or("").trim().to_string();
    let s = autenticar(conn, &campo("utilizador").to_lowercase(), p["senha"].as_str().unwrap_or(""))?;
    if s.papel != "admin" {
        let gerente = autenticar(conn, &campo("gerente").to_lowercase(), p["gerente_senha"].as_str().unwrap_or(""))
            .map_err(|e| format!("Gerente: {e}"))?;
        if gerente.papel != "admin" {
            return Err("A devolução precisa da autorização de um administrador.".into());
        }
    }
    crate::integridade::exigir_integra()?;
    // O mesmo pedido repetido não devolve duas vezes.
    let chave = format!("dev_{}", campo("pedido"));
    if chave.len() < 20 || chave.len() > 68 {
        return Err("Pedido inválido.".into());
    }
    let feita: Option<String> = conn
        .query_row("SELECT valor FROM configuracao WHERE chave = ?1", params![chave], |r| r.get(0))
        .optional()
        .map_err(es)?;
    if let Some(j) = feita {
        return Ok(com_talao(conn, serde_json::from_str(&j).map_err(es)?));
    }
    let origem: i64 = conn
        .query_row(
            "SELECT id FROM documento WHERE documento_no = ?1 AND tipo = 'FR'",
            params![campo("documento")],
            |r| r.get(0),
        )
        .map_err(|_| "Factura-recibo não encontrada. Escreva o número como está no talão.".to_string())?;
    let serie: i64 = conn
        .query_row(
            "SELECT id FROM serie WHERE tipo_documento = 'NC' AND activa = 1 AND contingencia = 0
             AND ano = CAST(strftime('%Y', 'now', '+1 hour') AS INTEGER) ORDER BY id LIMIT 1",
            [],
            |r| r.get(0),
        )
        .map_err(|_| "O PC principal não tem série de nota de crédito deste ano.".to_string())?;
    // Sem linhas, devolve-se o que resta da factura.
    let mut parte = Vec::new();
    for l in p["linhas"].as_array().map(|v| v.as_slice()).unwrap_or(&[]) {
        let codigo = l["codigo"].as_str().unwrap_or("").trim();
        let numero_linha: i64 = conn
            .query_row(
                "SELECT numero_linha FROM documento_linha WHERE documento_id = ?1 AND lower(codigo) = lower(?2) ORDER BY numero_linha LIMIT 1",
                params![origem, codigo],
                |r| r.get(0),
            )
            .map_err(|_| format!("A factura não tem o artigo {codigo}."))?;
        let quantidade_milesimos = l["quantidade_milesimos"].as_i64().filter(|q| *q > 0).ok_or("Quantidade inválida.")?;
        parte.push(documentos::Devolver { numero_linha, quantidade_milesimos });
    }
    let parte = if parte.is_empty() { None } else { Some(parte.as_slice()) };
    let nc = documentos::creditar(conn, Some(s.id), origem, serie, &campo("motivo"), parte)?;
    let d = documentos::obter_resumo(conn, nc)?;
    let r = serde_json::json!({ "id": nc, "documento_no": d.documento_no, "total_cent": d.total_cent });
    let _ = conn.execute("INSERT OR IGNORE INTO configuracao (chave, valor) VALUES (?1, ?2)", params![chave, r.to_string()]);
    Ok(com_talao(conn, r))
}

/// Venda pedida por um segundo PC: factura-recibo a consumidor final, com o utilizador indicado.
/// O estado fica bloqueado do princípio ao fim, por isso a sessão local não se mistura.
pub(crate) fn venda_remota(estado: &Guarda, p: &Value) -> Result<Value, String> {
    let mut g = bloquear(estado)?;
    let campo = |k: &str| p[k].as_str().unwrap_or("").trim().to_string();
    let (u, senha, id_pedido) = (campo("utilizador").to_lowercase(), p["senha"].as_str().unwrap_or("").to_string(), campo("pedido"));
    if id_pedido.len() < 16 || id_pedido.len() > 64 {
        return Err("Pedido inválido.".into());
    }
    let chave = format!("venda_{id_pedido}");
    let (sessao, dados, novo_cliente) = {
        let conn = g.conn.as_ref().ok_or("Base de dados indisponível.")?;
        // O mesmo pedido repetido (por falha de rede) não emite outra factura.
        let feita: Option<String> = conn
            .query_row("SELECT valor FROM configuracao WHERE chave = ?1", params![chave], |r| r.get(0))
            .optional()
            .map_err(es)?;
        if let Some(j) = feita {
            return Ok(com_talao(conn, serde_json::from_str(&j).map_err(es)?));
        }
        let mut sessao = autenticar(conn, &u, &senha)?;
        let mut novo_cliente: Option<i64> = None;
        let (serie, hoje): (i64, String) = conn
            .query_row(
                "SELECT id, date('now', '+1 hour') FROM serie WHERE tipo_documento = 'FR' AND activa = 1 AND contingencia = 0
                 AND ano = CAST(strftime('%Y', 'now', '+1 hour') AS INTEGER) AND (?1 IS NULL OR id = ?1) ORDER BY id LIMIT 1",
                params![p["serie_id"].as_i64()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| "O PC principal não tem série de factura-recibo deste ano.".to_string())?;
        let desconto = p["desconto_bp"].as_i64().unwrap_or(0);
        if !(0..10_000).contains(&desconto) {
            return Err("O desconto tem de ser de 0% até menos de 100%.".into());
        }
        // Sem ser administrador, o desconto precisa da senha de um: a venda continua em nome do caixa.
        if desconto > 0 && sessao.papel != "admin" {
            let gerente = campo("gerente").to_lowercase();
            if let Some(seg) = bloqueio_restante(conn, &gerente)? {
                return Err(format!("Demasiadas tentativas do gerente. Aguarde {seg} segundos."));
            }
            let hash: Option<String> = conn
                .query_row(
                    "SELECT senha_hash FROM utilizador WHERE utilizador = ?1 AND activo = 1 AND papel = 'admin'",
                    params![gerente],
                    |r| r.get(0),
                )
                .optional()
                .map_err(es)?;
            if !hash.map_or(false, |h| verificar_senha(p["gerente_senha"].as_str().unwrap_or(""), &h)) {
                registar_falha(conn, &gerente)?;
                return Err("Autorização do gerente recusada.".into());
            }
            limpar_falhas(conn, &gerente)?;
            sessao.papel = "admin".into();
        }
        let mut linhas = Vec::new();
        for l in p["linhas"].as_array().ok_or("Venda sem artigos.")? {
            let codigo = l["codigo"].as_str().unwrap_or("");
            let artigo: i64 = conn
                .query_row("SELECT id FROM artigo WHERE codigo = ?1 AND activo = 1", params![codigo], |r| r.get(0))
                .map_err(|_| format!("Artigo não encontrado: {codigo}"))?;
            let q = l["quantidade_milesimos"].as_i64().filter(|q| *q > 0).ok_or("Quantidade inválida.")?;
            linhas.push(serde_json::json!({ "artigo_id": artigo, "quantidade_milesimos": q, "desconto_bp": desconto }));
        }
        if linhas.is_empty() {
            return Err("Venda sem artigos.".into());
        }
        // Sem NIF é consumidor final.
        let nif_dado = campo("cliente_nif");
        let cliente: Option<i64> = if nif_dado.is_empty() {
            None
        } else {
            let n = nif(&nif_dado)?;
            let existe: Option<i64> = conn
                .query_row("SELECT id FROM cliente WHERE nif = ?1", params![n], |r| r.get(0))
                .optional()
                .map_err(es)?;
            match existe {
                Some(id) => Some(id),
                None => {
                    let nome = texto(&campo("cliente_nome"), "Nome do cliente", 120)?;
                    let morada = opcional(Some(campo("cliente_morada")), "Morada", 200)?;
                    if nif_de_empresa(&n) && morada.is_none() {
                        return Err("A morada é obrigatória para clientes empresariais.".into());
                    }
                    conn.execute("INSERT INTO cliente (nome, nif, morada) VALUES (?1, ?2, ?3)", params![nome, n, morada])
                        .map_err(es)?;
                    novo_cliente = Some(conn.last_insert_rowid());
                    novo_cliente
                }
            }
        };
        let dados: DocumentoIn = serde_json::from_value(serde_json::json!({
            "tipo": "FR", "serie_id": serie, "data_documento": hoje, "cliente_id": cliente,
            "linhas": linhas, "forma": campo("forma")
        }))
        .map_err(es)?;
        (sessao, dados, novo_cliente)
    };
    let anterior = std::mem::replace(&mut g.sessao, Some(sessao));
    let emitido = emitir_no(&g, dados);
    g.sessao = anterior;
    if emitido.is_err() {
        if let (Some(id), Some(conn)) = (novo_cliente, g.conn.as_ref()) {
            let _ = conn.execute("DELETE FROM cliente WHERE id = ?1", params![id]);
        }
    }
    let d = emitido?;
    let r = serde_json::json!({ "documento_no": d.documento_no, "total_cent": d.total_cent, "id": d.id });
    if let Some(conn) = g.conn.as_ref() {
        // A factura já existe: uma falha aqui não pode transformar a venda em erro.
        let _ = conn.execute("INSERT OR IGNORE INTO configuracao (chave, valor) VALUES (?1, ?2)", params![chave, r.to_string()]);
        return Ok(com_talao(conn, r));
    }
    Ok(r)
}

/// Junta os dados do talão para o segundo PC imprimir. Se falhar, a venda segue sem talão.
fn com_talao(conn: &Connection, mut r: Value) -> Value {
    let Some(id) = r["id"].as_i64() else { return r };
    let folha = impressao::folha_documento(conn, id, env!("CARGO_PKG_VERSION"))
        .ok()
        .and_then(|f| serde_json::to_value(f).ok());
    if let Some(mut f) = folha {
        // Fica registado como impresso: uma nova impressão no principal sai como 2.ª via.
        f["reimpressao"] = Value::Bool(impressao::registar_impressao(conn, "documento", id).unwrap_or(true));
        r["folha"] = f;
    }
    r
}

fn emitir_no(g: &Estado, dados: DocumentoIn) -> Result<DocumentoResumo, String> {
    let uid = g.sessao.as_ref().map(|s| s.id);
    let conn = exigir(&g, false)?;
    crate::licenca::computador_permitido(conn)?;
    crate::agt::exigir_comunicacao_em_dia(conn)?;
    if let Some(cliente) = dados.cliente_id {
        exigir_morada(conn, cliente)?;
    }
    if dados.linhas.iter().any(|l| l.desconto_bp != 0) && g.sessao.as_ref().map_or(true, |s| s.papel != "admin") {
        return Err("Só o administrador pode dar descontos.".into());
    }
    // Linhas a 0 Kz (ofertas) só com o administrador.
    if g.sessao.as_ref().map_or(true, |s| s.papel != "admin") {
        for l in &dados.linhas {
            let a_zero: bool = conn
                .query_row("SELECT EXISTS (SELECT 1 FROM artigo WHERE id = ?1 AND preco_centimos = 0)", params![l.artigo_id], |r| r.get(0))
                .map_err(es)?;
            if a_zero {
                return Err("Só o administrador pode emitir linhas a 0 Kz.".into());
            }
        }
    }
    // Valida-se antes de emitir: um documento emitido já não se pode desfazer.
    let forma = if dados.tipo == "FR" {
        let f = dados.forma.as_deref().filter(|f| recibos::FORMAS.contains(f));
        Some(f.ok_or("Escolha a forma de pagamento.")?)
    } else {
        None
    };
    if let Some(no) = dados.corrige.as_deref() {
        exigir(&g, true)?;
        let pode: bool = conn
            .query_row(
                "SELECT EXISTS (SELECT 1 FROM envio WHERE documento_no = ?1 AND tipo = 'documento' AND estado = 'rejeitado')
                    AND NOT EXISTS (SELECT 1 FROM correccao WHERE rejeitado_no = ?1)",
                params![no],
                |r| r.get(0),
            )
            .map_err(es)?;
        if !pode {
            return Err("Este documento não está rejeitado ou já foi corrigido.".into());
        }
    }
    let id = documentos::emitir_com_origem(
        conn,
        uid,
        &dados.tipo,
        dados.serie_id,
        dados.data_documento.trim(),
        dados.cliente_id,
        &dados.linhas,
        None,
        documentos::Operacao {
            em: dados.operacao_em.as_deref(),
            local: dados.operacao_local.as_deref(),
            forma,
            corrige: dados.corrige.as_deref(),
            repasse: dados.repasse,
            retencao: dados
                .retencao_tipo
                .as_deref()
                .filter(|t| !t.is_empty())
                .map(|t| (t, dados.retencao_bp.unwrap_or(0))),
        },
    )?;
    documentos::obter_resumo(conn, id)
}

#[tauri::command]
pub fn anular_documento(
    estado: State<'_, Guarda>,
    id: i64,
    serie_id: i64,
    motivo: String,
    linhas: Option<Vec<documentos::Devolver>>,
) -> Result<DocumentoResumo, String> {
    let g = bloquear(&estado)?;
    let uid = g.sessao.as_ref().map(|s| s.id);
    let conn = exigir(&g, true)?;
    crate::integridade::exigir_integra()?;
    let nc = documentos::creditar(conn, uid, id, serie_id, &motivo, linhas.as_deref())?;
    documentos::obter_resumo(conn, nc)
}

#[tauri::command]
pub fn listar_documentos(
    estado: State<'_, Guarda>,
    pesquisa: Option<String>,
    tipo: Option<String>,
) -> Result<Vec<DocumentoResumo>, String> {
    let p = opcional(pesquisa, "Pesquisa", 80)?;
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    documentos::listar(conn, p.as_deref(), tipo.as_deref())
}

#[tauri::command]
pub fn obter_documento(estado: State<'_, Guarda>, id: i64) -> Result<DocumentoDet, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    documentos::obter(conn, id)
}

// ---------------------------------------------------------------- pagamentos e recibos

#[derive(Deserialize)]
pub struct ReciboIn {
    pub serie_id: i64,
    pub data_documento: String,
    pub cliente_id: Option<i64>,
    pub forma_pagamento: String,
    pub referencia_pagamento: Option<String>,
    pub itens: Vec<ItemIn>,
    #[serde(default)]
    pub retido_cent: i64,
    #[serde(default)]
    pub cativo_cent: i64,
}

#[tauri::command]
pub fn listar_em_aberto(estado: State<'_, Guarda>, cliente_id: Option<i64>) -> Result<Vec<EmAberto>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    recibos::listar_em_aberto(conn, cliente_id)
}

#[tauri::command]
pub fn estornar_recibo(estado: State<'_, Guarda>, id: i64, motivo: String) -> Result<(), String> {
    let g = bloquear(&estado)?;
    let uid = g.sessao.as_ref().map(|s| s.id);
    recibos::estornar(exigir(&g, true)?, uid, id, &motivo)
}

#[tauri::command]
pub fn emitir_recibo(estado: State<'_, Guarda>, dados: ReciboIn) -> Result<ReciboResumo, String> {
    let g = bloquear(&estado)?;
    let uid = g.sessao.as_ref().map(|s| s.id);
    let conn = exigir(&g, false)?;
    crate::licenca::computador_permitido(conn)?;
    let id = recibos::emitir_com_retencoes(
        conn,
        uid,
        dados.serie_id,
        dados.data_documento.trim(),
        dados.cliente_id,
        &dados.forma_pagamento,
        dados.referencia_pagamento.as_deref(),
        &dados.itens,
        dados.retido_cent,
        dados.cativo_cent,
    )?;
    recibos::obter_resumo(conn, id)
}

#[tauri::command]
pub fn listar_recibos(estado: State<'_, Guarda>, pesquisa: Option<String>) -> Result<Vec<ReciboResumo>, String> {
    let p = opcional(pesquisa, "Pesquisa", 80)?;
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    recibos::listar(conn, p.as_deref())
}

#[tauri::command]
pub fn obter_recibo(estado: State<'_, Guarda>, id: i64) -> Result<ReciboDet, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    recibos::obter(conn, id)
}

// ---------------------------------------------------------------- contratos

#[tauri::command]
pub fn listar_contratos(estado: State<'_, Guarda>, so_activos: bool) -> Result<Vec<ContratoResumo>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    contratos::listar(conn, so_activos)
}

#[tauri::command]
pub fn obter_contrato(estado: State<'_, Guarda>, id: i64) -> Result<ContratoDet, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    contratos::obter(conn, id)
}

#[tauri::command]
pub fn guardar_contrato(estado: State<'_, Guarda>, dados: ContratoIn) -> Result<ContratoDet, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    let id = contratos::guardar(conn, &dados)?;
    contratos::obter(conn, id)
}

#[tauri::command]
pub fn alterar_estado_contrato(
    estado: State<'_, Guarda>,
    id: i64,
    novo_estado: String,
    retomar_de: Option<String>,
) -> Result<(), String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    contratos::alterar_estado(conn, id, &novo_estado, retomar_de.as_deref())
}

#[tauri::command]
pub fn listar_a_facturar(estado: State<'_, Guarda>) -> Result<Vec<AFacturar>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    contratos::a_facturar(conn)
}

#[tauri::command]
pub fn emitir_periodo(
    estado: State<'_, Guarda>,
    contrato_id: i64,
    periodo_inicio: String,
    serie_id: i64,
) -> Result<DocumentoResumo, String> {
    let g = bloquear(&estado)?;
    let uid = g.sessao.as_ref().map(|s| s.id);
    let conn = exigir(&g, true)?;
    crate::licenca::computador_permitido(conn)?;
    crate::agt::exigir_comunicacao_em_dia(conn)?;
    let id = contratos::emitir_periodo(conn, uid, contrato_id, &periodo_inicio, serie_id)?;
    contratos::resumo_documento(conn, id)
}

// ---------------------------------------------------------------- impressão e certificado do programa

#[tauri::command]
pub fn folha_documento(estado: State<'_, Guarda>, id: i64) -> Result<Folha, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    impressao::folha_documento(conn, id, env!("CARGO_PKG_VERSION"))
}

#[tauri::command]
pub fn folha_recibo(estado: State<'_, Guarda>, id: i64) -> Result<Folha, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    impressao::folha_recibo(conn, id, env!("CARGO_PKG_VERSION"))
}

/// Chamado ao carregar em "Imprimir"; devolve verdadeiro se for 2.ª via.
#[tauri::command]
pub fn registar_impressao(estado: State<'_, Guarda>, recibo: bool, id: i64) -> Result<bool, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    impressao::registar_impressao(conn, if recibo { "recibo" } else { "documento" }, id)
}

#[tauri::command]
pub fn obter_certificado(estado: State<'_, Guarda>) -> Result<Option<String>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    impressao::certificado(conn)
}

// ---------------------------------------------------------------- chave de assinatura do contribuinte

#[derive(Serialize)]
pub struct EstadoChave {
    pub existe: bool,
    pub bits: Option<i64>,
    pub impressao_digital: Option<String>,
    pub importada_em: Option<String>,
    /// A chave foi criada pelo próprio programa (não é a chave registada na AGT).
    pub local: bool,
}

fn estado_da_chave(conn: &Connection) -> Result<EstadoChave, String> {
    let linha: Option<(i64, String, String)> = conn
        .query_row(
            "SELECT bits, impressao_digital, importada_em FROM chave_contribuinte WHERE activa = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(es)?;
    Ok(match linha {
        Some((b, i, d)) => EstadoChave { existe: true, bits: Some(b), impressao_digital: Some(i), importada_em: Some(d), local: emissao::chave_e_local(conn)? },
        None => EstadoChave { existe: false, bits: None, impressao_digital: None, importada_em: None, local: false },
    })
}

/// Lê a chave privada activa. A chave nunca sai do Rust: não há comando que a devolva à interface.
pub(crate) fn chave_activa(conn: &Connection) -> Result<rsa::RsaPrivateKey, String> {
    let pem: Option<String> = conn
        .query_row("SELECT pem FROM chave_contribuinte WHERE activa = 1", [], |r| r.get(0))
        .optional()
        .map_err(es)?;
    let pem = pem.ok_or("Ainda não foi importada a chave de assinatura do contribuinte.")?;
    assinatura::ler_chave_privada(&pem)
}

/// Assina um payload com a chave activa (usado na emissão de documentos e nos pedidos à AGT).
#[allow(dead_code)]
pub fn assinar_com_chave_activa(conn: &Connection, payload: &Value) -> Result<String, String> {
    assinatura::assinar_jws(payload, &chave_activa(conn)?)
}

#[tauri::command]
pub fn estado_chave(estado: State<'_, Guarda>) -> Result<EstadoChave, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    estado_da_chave(conn)
}

#[tauri::command]
pub fn importar_chave(estado: State<'_, Guarda>, pem: String) -> Result<EstadoChave, String> {
    if pem.len() > 20_000 {
        return Err("Ficheiro demasiado grande para ser uma chave.".into());
    }
    // Validar tudo antes de tocar na base de dados.
    let chave = assinatura::ler_chave_privada(&pem)?;
    let publica = RsaPublicKey::from(&chave);
    let imp = assinatura::impressao_digital(&publica)?;
    let n_bits = assinatura::bits(&chave) as i64;
    let prova = assinatura::assinar_jws(&serde_json::json!({ "teste": "fiskora" }), &chave)?;
    assinatura::verificar_jws(&prova, &publica)?;

    let g = bloquear(&estado)?;
    let utilizador_id = g.sessao.as_ref().map(|s| s.id);
    let conn = exigir(&g, true)?;
    let activa: Option<String> = conn
        .query_row("SELECT impressao_digital FROM chave_contribuinte WHERE activa = 1", [], |r| r.get(0))
        .optional()
        .map_err(es)?;
    if activa.as_deref() == Some(imp.as_str()) {
        return Err("Esta chave já está activa.".into());
    }
    let tx = conn.unchecked_transaction().map_err(es)?;
    tx.execute(
        "UPDATE chave_contribuinte SET pem = NULL, activa = 0, substituida_em = datetime('now') WHERE activa = 1",
        [],
    )
    .map_err(es)?;
    tx.execute(
        "INSERT INTO chave_contribuinte (pem, bits, impressao_digital, importada_por) VALUES (?1, ?2, ?3, ?4)",
        params![pem.trim(), n_bits, imp, utilizador_id],
    )
    .map_err(es)?;
    tx.commit().map_err(es)?;
    // A chave verdadeira substitui a chave local: tira-se a marca «local».
    emissao::abandonar_chave_local(conn)?;
    estado_da_chave(conn)
}

#[derive(Serialize)]
pub struct TesteAssinatura {
    pub ok: bool,
    pub comprimento: usize,
}

/// Assina um documento fictício com a chave activa e verifica com a chave pública correspondente.
#[tauri::command]
pub fn testar_assinatura(estado: State<'_, Guarda>) -> Result<TesteAssinatura, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    let chave = chave_activa(conn)?;
    let doc = assinatura::DocAssinar {
        document_no: "TESTE TESTE/1",
        tax_registration_number: "0000000000",
        document_type: "FT",
        document_date: "2000-01-01",
        customer_tax_id: "999999999",
        customer_country: "AO",
        company_name: "Teste",
        tax_payable: 1400,
        net_total: 10000,
        gross_total: 11400,
    };
    let jws = assinatura::assinar_jws(&assinatura::payload_documento(&doc), &chave)?;
    assinatura::verificar_jws(&jws, &RsaPublicKey::from(&chave))?;
    Ok(TesteAssinatura { ok: true, comprimento: jws.len() })
}

/// Chave pública (PEM) da chave activa, para comparar com a que consta no Portal do Contribuinte.
#[tauri::command]
pub fn obter_chave_publica(estado: State<'_, Guarda>) -> Result<String, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    let chave = chave_activa(conn)?;
    assinatura::chave_publica_pem(&RsaPublicKey::from(&chave))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn nif_aceita_e_recusa() {
        assert_eq!(nif(" 5000000001 ").unwrap(), "5000000001");
        assert_eq!(nif("001234567la042").unwrap(), "001234567LA042");
        assert!(nif("123").is_err());
        assert!(nif("500 000 0001").is_err());
        assert!(nif("50000000010000000").is_err());
    }

    #[test]
    fn textos() {
        assert!(texto("   ", "X", 10).is_err());
        assert!(texto("abcdef", "X", 3).is_err());
        assert_eq!(texto("  ola ", "X", 10).unwrap(), "ola");
        assert_eq!(opcional(Some("  ".into()), "X", 5).unwrap(), None);
    }

    #[test]
    fn email_basico() {
        assert!(email(Some("a@b.ao".into())).is_ok());
        assert!(email(Some("sem-arroba".into())).is_err());
        assert_eq!(email(None).unwrap(), None);
    }

    #[test]
    fn utilizador_normaliza() {
        assert_eq!(nome_utilizador("  Antonio.R ").unwrap(), "antonio.r");
        assert!(nome_utilizador("ab").is_err());
        assert!(nome_utilizador("com espaco").is_err());
    }

    #[test]
    fn senha_hash_e_verificacao() {
        let h = hash_senha("uma-senha-longa-123").unwrap();
        assert!(h.starts_with("$argon2"));
        assert!(verificar_senha("uma-senha-longa-123", &h));
        assert!(!verificar_senha("outra-senha", &h));
        assert!(!verificar_senha("x", "isto-nao-e-um-hash"));
    }
}

// ---------------------------------------------------------------- cópias de segurança (passo 11)

fn caminho_db(app: &AppHandle) -> Result<(PathBuf, PathBuf), String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let ficheiro = crate::modo::base_de_dados(&dir);
    Ok((dir, ficheiro))
}

/// Quando e há quantos dias foi feita a última cópia de segurança.
#[tauri::command]
pub fn estado_copia(estado: State<'_, Guarda>) -> Result<EstadoCopia, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    copias::estado(conn)
}

/// Abre a janela do Windows para escolher onde guardar a cópia. Devolve o caminho, ou nada se
/// a pessoa cancelar. (É assíncrono porque a janela bloqueia até ser fechada.)
#[tauri::command]
pub async fn escolher_destino_copia(app: AppHandle) -> Result<Option<String>, String> {
    let nome = format!("dh-sfact-copia-{}.{}", copias::data_hoje(), copias::EXTENSAO);
    let escolhido = app
        .dialog()
        .file()
        .set_title("Guardar cópia de segurança")
        .set_file_name(nome)
        .add_filter("Cópia de segurança do DH s.fact", &[copias::EXTENSAO])
        .blocking_save_file();
    match escolhido {
        None => Ok(None),
        Some(f) => {
            let mut p = f.into_path().map_err(|e| e.to_string())?.into_os_string();
            if !p.to_string_lossy().to_lowercase().ends_with(&format!(".{}", copias::EXTENSAO)) {
                p.push(format!(".{}", copias::EXTENSAO));
            }
            Ok(Some(PathBuf::from(p).to_string_lossy().into_owned()))
        }
    }
}

/// Abre a janela do Windows para escolher o ficheiro de uma cópia de segurança.
#[tauri::command]
pub async fn escolher_ficheiro_copia(app: AppHandle) -> Result<Option<String>, String> {
    let escolhido = app
        .dialog()
        .file()
        .set_title("Escolher cópia de segurança")
        .add_filter("Cópia de segurança do DH s.fact", &[copias::EXTENSAO])
        .blocking_pick_file();
    match escolhido {
        None => Ok(None),
        Some(f) => Ok(Some(f.into_path().map_err(|e| e.to_string())?.to_string_lossy().into_owned())),
    }
}

/// Cria a cópia de segurança, protegida por senha. Só o administrador.
#[tauri::command]
pub fn criar_copia_seguranca(app: AppHandle, estado: State<'_, Guarda>, destino: String, senha: String) -> Result<InfoCopia, String> {
    copias::validar_senha(&senha)?;
    let (_, db_ficheiro) = caminho_db(&app)?;
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    let chave = db::ler_chave()?.ok_or("A chave de cifra não foi encontrada neste utilizador do sistema.")?;
    let info = copias::criar(&db_ficheiro, conn, &chave, Path::new(&destino), &senha)?;
    copias::registar_copia(conn)?;
    Ok(info)
}

/// Mostra o que a cópia contém (e confirma a senha), sem alterar nada.
#[tauri::command]
pub fn ver_copia(origem: String, senha: String) -> Result<InfoCopia, String> {
    copias::ler_info(Path::new(&origem), &senha)
}

#[derive(Serialize)]
pub struct InfoRestauro {
    pub copia: InfoCopia,
    pub dados_anteriores: Option<String>,
}

fn reabrir(g: &mut Estado, db_ficheiro: &Path) {
    match db::abrir(db_ficheiro) {
        Ok((c, cifra)) => {
            g.conn = Some(c);
            g.cifra = Some(cifra);
            g.erro = None;
        }
        Err(e) => {
            g.conn = None;
            g.cifra = None;
            g.erro = Some(e);
        }
    }
    g.sessao = None;
}

/// Restaura uma cópia de segurança: substitui os dados deste computador pelos da cópia.
/// Os dados anteriores não se apagam, ficam postos de lado na pasta de dados do programa.
/// Com dados já configurados, só o administrador; sem dados (primeira utilização, ou base
/// que não abre) qualquer pessoa, porque não há nada que se perca.
#[tauri::command]
pub fn restaurar_copia(app: AppHandle, estado: State<'_, Guarda>, origem: String, senha: String) -> Result<InfoRestauro, String> {
    let (dir, db_ficheiro) = caminho_db(&app)?;
    let origem = PathBuf::from(origem);
    if !origem.is_file() {
        return Err("O ficheiro da cópia não foi encontrado.".into());
    }
    if copias::mesmo(&origem, &db_ficheiro) {
        return Err("Esse ficheiro é a base de dados em uso, não uma cópia de segurança.".into());
    }

    let mut g = bloquear(&estado)?;
    let tem_dados = match &g.conn {
        Some(c) => c.query_row("SELECT count(*) FROM utilizador", [], |r| r.get::<_, i64>(0)).map_err(es)? > 0,
        None => false,
    };
    if tem_dados {
        exigir(&g, true)?;
    }

    // Chave de cifra deste computador: a existente, ou uma nova se o cofre não tem nenhuma.
    let (chave, nova) = match db::ler_chave()? {
        Some(c) => (c, false),
        None => (db::gerar_chave_hex(), true),
    };

    // Tudo o que pode falhar (senha errada, ficheiro danificado) falha aqui, antes de mexer nos dados.
    let temp = dir.join("fiskora.db.restauro");
    let info = copias::preparar_restauro(&origem, &senha, &temp, &chave)?;
    if nova {
        if let Err(e) = db::guardar_chave(&chave) {
            let _ = std::fs::remove_file(&temp);
            return Err(e);
        }
    }

    // A partir daqui fecha-se a base actual e troca-se o ficheiro.
    g.sessao = None;
    g.conn = None;
    let marca = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let anteriores = match copias::substituir_base(&db_ficheiro, &temp, marca) {
        Ok(a) => a,
        Err(e) => {
            let _ = std::fs::remove_file(&temp);
            reabrir(&mut g, &db_ficheiro);
            return Err(e);
        }
    };
    reabrir(&mut g, &db_ficheiro);
    if let Some(e) = &g.erro {
        return Err(format!(
            "A cópia foi colocada, mas não abriu: {e}. Os dados anteriores estão em {}.",
            anteriores.map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| "(não havia)".into())
        ));
    }
    if let Some(conn) = g.conn.as_ref().filter(|_| !crate::modo::experiencia()) {
        crate::licenca::bloquear_series(conn)?;
    }
    if let (Some(conn), Ok(dir)) = (g.conn.as_ref(), app.path().app_data_dir()) {
        crate::integridade::verificar(conn, &dir);
    }
    if let Some(conn) = g.conn.as_ref() {
        conn.execute("INSERT INTO auditoria (utilizador, accao, detalhe) VALUES ('', 'Cópia restaurada', 'As séries anteriores foram bloqueadas')", [])
            .map_err(es)?;
    }
    Ok(InfoRestauro {
        copia: info,
        dados_anteriores: anteriores.map(|p| p.to_string_lossy().into_owned()),
    })
}


// ---------------------------------------------------------------- SAF-T e relatórios (passo 10)

/// Nome sugerido para o ficheiro: só letras, algarismos, ponto, hífen e _ (o resto vira hífen).
fn nome_ficheiro(n: &str) -> String {
    let t: String = n
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '-' })
        .take(80)
        .collect();
    if t.is_empty() {
        "dh-sfact".to_string()
    } else {
        t
    }
}

/// Confirma que o destino escolhido é um caminho .xml ou .csv numa pasta que existe.
fn destino_ficheiro(destino: &str, extensao: &str) -> Result<PathBuf, String> {
    let d = destino.trim();
    if d.is_empty() || d.chars().count() > 500 {
        return Err("Destino inválido.".into());
    }
    if !d.to_lowercase().ends_with(&format!(".{}", extensao)) {
        return Err(format!("O ficheiro tem de terminar em .{}.", extensao));
    }
    let p = PathBuf::from(d);
    let pasta_existe = match p.parent() {
        Some(pai) => pai.as_os_str().is_empty() || pai.is_dir(),
        None => false,
    };
    if pasta_existe {
        Ok(p)
    } else {
        Err("A pasta de destino não existe.".to_string())
    }
}

/// Abre a janela do Windows para escolher onde guardar um ficheiro (xml ou csv). Devolve o caminho,
/// ou nada se a pessoa cancelar.
#[tauri::command]
pub async fn escolher_destino_ficheiro(app: AppHandle, nome: String, extensao: String) -> Result<Option<String>, String> {
    let (descricao, ext) = match extensao.trim().to_lowercase().as_str() {
        "xml" => ("Ficheiro SAF-T (AO)", "xml"),
        "csv" => ("Folha de cálculo (CSV)", "csv"),
        "xlsx" => ("Livro do Excel", "xlsx"),
        _ => return Err("Tipo de ficheiro não suportado.".into()),
    };
    let escolhido = app
        .dialog()
        .file()
        .set_title("Guardar ficheiro")
        .set_file_name(nome_ficheiro(&nome))
        .add_filter(descricao, &[ext])
        .blocking_save_file();
    match escolhido {
        None => Ok(None),
        Some(f) => {
            let mut p = f.into_path().map_err(|e| e.to_string())?.into_os_string();
            if !p.to_string_lossy().to_lowercase().ends_with(&format!(".{}", ext)) {
                p.push(format!(".{}", ext));
            }
            Ok(Some(PathBuf::from(p).to_string_lossy().into_owned()))
        }
    }
}

#[derive(Serialize)]
pub struct ResultadoSaft {
    pub caminho: String,
    pub documentos: usize,
    pub recibos: usize,
    pub clientes: usize,
    pub produtos: usize,
    pub avisos: Vec<String>,
}

/// Gera o SAF-T (AO) do período e grava-o no destino escolhido. Só o administrador.
#[tauri::command]
pub fn exportar_saft(estado: State<'_, Guarda>, inicio: String, fim: String, destino: String) -> Result<ResultadoSaft, String> {
    let destino = destino_ficheiro(&destino, "xml")?;
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    let gerado = saft::gerar(conn, inicio.trim(), fim.trim(), env!("CARGO_PKG_VERSION"))?;
    std::fs::write(&destino, gerado.xml.as_bytes())
        .map_err(|e| format!("Não foi possível guardar o ficheiro: {}", e))?;
    Ok(ResultadoSaft {
        caminho: destino.to_string_lossy().into_owned(),
        documentos: gerado.documentos,
        recibos: gerado.recibos,
        clientes: gerado.clientes,
        produtos: gerado.produtos,
        avisos: gerado.avisos,
    })
}

/// Grava um relatório em Excel; o conteúdo é montado na interface (excel.js). Só o administrador.
#[tauri::command]
pub fn gravar_xlsx(estado: State<'_, Guarda>, destino: String, conteudo: Vec<u8>) -> Result<(), String> {
    if conteudo.len() > 20_000_000 {
        return Err("O ficheiro é demasiado grande.".into());
    }
    let destino = destino_ficheiro(&destino, "xlsx")?;
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    if !crate::licenca::paga(conn)? {
        return Err("Exportar para Excel faz parte do plano pago.".into());
    }
    std::fs::write(&destino, conteudo).map_err(|e| format!("Não foi possível guardar o ficheiro: {}", e))
}

/// Grava um relatório em CSV (UTF-8 com marca BOM, para o Excel abrir bem os acentos).
#[tauri::command]
pub fn gravar_csv(estado: State<'_, Guarda>, destino: String, conteudo: String) -> Result<(), String> {
    if conteudo.len() > 20_000_000 {
        return Err("O ficheiro é demasiado grande.".into());
    }
    let destino = destino_ficheiro(&destino, "csv")?;
    let g = bloquear(&estado)?;
    exigir(&g, true)?;
    let mut bytes: Vec<u8> = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(conteudo.as_bytes());
    std::fs::write(&destino, bytes).map_err(|e| format!("Não foi possível guardar o ficheiro: {}", e))
}

#[derive(Serialize)]
pub struct Produtor {
    pub nome: Option<String>,
    pub nif: Option<String>,
}

/// Quem produz o programa (vai no cabeçalho do SAF-T).
#[tauri::command]
pub fn obter_produtor(estado: State<'_, Guarda>) -> Result<Produtor, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    let (nome, nif) = saft::produtor(conn)?;
    Ok(Produtor { nome, nif })
}

/// Guarda o nome e o NIF do produtor do programa. Vazio apaga. Só o administrador.
#[tauri::command]
pub fn guardar_produtor(
    estado: State<'_, Guarda>,
    nome_produtor: Option<String>,
    nif_produtor: Option<String>,
) -> Result<Produtor, String> {
    let nome = opcional(nome_produtor, "Nome do produtor", 80)?;
    let numero = match opcional(nif_produtor, "NIF do produtor", 14)? {
        Some(v) => Some(nif(&v)?),
        None => None,
    };
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    saft::guardar_produtor(conn, nome.as_deref(), numero.as_deref())?;
    let (nome, nif_gravado) = saft::produtor(conn)?;
    Ok(Produtor { nome, nif: nif_gravado })
}

#[tauri::command]
pub fn relatorio_iva(estado: State<'_, Guarda>, inicio: String, fim: String) -> Result<Vec<relatorios::LinhaIva>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    relatorios::iva(conn, inicio.trim(), fim.trim())
}

#[tauri::command]
pub fn relatorio_clientes(estado: State<'_, Guarda>, inicio: String, fim: String) -> Result<Vec<relatorios::LinhaCliente>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    relatorios::clientes(conn, inicio.trim(), fim.trim())
}

#[tauri::command]
pub fn relatorio_artigos(estado: State<'_, Guarda>, inicio: String, fim: String) -> Result<Vec<relatorios::LinhaArtigo>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    relatorios::artigos(conn, inicio.trim(), fim.trim())
}

#[tauri::command]
pub fn relatorio_por_receber(estado: State<'_, Guarda>) -> Result<relatorios::PorReceber, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    relatorios::por_receber(conn)
}

#[tauri::command]
pub fn relatorio_recebimentos(estado: State<'_, Guarda>, inicio: String, fim: String) -> Result<relatorios::Recebimentos, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    relatorios::recebimentos(conn, inicio.trim(), fim.trim())
}

/// Pede uma série à AGT (`solicitarSerie`) e regista-a no DH s.fact com o código que a AGT atribuir.
/// Só o administrador. A base de dados não fica bloqueada durante o pedido.
#[tauri::command(async)]
pub fn solicitar_serie_agt(
    estado: State<'_, Guarda>,
    estabelecimento_id: i64,
    tipo_documento: String,
    ano: i64,
    numero_estabelecimento: String,
    contingencia: Option<bool>,
) -> Result<agt::SerieCriada, String> {
    crate::modo::so_no_real()?;
    let _livre = agt::EmCurso::tentar()?;
    let pedido = agt::PedidoSerie {
        estabelecimento_id,
        tipo: tipo_documento.trim().to_uppercase(),
        ano,
        numero_estabelecimento,
        contingencia: contingencia.unwrap_or(false),
    };
    let (url, corpo, http) = {
        let g = bloquear(&estado)?;
        let conn = exigir(&g, true)?;
        let r = agt::preparar_serie(conn, env!("CARGO_PKG_VERSION"), &pedido)?;
        let (utilizador, senha) = agt::credenciais(conn)?;
        (r.0, r.1, agt::Http::novo(utilizador, senha))
    };
    let resultado = match agt::Transporte::post(&http, &url, &corpo) {
        Ok(r) => agt::interpretar_serie(&r),
        Err(e) => agt::ResultadoSerie::Repetir(e),
    };
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    agt::concluir_serie(conn, &pedido, resultado)
}

/// Consulta as séries que a AGT tem para esta empresa. Só o administrador; não grava nada.
#[tauri::command(async)]
pub fn listar_series_agt(estado: State<'_, Guarda>) -> Result<Vec<agt::SerieAgt>, String> {
    crate::modo::so_no_real()?;
    let _livre = agt::EmCurso::tentar()?;
    let (url, corpo, http) = {
        let g = bloquear(&estado)?;
        let conn = exigir(&g, true)?;
        let r = agt::preparar_lista_series(conn, env!("CARGO_PKG_VERSION"))?;
        let (utilizador, senha) = agt::credenciais(conn)?;
        (r.0, r.1, agt::Http::novo(utilizador, senha))
    };
    agt::interpretar_lista_series(&agt::Transporte::post(&http, &url, &corpo)?)
}

/// O logótipo da empresa (endereço `data:`), se houver. Qualquer utilizador o pode ler.
#[tauri::command]
pub fn obter_logo(estado: State<'_, Guarda>) -> Result<Option<String>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    marca::ler(conn)
}

/// Guarda o logótipo (PNG ou JPEG até 400 KB) ou apaga-o, se vier vazio. Só o administrador.
#[tauri::command]
pub fn guardar_logo(estado: State<'_, Guarda>, dados: Option<String>) -> Result<Option<String>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    marca::gravar(conn, dados.as_deref())?;
    marca::ler(conn)
}

#[cfg(test)]
mod testes_passo10 {
    use super::*;

    #[test]
    fn nomes_de_ficheiro_seguros() {
        assert_eq!(nome_ficheiro("SAFT-AO_5003085775_2026-12.xml"), "SAFT-AO_5003085775_2026-12.xml");
        assert_eq!(nome_ficheiro("  a b/c\\d:e "), "a-b-c-d-e");
        assert_eq!(nome_ficheiro("   "), "dh-sfact");
        assert_eq!(nome_ficheiro("Moçâmedes.csv"), "Mo--medes.csv");
    }

    #[test]
    fn destino_so_aceita_a_extensao_certa_e_pasta_existente() {
        let tmp = std::env::temp_dir();
        let bom = tmp.join("fiskora-teste.xml");
        assert!(destino_ficheiro(&bom.to_string_lossy(), "xml").is_ok());
        assert!(destino_ficheiro(&bom.to_string_lossy(), "csv").is_err());
        assert!(destino_ficheiro("", "xml").is_err());
        assert!(destino_ficheiro("/pasta/que/nao/existe/ficheiro.xml", "xml").is_err());
        assert!(destino_ficheiro("fiskora.db", "xml").is_err());
    }
}


// ---------------------------------------------------------------- envio à AGT (passo 9)

/// Estado da ligação à AGT: configuração, o que falta e os números da fila.
#[tauri::command]
pub fn estado_agt(estado: State<'_, Guarda>) -> Result<agt::EstadoAgt, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    agt::estado(conn, env!("CARGO_PKG_VERSION"))
}

/// Guarda o ambiente, o endereço base, o envio automático e as credenciais da AGT (autenticação Basic).
/// Uma senha vazia mantém a que já estava. Só o administrador.
#[tauri::command]
pub fn guardar_ligacao_agt(
    estado: State<'_, Guarda>,
    ambiente: String,
    url: String,
    automatico: bool,
    utilizador: String,
    senha: Option<String>,
) -> Result<agt::EstadoAgt, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    agt::guardar_ligacao(conn, ambiente.trim(), &url, automatico, &utilizador, senha.as_deref())?;
    agt::estado(conn, env!("CARGO_PKG_VERSION"))
}

/// Importa o ficheiro da assinatura do software (criado por ferramentas/assinar-software.mjs).
#[tauri::command]
pub fn importar_software_agt(estado: State<'_, Guarda>, conteudo: String) -> Result<agt::EstadoAgt, String> {
    if conteudo.len() > 20_000 {
        return Err("O ficheiro é demasiado grande para ser a assinatura do software.".into());
    }
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    agt::importar_software(conn, &conteudo, env!("CARGO_PKG_VERSION"))?;
    agt::estado(conn, env!("CARGO_PKG_VERSION"))
}

/// Fila de envio (os mais recentes primeiro), de um estado ou de todos.
#[tauri::command]
pub fn listar_envios(estado: State<'_, Guarda>, estado_envio: Option<String>) -> Result<Vec<agt::LinhaEnvio>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    agt::listar(conn, estado_envio.as_deref())
}

/// Põe de novo na fila um envio rejeitado.
#[tauri::command]
pub fn tentar_de_novo(estado: State<'_, Guarda>, id: i64) -> Result<(), String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    agt::tentar_de_novo(conn, id)
}

/// Envia os documentos e recibos pendentes. A base de dados só fica bloqueada para preparar e para
/// registar; o pedido à AGT faz-se sem ela, para o programa não bloquear à espera da rede.
#[tauri::command(async)]
pub fn enviar_pendentes(estado: State<'_, Guarda>) -> Result<agt::ResumoEnvio, String> {
    crate::modo::so_no_real()?;
    let _livre = agt::EmCurso::tentar()?;
    let versao = env!("CARGO_PKG_VERSION");
    let mut total = agt::ResumoEnvio::default();
    for _ in 0..10 {
        let (url, preparados, http) = {
            let g = bloquear(&estado)?;
            let conn = exigir(&g, false)?;
            let r = agt::preparar_envios(conn, versao, agt::LOTE)?;
            let (utilizador, senha) = agt::credenciais(conn)?;
            (r.0, r.1, agt::Http::novo(utilizador, senha))
        };
        if preparados.is_empty() {
            break;
        }
        let desfechos = agt::executar_envios(&http, &url, &preparados);
        let parcial = {
            let g = bloquear(&estado)?;
            let conn = exigir(&g, false)?;
            let r = agt::registar_desfechos(conn, &desfechos)?;
            r
        };
        let repetir = parcial.por_repetir > 0;
        total.somar(&parcial);
        if repetir {
            break;
        }
    }
    Ok(total)
}

/// Pergunta à AGT o estado dos envios já aceites (validado ou rejeitado).
#[tauri::command(async)]
pub fn actualizar_estados(estado: State<'_, Guarda>) -> Result<agt::ResumoEstados, String> {
    let _livre = agt::EmCurso::tentar()?;
    let versao = env!("CARGO_PKG_VERSION");
    let (url, consultas, http) = {
        let g = bloquear(&estado)?;
        let conn = exigir(&g, false)?;
        let r = agt::preparar_consultas(conn, versao, 100)?;
        let (utilizador, senha) = agt::credenciais(conn)?;
        (r.0, r.1, agt::Http::novo(utilizador, senha))
    };
    if consultas.is_empty() {
        return Ok(agt::ResumoEstados::default());
    }
    let resultados = agt::executar_consultas(&http, &url, &consultas);
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    agt::registar_estados(conn, &resultados)
}

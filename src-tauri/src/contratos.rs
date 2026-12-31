//! Contratos e facturação recorrente.
//!
//! Um contrato liga um cliente a um conjunto de artigos que se facturam de `meses` em `meses`.
//! O DH s.fact PREPARA as facturas devidas e quem usa o programa confirma e emite (nunca emite sozinho):
//! - período k começa em `data_inicio` + k x `meses` (sempre contado desde a data de início, para
//!   não "derivar": 31 de Janeiro, 28 de Fevereiro, 31 de Março...);
//! - um período está devido quando o seu início já passou, não ultrapassa o fim do contrato e é
//!   posterior a `facturar_desde`; cada período factura-se uma só vez (índice único na base de dados);
//! - a factura tem a data de hoje e a descrição das linhas indica o período facturado;
//! - o preço vem do artigo (para um preço acordado com o cliente, crie um artigo próprio).

use crate::documentos::{self, hoje, iva_por_excesso, valor_linha, DocumentoResumo, LinhaIn};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

fn es(e: rusqlite::Error) -> String {
    e.to_string()
}

// ---------------------------------------------------------------- datas (AAAA-MM-DD)

fn bissexto(a: i32) -> bool {
    (a % 4 == 0 && a % 100 != 0) || a % 400 == 0
}

fn dias_no_mes(a: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if bissexto(a) {
                29
            } else {
                28
            }
        }
    }
}

fn ler_data(s: &str) -> Option<(i32, u32, u32)> {
    let p: Vec<&str> = s.split('-').collect();
    if p.len() != 3 || p[0].len() != 4 || p[1].len() != 2 || p[2].len() != 2 {
        return None;
    }
    let a: i32 = p[0].parse().ok()?;
    let m: u32 = p[1].parse().ok()?;
    let d: u32 = p[2].parse().ok()?;
    if !(1..=12).contains(&m) || d < 1 || d > dias_no_mes(a, m) {
        return None;
    }
    Some((a, m, d))
}

fn texto_data(a: i32, m: u32, d: u32) -> String {
    format!("{a:04}-{m:02}-{d:02}")
}

pub fn data_valida(s: &str) -> bool {
    ler_data(s).is_some()
}

/// Soma (ou subtrai) meses; se o dia não existir no mês de destino, usa o último dia desse mês.
pub fn somar_meses(data: &str, n: i32) -> Option<String> {
    let (a, m, d) = ler_data(data)?;
    let total = a * 12 + (m as i32 - 1) + n;
    let na = total.div_euclid(12);
    let nm = (total.rem_euclid(12) + 1) as u32;
    Some(texto_data(na, nm, d.min(dias_no_mes(na, nm))))
}

pub fn dia_anterior(data: &str) -> Option<String> {
    let (a, m, d) = ler_data(data)?;
    Some(if d > 1 {
        texto_data(a, m, d - 1)
    } else if m > 1 {
        texto_data(a, m - 1, dias_no_mes(a, m - 1))
    } else {
        texto_data(a - 1, 12, 31)
    })
}

/// AAAA-MM-DD -> DD/MM/AAAA
fn data_pt(data: &str) -> String {
    match ler_data(data) {
        Some((a, m, d)) => format!("{d:02}/{m:02}/{a:04}"),
        None => data.to_string(),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Periodo {
    pub inicio: String,
    pub fim: String,
}

fn periodo_k(data_inicio: &str, meses: i32, k: i32) -> Option<Periodo> {
    let inicio = somar_meses(data_inicio, k.checked_mul(meses)?)?;
    let fim = dia_anterior(&somar_meses(data_inicio, (k + 1).checked_mul(meses)?)?)?;
    Some(Periodo { inicio, fim })
}

/// Texto do período para as linhas da factura: "01/2027" (mensal) ou "01/01/2027 a 31/03/2027".
pub fn rotulo(p: &Periodo, meses: i32) -> String {
    if meses == 1 {
        match ler_data(&p.inicio) {
            Some((a, m, _)) => format!("{m:02}/{a:04}"),
            None => p.inicio.clone(),
        }
    } else {
        format!("{} a {}", data_pt(&p.inicio), data_pt(&p.fim))
    }
}

/// Períodos já começados (até hoje), a partir de `facturar_desde` e dentro do contrato.
pub fn periodos_devidos(data_inicio: &str, meses: i32, facturar_desde: &str, data_fim: Option<&str>, hoje: &str) -> Vec<Periodo> {
    let mut v = Vec::new();
    for k in 0..2400 {
        let p = match periodo_k(data_inicio, meses, k) {
            Some(p) => p,
            None => break,
        };
        if p.inicio.as_str() > hoje || data_fim.map_or(false, |f| p.inicio.as_str() > f) {
            break;
        }
        if p.inicio.as_str() >= facturar_desde {
            v.push(p);
        }
    }
    v
}

// ---------------------------------------------------------------- tipos

pub const MESES_VALIDOS: [i32; 5] = [1, 2, 3, 6, 12];

#[derive(Deserialize)]
pub struct LinhaContratoIn {
    pub artigo_id: i64,
    pub quantidade_milesimos: i64,
}

#[derive(Deserialize)]
pub struct ContratoIn {
    pub id: Option<i64>,
    pub cliente_id: i64,
    pub estabelecimento_id: i64,
    pub descricao: String,
    pub meses: i32,
    pub data_inicio: String,
    pub facturar_desde: Option<String>,
    pub data_fim: Option<String>,
    pub observacoes: Option<String>,
    pub linhas: Vec<LinhaContratoIn>,
}

#[derive(Serialize)]
pub struct ContratoResumo {
    pub id: i64,
    pub descricao: String,
    pub cliente_id: i64,
    pub cliente_nome: String,
    pub estabelecimento_id: i64,
    pub meses: i64,
    pub data_inicio: String,
    pub data_fim: Option<String>,
    pub facturar_desde: String,
    pub estado: String,
    pub n_facturas: i64,
    pub proxima: Option<String>,
    pub total_periodo_cent: i64,
    pub bloqueio: Option<String>,
}

#[derive(Serialize)]
pub struct LinhaContratoDet {
    pub artigo_id: i64,
    pub codigo: String,
    pub descricao: String,
    pub quantidade_milesimos: i64,
    pub preco_cent: i64,
    pub taxa_iva_bp: i64,
    pub activo: bool,
}

#[derive(Serialize)]
pub struct FacturaContrato {
    pub documento_id: i64,
    pub documento_no: String,
    pub periodo_inicio: String,
    pub total_cent: i64,
    pub anulada_por: Option<String>,
}

#[derive(Serialize)]
pub struct ContratoDet {
    pub resumo: ContratoResumo,
    pub observacoes: Option<String>,
    pub linhas: Vec<LinhaContratoDet>,
    pub facturas: Vec<FacturaContrato>,
}

#[derive(Serialize)]
pub struct AFacturar {
    pub contrato_id: i64,
    pub descricao: String,
    pub cliente_nome: String,
    pub estabelecimento_id: i64,
    pub periodo_inicio: String,
    pub periodo_fim: String,
    pub rotulo: String,
    pub total_cent: i64,
    pub bloqueio: Option<String>,
}

// ---------------------------------------------------------------- cálculos

/// Total estimado de uma factura do contrato (com os preços actuais dos artigos) e,
/// se houver, o motivo que impede de facturar.
fn estimar(conn: &Connection, contrato_id: i64) -> Result<(i64, Option<String>), String> {
    let mut st = conn
        .prepare(
            "SELECT a.codigo, a.preco_centimos, a.taxa_iva_bp, a.activo, l.quantidade_milesimos
             FROM contrato_linha l JOIN artigo a ON a.id = l.artigo_id WHERE l.contrato_id = ?1 ORDER BY l.id",
        )
        .map_err(es)?;
    let linhas = st
        .query_map(params![contrato_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, bool>(3)?, r.get::<_, i64>(4)?))
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    let mut total = 0i64;
    let mut bloqueio = None;
    for (codigo, preco, taxa, activo, qtd) in linhas {
        if !activo && bloqueio.is_none() {
            bloqueio = Some(format!("O artigo {codigo} está inactivo."));
        }
        let v = valor_linha(qtd, preco)?;
        total = total.checked_add(v).and_then(|t| t.checked_add(iva_por_excesso(v, taxa).ok()?)).ok_or("Total demasiado grande.")?;
    }
    Ok((total, bloqueio))
}

fn periodos_facturados(conn: &Connection, contrato_id: i64) -> Result<HashSet<String>, String> {
    let mut st = conn
        .prepare("SELECT contrato_periodo FROM documento WHERE contrato_id = ?1
             AND id NOT IN (SELECT documento_id FROM doc_credito WHERE anulado)")
        .map_err(es)?;
    let v = st
        .query_map(params![contrato_id], |r| r.get::<_, String>(0))
        .map_err(es)?
        .collect::<Result<HashSet<_>, _>>()
        .map_err(es)?;
    Ok(v)
}

/// Início do próximo período ainda por facturar (mesmo que ainda não esteja devido).
fn proxima_data(conn: &Connection, id: i64, c: &CabContrato) -> Result<Option<String>, String> {
    if c.estado != "activo" {
        return Ok(None);
    }
    let feitos = periodos_facturados(conn, id)?;
    for k in 0..2400 {
        let p = match periodo_k(&c.data_inicio, c.meses, k) {
            Some(p) => p,
            None => return Ok(None),
        };
        if c.data_fim.as_deref().map_or(false, |f| p.inicio.as_str() > f) {
            return Ok(None);
        }
        if p.inicio.as_str() >= c.facturar_desde.as_str() && !feitos.contains(&p.inicio) {
            return Ok(Some(p.inicio));
        }
    }
    Ok(None)
}

struct CabContrato {
    cliente_id: i64,
    estabelecimento_id: i64,
    meses: i32,
    data_inicio: String,
    data_fim: Option<String>,
    facturar_desde: String,
    estado: String,
}

fn cabecalho(conn: &Connection, id: i64) -> Result<CabContrato, String> {
    conn.query_row(
        "SELECT cliente_id, estabelecimento_id, meses, data_inicio, data_fim, facturar_desde, estado FROM contrato WHERE id = ?1",
        params![id],
        |r| {
            Ok(CabContrato {
                cliente_id: r.get(0)?,
                estabelecimento_id: r.get(1)?,
                meses: r.get(2)?,
                data_inicio: r.get(3)?,
                data_fim: r.get(4)?,
                facturar_desde: r.get(5)?,
                estado: r.get(6)?,
            })
        },
    )
    .map_err(|e| match e {
        rusqlite::Error::QueryReturnedNoRows => "Contrato não encontrado.".to_string(),
        outro => outro.to_string(),
    })
}

// ---------------------------------------------------------------- consulta

fn resumo_de(conn: &Connection, id: i64) -> Result<ContratoResumo, String> {
    let (descricao, cliente_id, cliente_nome, est, meses, inicio, fim, desde, estado, n): (
        String, i64, String, i64, i64, String, Option<String>, String, String, i64,
    ) = conn
        .query_row(
            "SELECT c.descricao, c.cliente_id, cl.nome, c.estabelecimento_id, c.meses, c.data_inicio, c.data_fim,
                    c.facturar_desde, c.estado, (SELECT count(*) FROM documento d WHERE d.contrato_id = c.id)
             FROM contrato c JOIN cliente cl ON cl.id = c.cliente_id WHERE c.id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?)),
        )
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => "Contrato não encontrado.".to_string(),
            outro => outro.to_string(),
        })?;
    let cab = CabContrato {
        cliente_id,
        estabelecimento_id: est,
        meses: meses as i32,
        data_inicio: inicio.clone(),
        data_fim: fim.clone(),
        facturar_desde: desde.clone(),
        estado: estado.clone(),
    };
    let proxima = proxima_data(conn, id, &cab)?;
    let (total, bloqueio) = estimar(conn, id)?;
    Ok(ContratoResumo {
        id,
        descricao,
        cliente_id,
        cliente_nome,
        estabelecimento_id: est,
        meses,
        data_inicio: inicio,
        data_fim: fim,
        facturar_desde: desde,
        estado,
        n_facturas: n,
        proxima,
        total_periodo_cent: total,
        bloqueio,
    })
}

/// `em_vigor`: só contratos activos e suspensos (sem os terminados).
pub fn listar(conn: &Connection, so_activos: bool) -> Result<Vec<ContratoResumo>, String> {
    let mut st = conn
        .prepare(
            "SELECT c.id FROM contrato c JOIN cliente cl ON cl.id = c.cliente_id
             WHERE (?1 = 0 OR c.estado <> 'terminado')
             ORDER BY (c.estado = 'activo') DESC, cl.nome COLLATE NOCASE, c.id",
        )
        .map_err(es)?;
    let ids = st
        .query_map(params![so_activos as i64], |r| r.get::<_, i64>(0))
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    ids.into_iter().map(|id| resumo_de(conn, id)).collect()
}

pub fn obter(conn: &Connection, id: i64) -> Result<ContratoDet, String> {
    let resumo = resumo_de(conn, id)?;
    let observacoes: Option<String> = conn
        .query_row("SELECT observacoes FROM contrato WHERE id = ?1", params![id], |r| r.get(0))
        .map_err(es)?;
    let mut st = conn
        .prepare(
            "SELECT a.id, a.codigo, a.descricao, l.quantidade_milesimos, a.preco_centimos, a.taxa_iva_bp, a.activo
             FROM contrato_linha l JOIN artigo a ON a.id = l.artigo_id WHERE l.contrato_id = ?1 ORDER BY l.id",
        )
        .map_err(es)?;
    let linhas = st
        .query_map(params![id], |r| {
            Ok(LinhaContratoDet {
                artigo_id: r.get(0)?,
                codigo: r.get(1)?,
                descricao: r.get(2)?,
                quantidade_milesimos: r.get(3)?,
                preco_cent: r.get(4)?,
                taxa_iva_bp: r.get(5)?,
                activo: r.get(6)?,
            })
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    let mut sf = conn
        .prepare(
            "SELECT d.id, d.documento_no, d.contrato_periodo, d.total_cent,
                    (SELECT c.ultima_nc FROM doc_credito c WHERE c.documento_id = d.id AND c.anulado)
             FROM documento d WHERE d.contrato_id = ?1 ORDER BY d.contrato_periodo DESC",
        )
        .map_err(es)?;
    let facturas = sf
        .query_map(params![id], |r| {
            Ok(FacturaContrato {
                documento_id: r.get(0)?,
                documento_no: r.get(1)?,
                periodo_inicio: r.get(2)?,
                total_cent: r.get(3)?,
                anulada_por: r.get(4)?,
            })
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    Ok(ContratoDet { resumo, observacoes, linhas, facturas })
}

/// Facturas devidas de todos os contratos activos, da mais antiga para a mais recente.
pub fn a_facturar(conn: &Connection) -> Result<Vec<AFacturar>, String> {
    let h = hoje(conn)?;
    let mut st = conn
        .prepare(
            "SELECT c.id, c.descricao, cl.nome FROM contrato c JOIN cliente cl ON cl.id = c.cliente_id
             WHERE c.estado = 'activo' ORDER BY c.id",
        )
        .map_err(es)?;
    let contratos = st
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    let mut saida = Vec::new();
    for (id, descricao, cliente_nome) in contratos {
        let c = cabecalho(conn, id)?;
        let feitos = periodos_facturados(conn, id)?;
        let (total, bloqueio) = estimar(conn, id)?;
        for p in periodos_devidos(&c.data_inicio, c.meses, &c.facturar_desde, c.data_fim.as_deref(), &h) {
            if feitos.contains(&p.inicio) {
                continue;
            }
            saida.push(AFacturar {
                contrato_id: id,
                descricao: descricao.clone(),
                cliente_nome: cliente_nome.clone(),
                estabelecimento_id: c.estabelecimento_id,
                rotulo: rotulo(&p, c.meses),
                periodo_inicio: p.inicio,
                periodo_fim: p.fim,
                total_cent: total,
                bloqueio: bloqueio.clone(),
            });
            if saida.len() >= 500 {
                break;
            }
        }
    }
    saida.sort_by(|a, b| a.periodo_inicio.cmp(&b.periodo_inicio).then(a.contrato_id.cmp(&b.contrato_id)));
    Ok(saida)
}

// ---------------------------------------------------------------- escrita

fn limpo(v: &str, campo: &str, max: usize) -> Result<String, String> {
    let t = v.trim();
    if t.is_empty() {
        return Err(format!("{campo}: campo obrigatório."));
    }
    if t.chars().count() > max {
        return Err(format!("{campo}: máximo de {max} caracteres."));
    }
    Ok(t.to_string())
}

pub fn guardar(conn: &Connection, d: &ContratoIn) -> Result<i64, String> {
    let descricao = limpo(&d.descricao, "Descrição", 120)?;
    let observacoes = d.observacoes.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    if observacoes.as_ref().map_or(false, |o| o.chars().count() > 200) {
        return Err("Observações: máximo de 200 caracteres.".into());
    }
    if !MESES_VALIDOS.contains(&d.meses) {
        return Err("Periodicidade inválida.".into());
    }
    if !data_valida(&d.data_inicio) {
        return Err("Data de início inválida.".into());
    }
    let fim = d.data_fim.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(f) = fim {
        if !data_valida(f) {
            return Err("Data de fim inválida.".into());
        }
        if f < d.data_inicio.as_str() {
            return Err("O fim do contrato não pode ser anterior ao início.".into());
        }
    }
    let desde_in = d.facturar_desde.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(s) = desde_in {
        if !data_valida(s) {
            return Err("Data \"facturar a partir de\" inválida.".into());
        }
        if s < d.data_inicio.as_str() {
            return Err("\"Facturar a partir de\" não pode ser anterior ao início do contrato.".into());
        }
    }
    if d.linhas.is_empty() {
        return Err("Adicione pelo menos um artigo ao contrato.".into());
    }
    if d.linhas.len() > 50 {
        return Err("Demasiados artigos (máximo 50).".into());
    }
    let mut vistos = HashSet::new();
    for l in &d.linhas {
        if l.quantidade_milesimos <= 0 || l.quantidade_milesimos > 1_000_000_000 {
            return Err("Quantidade inválida.".into());
        }
        if !vistos.insert(l.artigo_id) {
            return Err("O mesmo artigo aparece duas vezes.".into());
        }
        let activo: Option<bool> = conn
            .query_row("SELECT activo FROM artigo WHERE id = ?1", params![l.artigo_id], |r| r.get(0))
            .optional()
            .map_err(es)?;
        if activo != Some(true) {
            return Err("Há um artigo inexistente ou inactivo no contrato.".into());
        }
    }
    let cliente_activo: Option<bool> = conn
        .query_row("SELECT activo FROM cliente WHERE id = ?1", params![d.cliente_id], |r| r.get(0))
        .optional()
        .map_err(es)?;
    if cliente_activo != Some(true) {
        return Err("Cliente inexistente ou inactivo.".into());
    }
    let est_activo: Option<bool> = conn
        .query_row("SELECT activo FROM estabelecimento WHERE id = ?1", params![d.estabelecimento_id], |r| r.get(0))
        .optional()
        .map_err(es)?;
    if est_activo != Some(true) {
        return Err("Estabelecimento inexistente ou inactivo.".into());
    }

    let tx = conn.unchecked_transaction().map_err(es)?;
    let id = match d.id {
        Some(id) => {
            let c = cabecalho(&tx, id)?;
            if c.estado == "terminado" {
                return Err("Um contrato terminado não se altera.".into());
            }
            let n: i64 = tx
                .query_row("SELECT count(*) FROM documento WHERE contrato_id = ?1", params![id], |r| r.get(0))
                .map_err(es)?;
            if n > 0
                && (c.cliente_id != d.cliente_id
                    || c.estabelecimento_id != d.estabelecimento_id
                    || c.meses != d.meses
                    || c.data_inicio != d.data_inicio)
            {
                return Err("Depois de facturado, o contrato já não permite mudar o cliente, o estabelecimento, a periodicidade nem a data de início.".into());
            }
            let desde = desde_in.map(str::to_string).unwrap_or(c.facturar_desde);
            tx.execute(
                "UPDATE contrato SET descricao = ?1, cliente_id = ?2, estabelecimento_id = ?3, meses = ?4, data_inicio = ?5,
                     data_fim = ?6, facturar_desde = ?7, observacoes = ?8, actualizado_em = datetime('now') WHERE id = ?9",
                params![descricao, d.cliente_id, d.estabelecimento_id, d.meses, d.data_inicio, fim, desde, observacoes, id],
            )
            .map_err(es)?;
            tx.execute("DELETE FROM contrato_linha WHERE contrato_id = ?1", params![id]).map_err(es)?;
            id
        }
        None => {
            let desde = desde_in.unwrap_or(d.data_inicio.as_str());
            tx.execute(
                "INSERT INTO contrato (descricao, cliente_id, estabelecimento_id, meses, data_inicio, data_fim, facturar_desde, observacoes)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![descricao, d.cliente_id, d.estabelecimento_id, d.meses, d.data_inicio, fim, desde, observacoes],
            )
            .map_err(es)?;
            tx.last_insert_rowid()
        }
    };
    for l in &d.linhas {
        tx.execute(
            "INSERT INTO contrato_linha (contrato_id, artigo_id, quantidade_milesimos) VALUES (?1, ?2, ?3)",
            params![id, l.artigo_id, l.quantidade_milesimos],
        )
        .map_err(es)?;
    }
    tx.commit().map_err(es)?;
    Ok(id)
}

/// Suspender, retomar ou terminar. Ao retomar indica-se a data a partir da qual se volta a facturar:
/// os períodos intermédios não se facturam (evita facturar por engano o tempo suspenso).
pub fn alterar_estado(conn: &Connection, id: i64, estado: &str, retomar_de: Option<&str>) -> Result<(), String> {
    let c = cabecalho(conn, id)?;
    if c.estado == "terminado" {
        return Err("Um contrato terminado não se altera.".into());
    }
    match estado {
        "suspenso" | "terminado" => {
            if c.estado == estado {
                return Ok(());
            }
            conn.execute(
                "UPDATE contrato SET estado = ?1, actualizado_em = datetime('now') WHERE id = ?2",
                params![estado, id],
            )
            .map_err(es)?;
        }
        "activo" => {
            if c.estado == "activo" {
                return Ok(());
            }
            let r = retomar_de.map(str::trim).filter(|s| !s.is_empty()).ok_or("Indique a data a partir da qual volta a facturar.")?;
            if !data_valida(r) {
                return Err("Data inválida.".into());
            }
            let desde = if r > c.facturar_desde.as_str() { r } else { c.facturar_desde.as_str() };
            conn.execute(
                "UPDATE contrato SET estado = 'activo', facturar_desde = ?1, actualizado_em = datetime('now') WHERE id = ?2",
                params![desde, id],
            )
            .map_err(es)?;
        }
        _ => return Err("Estado inválido.".into()),
    }
    Ok(())
}

/// Emite a factura de um período devido. Só emite o que está na lista "a facturar".
pub fn emitir_periodo(
    conn: &Connection,
    utilizador_id: Option<i64>,
    contrato_id: i64,
    periodo_inicio: &str,
    serie_id: i64,
) -> Result<i64, String> {
    let c = cabecalho(conn, contrato_id)?;
    if c.estado != "activo" {
        return Err("O contrato não está activo.".into());
    }
    let h = hoje(conn)?;
    let periodo = periodos_devidos(&c.data_inicio, c.meses, &c.facturar_desde, c.data_fim.as_deref(), &h)
        .into_iter()
        .find(|p| p.inicio == periodo_inicio)
        .ok_or("Este período não está disponível para facturar.")?;
    if periodos_facturados(conn, contrato_id)?.contains(&periodo.inicio) {
        return Err("Este período já foi facturado.".into());
    }
    let serie_est: Option<i64> = conn
        .query_row("SELECT estabelecimento_id FROM serie WHERE id = ?1", params![serie_id], |r| r.get(0))
        .optional()
        .map_err(es)?;
    if serie_est != Some(c.estabelecimento_id) {
        return Err("A série escolhida não pertence ao estabelecimento do contrato.".into());
    }
    let etiqueta = format!("({})", rotulo(&periodo, c.meses));
    let mut st = conn
        .prepare("SELECT artigo_id, quantidade_milesimos FROM contrato_linha WHERE contrato_id = ?1 ORDER BY id")
        .map_err(es)?;
    let linhas = st
        .query_map(params![contrato_id], |r| {
            Ok(LinhaIn { artigo_id: r.get(0)?, quantidade_milesimos: r.get(1)?, sufixo: Some(etiqueta.clone()), desconto_bp: 0 })
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    documentos::emitir_com_origem(conn, utilizador_id, "FT", serie_id, &h, Some(c.cliente_id), &linhas, Some((contrato_id, periodo.inicio.as_str())), documentos::Operacao::default())
}

pub fn resumo_documento(conn: &Connection, id: i64) -> Result<DocumentoResumo, String> {
    documentos::obter_resumo(conn, id)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::documentos::obter as obter_doc;
    use crate::documentos::testes::base;

    fn hoje_t(c: &Connection) -> String {
        hoje(c).unwrap()
    }

    fn novo(c: &Connection, inicio: &str, meses: i32) -> ContratoIn {
        let _ = c;
        ContratoIn {
            id: None,
            cliente_id: 1,
            estabelecimento_id: 1,
            descricao: "Limpeza das instalações".into(),
            meses,
            data_inicio: inicio.into(),
            facturar_desde: None,
            data_fim: None,
            observacoes: None,
            linhas: vec![LinhaContratoIn { artigo_id: 1, quantidade_milesimos: 1000 }],
        }
    }

    #[test]
    fn aritmetica_de_datas() {
        assert_eq!(somar_meses("2026-01-31", 1).unwrap(), "2026-02-28");
        assert_eq!(somar_meses("2026-01-31", 2).unwrap(), "2026-03-31"); // sem derivar
        assert_eq!(somar_meses("2024-01-31", 1).unwrap(), "2024-02-29");
        assert_eq!(somar_meses("2026-11-15", 3).unwrap(), "2027-02-15");
        assert_eq!(somar_meses("2026-03-15", -3).unwrap(), "2025-12-15");
        assert_eq!(dia_anterior("2026-03-01").unwrap(), "2026-02-28");
        assert_eq!(dia_anterior("2026-01-01").unwrap(), "2025-12-31");
        assert_eq!(dia_anterior("2026-05-10").unwrap(), "2026-05-09");
        assert!(ler_data("2026-02-30").is_none());
        assert!(ler_data("2026-2-3").is_none());
        assert!(ler_data("lixo").is_none());
        assert_eq!(data_pt("2027-01-05"), "05/01/2027");
    }

    #[test]
    fn periodos_e_rotulos() {
        let v = periodos_devidos("2026-01-15", 1, "2026-01-15", None, "2026-03-20");
        assert_eq!(v.iter().map(|p| p.inicio.as_str()).collect::<Vec<_>>(), ["2026-01-15", "2026-02-15", "2026-03-15"]);
        assert_eq!(v[0].fim, "2026-02-14");
        assert_eq!(periodos_devidos("2026-01-15", 1, "2026-01-15", Some("2026-02-28"), "2026-03-20").len(), 2);
        assert_eq!(periodos_devidos("2026-01-15", 1, "2026-02-01", None, "2026-03-20").len(), 2);
        assert_eq!(periodos_devidos("2026-01-15", 1, "2026-01-15", None, "2026-01-14").len(), 0);
        let t = periodos_devidos("2026-01-01", 3, "2026-01-01", None, "2026-07-01");
        assert_eq!(t.iter().map(|p| p.inicio.as_str()).collect::<Vec<_>>(), ["2026-01-01", "2026-04-01", "2026-07-01"]);
        assert_eq!(t[0].fim, "2026-03-31");
        assert_eq!(rotulo(&v[0], 1), "01/2026");
        assert_eq!(rotulo(&t[0], 3), "01/01/2026 a 31/03/2026");
    }

    #[test]
    fn prepara_e_emite_periodos_uma_so_vez() {
        let c = base(true);
        let h = hoje_t(&c);
        let inicio = somar_meses(&h, -2).unwrap();
        let id = guardar(&c, &novo(&c, &inicio, 1)).unwrap();

        let pend = a_facturar(&c).unwrap();
        assert_eq!(pend.len(), 3);
        assert!(pend[0].periodo_inicio < pend[1].periodo_inicio);
        assert_eq!(pend[0].total_cent, 43890057); // 385000,50 + 14% por excesso
        assert!(pend[0].bloqueio.is_none());

        let doc = emitir_periodo(&c, None, id, &pend[0].periodo_inicio, 1).unwrap();
        let det = obter_doc(&c, doc).unwrap();
        assert_eq!(det.resumo.documento_no, "FT FT2026A/1");
        assert_eq!(det.resumo.total_cent, pend[0].total_cent);
        assert!(det.linhas[0].descricao.contains(&pend[0].rotulo), "descrição: {}", det.linhas[0].descricao);
        assert_eq!(det.resumo.data_documento, h);

        assert!(emitir_periodo(&c, None, id, &pend[0].periodo_inicio, 1).is_err()); // já facturado
        assert_eq!(a_facturar(&c).unwrap().len(), 2);
        assert!(emitir_periodo(&c, None, id, "2000-01-01", 1).is_err()); // não é um período do contrato
        assert!(emitir_periodo(&c, None, id, &pend[1].periodo_inicio, 2).is_err()); // série de outro tipo

        let r = resumo_de(&c, id).unwrap();
        assert_eq!(r.n_facturas, 1);
        assert_eq!(r.proxima.as_deref(), Some(pend[1].periodo_inicio.as_str()));
        let d = obter(&c, id).unwrap();
        assert_eq!(d.facturas.len(), 1);
        assert_eq!(d.linhas.len(), 1);
    }

    #[test]
    fn periodo_anulado_volta_a_poder_ser_facturado() {
        let c = base(true);
        let id = guardar(&c, &novo(&c, &hoje_t(&c), 1)).unwrap();
        let p = a_facturar(&c).unwrap()[0].periodo_inicio.clone();
        let doc = emitir_periodo(&c, None, id, &p, 1).unwrap();
        assert!(a_facturar(&c).unwrap().is_empty());
        crate::documentos::anular(&c, None, doc, 2, "Engano").unwrap();
        assert_eq!(a_facturar(&c).unwrap().len(), 1);
        emitir_periodo(&c, None, id, &p, 1).unwrap();
        assert!(emitir_periodo(&c, None, id, &p, 1).is_err());
    }

    #[test]
    fn contrato_facturado_trava_campos_essenciais() {
        let c = base(true);
        let h = hoje_t(&c);
        let inicio = somar_meses(&h, -1).unwrap();
        let id = guardar(&c, &novo(&c, &inicio, 1)).unwrap();
        let p = a_facturar(&c).unwrap();
        emitir_periodo(&c, None, id, &p[0].periodo_inicio, 1).unwrap();

        let mut a = novo(&c, &inicio, 3);
        a.id = Some(id);
        assert!(guardar(&c, &a).is_err()); // muda a periodicidade
        let mut b = novo(&c, &inicio, 1);
        b.id = Some(id);
        b.descricao = "Outra descrição".into();
        b.linhas = vec![LinhaContratoIn { artigo_id: 2, quantidade_milesimos: 2000 }];
        guardar(&c, &b).unwrap(); // descrição e artigos podem mudar
        assert_eq!(obter(&c, id).unwrap().resumo.descricao, "Outra descrição");
        assert_eq!(obter(&c, id).unwrap().linhas[0].codigo, "ISE1");
    }

    #[test]
    fn suspender_e_retomar_nao_factura_o_intervalo() {
        let c = base(true);
        let h = hoje_t(&c);
        let inicio = somar_meses(&h, -3).unwrap();
        let id = guardar(&c, &novo(&c, &inicio, 1)).unwrap();
        assert_eq!(a_facturar(&c).unwrap().len(), 4);
        alterar_estado(&c, id, "suspenso", None).unwrap();
        assert!(a_facturar(&c).unwrap().is_empty());
        assert!(emitir_periodo(&c, None, id, &inicio, 1).is_err());
        assert!(alterar_estado(&c, id, "activo", None).is_err()); // pede a data
        alterar_estado(&c, id, "activo", Some(&h)).unwrap();
        let p = a_facturar(&c).unwrap();
        assert!(p.iter().all(|x| x.periodo_inicio >= h));
        alterar_estado(&c, id, "terminado", None).unwrap();
        assert!(a_facturar(&c).unwrap().is_empty());
        assert!(alterar_estado(&c, id, "activo", Some(&h)).is_err());
        assert!(guardar(&c, &ContratoIn { id: Some(id), ..novo(&c, &inicio, 1) }).is_err());
    }

    #[test]
    fn data_de_fim_e_facturar_desde() {
        let c = base(true);
        let h = hoje_t(&c);
        let inicio = somar_meses(&h, -3).unwrap();
        let mut a = novo(&c, &inicio, 1);
        a.data_fim = Some(somar_meses(&inicio, 1).unwrap());
        guardar(&c, &a).unwrap();
        assert_eq!(a_facturar(&c).unwrap().len(), 2); // meses 0 e 1; o resto passa do fim
        let mut b = novo(&c, &inicio, 1);
        b.facturar_desde = Some(somar_meses(&h, -1).unwrap());
        guardar(&c, &b).unwrap();
        assert_eq!(a_facturar(&c).unwrap().len(), 2 + 2);
    }

    #[test]
    fn validacoes() {
        let c = base(true);
        let h = hoje_t(&c);
        let mut a = novo(&c, &h, 5);
        assert!(guardar(&c, &a).is_err()); // periodicidade
        a = novo(&c, "2026-02-30", 1);
        assert!(guardar(&c, &a).is_err()); // data
        a = novo(&c, &h, 1);
        a.linhas.clear();
        assert!(guardar(&c, &a).is_err()); // sem artigos
        a = novo(&c, &h, 1);
        a.linhas.push(LinhaContratoIn { artigo_id: 1, quantidade_milesimos: 1000 });
        assert!(guardar(&c, &a).is_err()); // artigo repetido
        a = novo(&c, &h, 1);
        a.linhas[0].artigo_id = 99;
        assert!(guardar(&c, &a).is_err()); // artigo inexistente
        a = novo(&c, &h, 1);
        a.cliente_id = 99;
        assert!(guardar(&c, &a).is_err()); // cliente inexistente
        a = novo(&c, &h, 1);
        a.data_fim = Some("2000-01-01".into());
        assert!(guardar(&c, &a).is_err()); // fim antes do início
        a = novo(&c, &h, 1);
        a.descricao = "   ".into();
        assert!(guardar(&c, &a).is_err());
        let n: i64 = c.query_row("SELECT count(*) FROM contrato", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn artigo_inactivo_bloqueia_a_facturacao() {
        let c = base(true);
        let h = hoje_t(&c);
        let id = guardar(&c, &novo(&c, &h, 1)).unwrap();
        c.execute("UPDATE artigo SET activo = 0 WHERE id = 1", []).unwrap();
        let p = a_facturar(&c).unwrap();
        assert!(p[0].bloqueio.as_deref().unwrap().contains("inactivo"));
        assert!(emitir_periodo(&c, None, id, &p[0].periodo_inicio, 1).is_err());
        let n: i64 = c.query_row("SELECT count(*) FROM documento", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn serie_de_outro_estabelecimento_e_recusada() {
        let c = base(true);
        c.execute("INSERT INTO estabelecimento (nome, morada) VALUES ('Escritório 2', 'Rua 2')", []).unwrap();
        c.execute("INSERT INTO serie (estabelecimento_id, tipo_documento, codigo, ano) VALUES (2, 'FT', 'FT2026B', CAST(strftime('%Y', 'now', '+1 hour') AS INTEGER))", []).unwrap();
        let h = hoje_t(&c);
        let id = guardar(&c, &novo(&c, &h, 1)).unwrap();
        let p = a_facturar(&c).unwrap();
        let serie_outra: i64 = c.query_row("SELECT id FROM serie WHERE codigo = 'FT2026B'", [], |r| r.get(0)).unwrap();
        assert!(emitir_periodo(&c, None, id, &p[0].periodo_inicio, serie_outra).is_err());
        emitir_periodo(&c, None, id, &p[0].periodo_inicio, 1).unwrap();
    }
}

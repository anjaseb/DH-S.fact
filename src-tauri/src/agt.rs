//! Passos 9 e 12: ligação à AGT (facturação electrónica): envio dos documentos e recibos, estado de
//! validação e pedido de séries.
//!
//! Fonte: a documentação oficial da AGT (Portal do Parceiro / Quiosque AGT, "Facturação Electrónica").
//!
//! Como funciona:
//! - cada documento e cada recibo emitido tem uma linha na tabela `envio` (criada por gatilhos);
//! - "Enviar" monta um pedido por linha (`registarFactura`, um documento por pedido), envia-o com
//!   autenticação Basic, e a AGT devolve um `requestID`: a validação é diferida. O estado vê-se depois
//!   com `obterEstado`: pendente -> enviado -> validado ou rejeitado;
//! - sem ligação ou com erro do servidor, a linha fica pendente e repete-se mais tarde;
//! - as séries pedem-se à AGT (`solicitarSerie`): é a AGT que atribui o código e a gama de números;
//! - a base de dados nunca fica bloqueada durante o pedido HTTP: o trabalho faz-se em três fases
//!   (preparar com a base, enviar sem a base, registar com a base).
//!
//! O que a documentação oficial não esclarece, e foi escolhido com o melhor critério, está marcado
//! `A CONFIRMAR` e listado em `docs/homologacao.md`. O programa NÃO envia nada sem a pessoa configurar
//! o endereço, o utilizador e a senha da AGT, e a assinatura do software.

use crate::assinatura;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rsa::RsaPrivateKey;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Map, Number, Value};
use std::sync::atomic::{AtomicBool, Ordering};

fn es(e: rusqlite::Error) -> String {
    e.to_string()
}

/// Versão do esquema dos pedidos (a documentação mostra "2.0").
pub const ESQUEMA: &str = "2.0";
/// Endereços base oficiais; cada serviço é o endereço base + "/" + nome do serviço.
pub const BASE_HOMOLOGACAO: &str = "https://sifphml.minfin.gov.ao/sigt/fe/v1";
pub const BASE_PRODUCAO: &str = "https://sifp.minfin.gov.ao/sigt/fe/v1";
const SERVICO_REGISTAR: &str = "registarFactura";
const SERVICO_ESTADO: &str = "obterEstado";
const SERVICO_SERIE: &str = "solicitarSerie";
const SERVICO_LISTAR: &str = "listarSeries";
/// Pedidos por lote (cada ronda de "Enviar" faz vários lotes, ver cmds.rs).
pub const LOTE: i64 = 20;
/// Tipos de documento que o DH s.fact emite (e para os quais se pedem séries).
pub const TIPOS_SERIE: [&str; 5] = ["FT", "FR", "FA", "NC", "RG"];

const CHAVE_AMBIENTE: &str = "agt_ambiente";
const CHAVE_URL: &str = "agt_url";
const CHAVE_UTILIZADOR: &str = "agt_utilizador";
const CHAVE_SENHA: &str = "agt_senha";
const CHAVE_SOFTWARE: &str = "agt_software";
const CHAVE_AUTOMATICO: &str = "agt_automatico";

// ---------------------------------------------------------------- configuração

fn config(conn: &Connection, chave: &str) -> Result<Option<String>, String> {
    conn.query_row("SELECT valor FROM configuracao WHERE chave = ?1", params![chave], |r| r.get(0))
        .optional()
        .map_err(es)
}

fn gravar(conn: &Connection, chave: &str, valor: Option<&str>) -> Result<(), String> {
    match valor {
        Some(v) => conn
            .execute(
                "INSERT INTO configuracao (chave, valor) VALUES (?1, ?2)
                 ON CONFLICT(chave) DO UPDATE SET valor = excluded.valor",
                params![chave, v],
            )
            .map_err(es)?,
        None => conn.execute("DELETE FROM configuracao WHERE chave = ?1", params![chave]).map_err(es)?,
    };
    Ok(())
}

/// Aceita https (ou http só para este computador, para testes) e tira a barra final.
pub fn validar_url(url: &str) -> Result<String, String> {
    let u = url.trim().trim_end_matches('/').to_string();
    let https = u.starts_with("https://");
    let local = u.starts_with("http://localhost") || u.starts_with("http://127.0.0.1");
    if u.len() < 12 || u.len() > 300 || !(https || local) || u.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Endereço inválido: tem de começar por https:// e não pode ter espaços.".into());
    }
    Ok(u)
}

/// Guarda o ambiente ("homologacao" ou "producao"), o endereço base, se o envio é automático e as
/// credenciais da AGT (autenticação Basic). Uma senha vazia mantém a que já estava guardada.
pub fn guardar_ligacao(
    conn: &Connection,
    ambiente: &str,
    url: &str,
    automatico: bool,
    utilizador: &str,
    senha: Option<&str>,
) -> Result<(), String> {
    if ambiente != "homologacao" && ambiente != "producao" {
        return Err("Escolha o ambiente: homologação ou produção.".into());
    }
    let u = validar_url(url)?;
    let user = utilizador.trim();
    if user.is_empty() || user.chars().count() > 100 || user.chars().any(|c| c.is_control() || c == ':') {
        return Err("Utilizador da AGT inválido (não pode ficar vazio nem ter dois pontos).".into());
    }
    let nova = senha.filter(|s| !s.is_empty());
    if let Some(s) = nova {
        if s.chars().count() > 200 || s.chars().any(|c| c.is_control()) {
            return Err("Senha da AGT inválida.".into());
        }
    }
    if nova.is_none() && config(conn, CHAVE_SENHA)?.is_none() {
        return Err("Indique a senha da AGT.".into());
    }
    gravar(conn, CHAVE_AMBIENTE, Some(ambiente))?;
    gravar(conn, CHAVE_URL, Some(u.as_str()))?;
    gravar(conn, CHAVE_AUTOMATICO, Some(if automatico { "1" } else { "0" }))?;
    gravar(conn, CHAVE_UTILIZADOR, Some(user))?;
    if let Some(s) = nova {
        gravar(conn, CHAVE_SENHA, Some(s))?;
    }
    Ok(())
}

/// Utilizador e senha da AGT, para a autenticação Basic.
pub fn credenciais(conn: &Connection) -> Result<(String, String), String> {
    let u = config(conn, CHAVE_UTILIZADOR)?;
    let s = config(conn, CHAVE_SENHA)?;
    match (u, s) {
        (Some(u), Some(s)) => Ok((u, s)),
        _ => Err("Falta o utilizador e a senha da AGT (Definições).".to_string()),
    }
}

#[derive(Serialize, Clone, Debug)]
pub struct InfoSoftware {
    pub produto: String,
    pub versao: String,
    pub validacao: String,
}

/// Lê o ficheiro criado por `ferramentas/assinar-software.mjs` e confirma que a assinatura corresponde
/// aos dados. O `softwareInfoDetail` tem só productId, productVersion e softwareValidationNumber, como
/// na documentação da AGT. Devolve o objecto a enviar e um resumo.
fn info_de(v: &Value) -> Result<(Value, InfoSoftware), String> {
    let erro = || "Ficheiro da assinatura do software incompleto (faltam softwareInfoDetail ou jwsSoftwareSignature).".to_string();
    let detalhe = v.get("softwareInfoDetail").and_then(Value::as_object).ok_or_else(erro)?;
    let jws = v.get("jwsSoftwareSignature").and_then(Value::as_str).ok_or_else(erro)?;
    let texto = |k: &str| -> Result<String, String> {
        detalhe
            .get(k)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .ok_or_else(|| format!("softwareInfoDetail sem {}.", k))
    };
    let produto = texto("productId")?;
    let versao = texto("productVersion")?;
    let validacao = texto("softwareValidationNumber")?;
    if detalhe.len() != 3 {
        return Err("O softwareInfoDetail tem campos que a AGT não define (só productId, productVersion e softwareValidationNumber). Gere o ficheiro de novo com a ferramenta actualizada.".into());
    }
    let partes: Vec<&str> = jws.split('.').collect();
    if partes.len() != 3 {
        return Err("jwsSoftwareSignature inválida: esperam-se 3 partes.".into());
    }
    let corpo = URL_SAFE_NO_PAD
        .decode(partes[1])
        .map_err(|_| "jwsSoftwareSignature inválida.".to_string())?;
    let assinado: Value = serde_json::from_slice(&corpo).map_err(|_| "jwsSoftwareSignature inválida.".to_string())?;
    if assinado != Value::Object(detalhe.clone()) {
        return Err("A assinatura não corresponde aos dados do software (softwareInfoDetail). Gere o ficheiro de novo.".into());
    }
    let objecto = json!({ "softwareInfoDetail": Value::Object(detalhe.clone()), "jwsSoftwareSignature": jws });
    Ok((objecto, InfoSoftware { produto, versao, validacao }))
}

/// Assinatura incluída no instalador (ver `build.rs`); vazia se não houver. Os testes ignoram-na.
fn embutida() -> &'static str {
    if cfg!(test) {
        return "";
    }
    // o PowerShell e o Bloco de Notas podem juntar uma marca BOM no início
    include_str!(concat!(env!("OUT_DIR"), "/software-assinado.json")).trim_start_matches('\u{feff}').trim()
}

/// Número de certificação que vem no instalador; nunca no modo de experiência.
pub(crate) fn numero_embutido() -> Option<String> {
    if crate::modo::experiencia() {
        return None;
    }
    let v: Value = serde_json::from_str(embutida()).ok()?;
    info_de(&v).ok().map(|(_, i)| i.validacao)
}

fn ler_software(conn: &Connection) -> Result<Option<(Value, InfoSoftware)>, String> {
    // A do instalador tem prioridade sobre a importada à mão.
    let guardada = match embutida() {
        "" => config(conn, CHAVE_SOFTWARE)?,
        s => Some(s.to_string()),
    };
    match guardada {
        None => Ok(None),
        Some(texto) => {
            let v: Value = serde_json::from_str(&texto)
                .map_err(|_| "A assinatura do software guardada está corrompida: importe-a de novo.".to_string())?;
            Ok(Some(info_de(&v)?))
        }
    }
}

/// Importa a assinatura do software. A versão do programa tem de ser a da assinatura.
pub fn importar_software(conn: &Connection, texto: &str, versao_programa: &str) -> Result<InfoSoftware, String> {
    let v: Value = serde_json::from_str(texto.trim()).map_err(|_| {
        "O texto não é um JSON válido. Use o ficheiro criado por ferramentas/assinar-software.mjs.".to_string()
    })?;
    let (objecto, info) = info_de(&v)?;
    if info.versao != versao_programa {
        return Err(format!(
            "A assinatura é da versão {} e o programa é a versão {}. Gere a assinatura da versão {} com ferramentas/assinar-software.mjs.",
            info.versao, versao_programa, versao_programa
        ));
    }
    gravar(conn, CHAVE_SOFTWARE, Some(objecto.to_string().as_str()))?;
    Ok(info)
}

/// O que impede o envio, por ordem. Vazio quer dizer pronto.
pub fn problemas(conn: &Connection, versao_programa: &str) -> Result<Vec<String>, String> {
    let mut p: Vec<String> = Vec::new();
    if config(conn, CHAVE_URL)?.is_none() || config(conn, CHAVE_AMBIENTE)?.is_none() {
        p.push("Falta configurar a ligação à AGT (Definições).".to_string());
    }
    if config(conn, CHAVE_UTILIZADOR)?.is_none() || config(conn, CHAVE_SENHA)?.is_none() {
        p.push("Falta o utilizador e a senha da AGT (Definições). A AGT dá-os ao produtor do software por pedido.".to_string());
    }
    match ler_software(conn) {
        Ok(None) => p.push("Falta importar a assinatura do software (Definições).".to_string()),
        Ok(Some((_, i))) => {
            if i.versao != versao_programa {
                p.push(format!(
                    "A assinatura do software é da versão {} e o programa é a {}: gere uma assinatura nova e importe-a.",
                    i.versao, versao_programa
                ));
            }
        }
        Err(e) => p.push(e),
    }
    let chave: i64 = conn
        .query_row("SELECT count(*) FROM chave_contribuinte WHERE activa = 1", [], |r| r.get(0))
        .map_err(es)?;
    if chave == 0 {
        p.push("Falta a chave de assinatura do contribuinte (Definições).".to_string());
    } else if crate::emissao::chave_e_local(conn)? {
        p.push("A chave activa foi criada pelo programa: importe a chave do Portal do Contribuinte (Definições).".to_string());
    }
    Ok(p)
}

#[derive(Serialize)]
pub struct EstadoAgt {
    pub ambiente: Option<String>,
    pub url: Option<String>,
    pub automatico: bool,
    pub utilizador: Option<String>,
    pub tem_senha: bool,
    pub software: Option<InfoSoftware>,
    /// A assinatura veio no instalador: o cliente não a vê nem a importa.
    pub software_embutido: bool,
    pub problemas: Vec<String>,
    pub pronto: bool,
    pub pendentes: i64,
    pub enviados: i64,
    pub validados: i64,
    pub rejeitados: i64,
    /// Pendentes há mais de 24 horas: a AGT considera-os válidos "com penalização".
    pub atrasados: i64,
    pub base_homologacao: String,
    pub base_producao: String,
}

fn contar(conn: &Connection, estado: &str) -> Result<i64, String> {
    conn.query_row("SELECT count(*) FROM envio WHERE estado = ?1", params![estado], |r| r.get(0))
        .map_err(es)
}

pub fn estado(conn: &Connection, versao_programa: &str) -> Result<EstadoAgt, String> {
    let problemas = problemas(conn, versao_programa)?;
    let software = match ler_software(conn) {
        Ok(Some((_, i))) => Some(i),
        _ => None,
    };
    let atrasados: i64 = conn
        .query_row(
            "SELECT count(*) FROM envio WHERE estado = 'pendente' AND criado_em < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-24 hours')",
            [],
            |r| r.get(0),
        )
        .map_err(es)?;
    Ok(EstadoAgt {
        ambiente: config(conn, CHAVE_AMBIENTE)?,
        url: config(conn, CHAVE_URL)?,
        automatico: config(conn, CHAVE_AUTOMATICO)?.as_deref() == Some("1"),
        utilizador: config(conn, CHAVE_UTILIZADOR)?,
        tem_senha: config(conn, CHAVE_SENHA)?.is_some(),
        software,
        software_embutido: !embutida().is_empty(),
        pronto: problemas.is_empty(),
        problemas,
        pendentes: contar(conn, "pendente")?,
        enviados: contar(conn, "enviado")?,
        validados: contar(conn, "validado")?,
        rejeitados: contar(conn, "rejeitado")?,
        atrasados,
        base_homologacao: BASE_HOMOLOGACAO.to_string(),
        base_producao: BASE_PRODUCAO.to_string(),
    })
}

// ---------------------------------------------------------------- documentos

fn num(c: i64) -> Value {
    assinatura::valor(c)
}

fn qtd_json(milesimos: i64) -> Value {
    if milesimos % 1000 == 0 {
        Value::from(milesimos / 1000)
    } else {
        Number::from_f64(milesimos as f64 / 1000.0).map(Value::Number).unwrap_or(Value::Null)
    }
}

fn pct_json(bp: i64) -> Value {
    if bp % 100 == 0 {
        Value::from(bp / 100)
    } else {
        Number::from_f64(bp as f64 / 100.0).map(Value::Number).unwrap_or(Value::Null)
    }
}

const SQL_DOC: &str = "SELECT d.tipo, d.documento_no, d.data_documento, d.data_registo, d.cliente_nome, d.cliente_nif, d.cliente_pais,
        d.total_sem_iva_cent, d.total_iva_cent, d.total_cent, d.jws,
        (SELECT r.documento_no FROM documento r WHERE r.id = d.referencia_id), d.motivo
    FROM documento d WHERE d.id = ?1";

const SQL_LINHAS: &str = "SELECT numero_linha, codigo, descricao, unidade, quantidade_milesimos, preco_unit_cent,
        valor_linha_cent, taxa_iva_bp, codigo_iva, codigo_isencao, tipo_operacao,
        COALESCE(preco_base_cent, preco_unit_cent), desconto_cent, iva_linha_cent
    FROM documento_linha WHERE documento_id = ?1 ORDER BY numero_linha";

const SQL_REC: &str = "SELECT documento_no, data_documento, data_registo, cliente_nome, cliente_nif, cliente_pais, total_cent, jws
    FROM recibo WHERE id = ?1";

const SQL_ITENS: &str = "SELECT i.documento_no, d.data_documento, i.valor_cent, d.total_sem_iva_cent, d.total_cent
    FROM recibo_item i JOIN documento d ON d.id = i.documento_id
    WHERE i.recibo_id = ?1 ORDER BY i.id";

/// O documento, com os campos da documentação oficial (registarFactura > document).
/// Cada linha leva `operationType`, `unitPriceBase` e só um de `debitAmount`/`creditAmount`
/// (débito nas notas de crédito). A nota de crédito leva `referenceInfo` em cada linha.
/// A CONFIRMAR: `referenceInfo` por linha (a documentação não o mostra num exemplo).
pub fn json_documento(conn: &Connection, id: i64) -> Result<Value, String> {
    let (mut cab, totais, tipo, data, referencia, motivo) = conn
        .query_row(SQL_DOC, params![id], |r| {
            let tipo: String = r.get(0)?;
            let data: String = r.get(2)?;
            let referencia: Option<String> = r.get(11)?;
            let motivo: Option<String> = r.get(12)?;
            let mut m = Map::new();
            m.insert("documentNo".to_string(), Value::from(r.get::<_, String>(1)?));
            m.insert("documentStatus".to_string(), Value::from("N"));
            m.insert("jwsDocumentSignature".to_string(), Value::from(r.get::<_, String>(10)?));
            m.insert("documentDate".to_string(), Value::from(data.clone()));
            m.insert("documentType".to_string(), Value::from(tipo.clone()));
            m.insert("systemEntryDate".to_string(), Value::from(r.get::<_, String>(3)?));
            m.insert("customerTaxID".to_string(), Value::from(r.get::<_, String>(5)?));
            m.insert("customerCountry".to_string(), Value::from(r.get::<_, String>(6)?));
            m.insert("companyName".to_string(), Value::from(r.get::<_, String>(4)?));
            let mut t = Map::new();
            t.insert("taxPayable".to_string(), num(r.get(8)?));
            t.insert("netTotal".to_string(), num(r.get(7)?));
            t.insert("grossTotal".to_string(), num(r.get(9)?));
            Ok((m, t, tipo, data, referencia, motivo))
        })
        .map_err(|_| "Documento não encontrado.".to_string())?;
    let nc = tipo == "NC";
    let chave_valor = if nc { "debitAmount" } else { "creditAmount" };
    let mut st = conn.prepare(SQL_LINHAS).map_err(es)?;
    let linhas = st
        .query_map(params![id], |r| {
            let taxa_bp: i64 = r.get(7)?;
            let preco: i64 = r.get(5)?;
            let mut l = Map::new();
            l.insert("lineNumber".to_string(), Value::from(r.get::<_, i64>(0)?));
            l.insert("operationType".to_string(), Value::from(r.get::<_, String>(10)?));
            l.insert("productCode".to_string(), Value::from(r.get::<_, String>(1)?));
            l.insert("productDescription".to_string(), Value::from(r.get::<_, String>(2)?));
            l.insert("quantity".to_string(), qtd_json(r.get(4)?));
            l.insert("unitOfMeasure".to_string(), Value::from(r.get::<_, String>(3)?));
            l.insert("unitPrice".to_string(), num(preco));
            l.insert("unitPriceBase".to_string(), num(r.get(11)?));
            // settlementAmount é obrigatório em todas as linhas (0 quando não há desconto).
            // A CONFIRMAR na homologação: unitPriceBase antes do desconto.
            l.insert("settlementAmount".to_string(), num(r.get(12)?));
            if nc {
                if let Some(rf) = &referencia {
                    let mut refm = Map::new();
                    refm.insert("reference".to_string(), Value::from(rf.clone()));
                    if let Some(mt) = &motivo {
                        refm.insert("reason".to_string(), Value::from(mt.chars().take(60).collect::<String>()));
                    }
                    l.insert("referenceInfo".to_string(), Value::Object(refm));
                }
            }
            l.insert(chave_valor.to_string(), num(r.get(6)?));
            let mut imposto = Map::new();
            imposto.insert("taxType".to_string(), Value::from("IVA"));
            imposto.insert("taxCountryRegion".to_string(), Value::from("AO"));
            imposto.insert("taxCode".to_string(), Value::from(r.get::<_, String>(8)?));
            imposto.insert("taxPercentage".to_string(), pct_json(taxa_bp));
            // Imposto da linha, já arredondado por excesso na emissão: a soma tem de dar o taxPayable.
            imposto.insert("taxContribution".to_string(), num(r.get(13)?));
            if taxa_bp == 0 {
                if let Some(co) = r.get::<_, Option<String>>(9)? {
                    imposto.insert("taxExemptionCode".to_string(), Value::from(co));
                }
            }
            l.insert("taxes".to_string(), Value::Array(vec![Value::Object(imposto)]));
            Ok(Value::Object(l))
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    let _ = data;
    let rejeitado: Option<String> = conn
        .query_row("SELECT rejeitado_no FROM correccao WHERE documento_id = ?1", params![id], |r| r.get(0))
        .optional()
        .map_err(es)?;
    if let Some(no) = rejeitado {
        cab.insert("documentStatus".to_string(), Value::from("C"));
        cab.insert("rejectedDocumentNo".to_string(), Value::from(no));
    }
    cab.insert("lines".to_string(), Value::Array(linhas));
    if let Some((tipo_ret, valor)) = crate::retencao::de(conn, id)? {
        let mut w = Map::new();
        w.insert("withholdingTaxType".to_string(), Value::from(tipo_ret.clone()));
        w.insert("withholdingTaxDescription".to_string(), Value::from(crate::retencao::descricao(&tipo_ret)));
        w.insert("withholdingTaxAmount".to_string(), num(valor));
        cab.insert("withholdingTaxList".to_string(), Value::Array(vec![Value::Object(w)]));
    }
    cab.insert("documentTotals".to_string(), Value::Object(totais));
    Ok(Value::Object(cab))
}

/// Parte sem IVA de um valor pago, na proporção do documento regularizado.
pub(crate) fn parte_sem_iva(valor: i64, sem_iva: i64, total: i64) -> i64 {
    if total <= 0 {
        return valor;
    }
    ((valor as i128 * sem_iva as i128 + total as i128 / 2) / total as i128) as i64
}

/// O recibo (RG): sem `lines`, com `paymentReceipt.sourceDocuments` (um item por documento regularizado).
/// Um recibo estornado segue como N (a AGT só admite N e C); o ecrã de envios avisa do estorno.
/// A CONFIRMAR: a documentação nomeia `sourceDocuments`, `sourceDocumentID`, `OriginatingON`,
/// `documentDate` e `creditAmount`, mas não mostra um exemplo completo.
pub fn json_recibo(conn: &Connection, id: i64) -> Result<Value, String> {
    let (mut cab, total) = conn
        .query_row(SQL_REC, params![id], |r| {
            let total: i64 = r.get(6)?;
            let mut m = Map::new();
            m.insert("documentNo".to_string(), Value::from(r.get::<_, String>(0)?));
            m.insert("documentStatus".to_string(), Value::from("N"));
            m.insert("jwsDocumentSignature".to_string(), Value::from(r.get::<_, String>(7)?));
            m.insert("documentDate".to_string(), Value::from(r.get::<_, String>(1)?));
            m.insert("documentType".to_string(), Value::from("RG"));
            m.insert("systemEntryDate".to_string(), Value::from(r.get::<_, String>(2)?));
            m.insert("customerTaxID".to_string(), Value::from(r.get::<_, String>(4)?));
            m.insert("customerCountry".to_string(), Value::from(r.get::<_, String>(5)?));
            m.insert("companyName".to_string(), Value::from(r.get::<_, String>(3)?));
            Ok((m, total))
        })
        .map_err(|_| "Recibo não encontrado.".to_string())?;
    let mut st = conn.prepare(SQL_ITENS).map_err(es)?;
    let origens = st
        .query_map(params![id], |r| {
            let mut origem = Map::new();
            origem.insert("OriginatingON".to_string(), Value::from(r.get::<_, String>(0)?));
            origem.insert("documentDate".to_string(), Value::from(r.get::<_, String>(1)?));
            let valor: i64 = r.get(2)?;
            Ok((origem, parte_sem_iva(valor, r.get(3)?, r.get(4)?)))
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    let liquido: i64 = origens.iter().map(|(_, v)| *v).sum();
    let documentos: Vec<Value> = origens
        .into_iter()
        .enumerate()
        .map(|(i, (origem, valor))| {
            let mut item = Map::new();
            item.insert("lineNo".to_string(), Value::from((i + 1) as i64));
            item.insert("sourceDocumentID".to_string(), Value::Object(origem));
            item.insert("creditAmount".to_string(), num(valor));
            Value::Object(item)
        })
        .collect();
    let mut recibo = Map::new();
    recibo.insert("sourceDocuments".to_string(), Value::Array(documentos));
    cab.insert("paymentReceipt".to_string(), Value::Object(recibo));
    // Retenções do recibo. O programa não pergunta o tipo: assume-se Imposto Industrial (II); o cativo é "IVA".
    // A CONFIRMAR na homologação: a AGT aceitar withholdingTaxList num recibo (RG).
    let retencao: Option<(i64, i64)> = conn
        .query_row("SELECT retido_cent, cativo_cent FROM recibo_retencao WHERE recibo_id = ?1", params![id], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .optional()
        .map_err(es)?;
    if let Some((retido, cativo)) = retencao {
        let lista: Vec<Value> = [("II", "Retenção na fonte", retido), ("IVA", "IVA cativo", cativo)]
            .into_iter()
            .filter(|(_, _, valor)| *valor > 0)
            .map(|(tipo, descricao, valor)| {
                let mut w = Map::new();
                w.insert("withholdingTaxType".to_string(), Value::from(tipo));
                w.insert("withholdingTaxDescription".to_string(), Value::from(descricao));
                w.insert("withholdingTaxAmount".to_string(), num(valor));
                Value::Object(w)
            })
            .collect();
        if !lista.is_empty() {
            cab.insert("withholdingTaxList".to_string(), Value::Array(lista));
        }
    }
    let mut totais = Map::new();
    totais.insert("taxPayable".to_string(), num(total - liquido));
    totais.insert("netTotal".to_string(), num(liquido));
    totais.insert("grossTotal".to_string(), num(total));
    cab.insert("documentTotals".to_string(), Value::Object(totais));
    Ok(Value::Object(cab))
}

// ---------------------------------------------------------------- pedidos

pub struct Contexto<'a> {
    pub nif: &'a str,
    pub software: &'a Value,
    pub chave: &'a RsaPrivateKey,
}

/// Assina o documento ou recibo no momento do envio, com a chave activa e os valores que vão no pedido:
/// a chave pode ter sido trocada ou revogada depois da emissão, e os recibos antigos foram assinados
/// com imposto 0. RS256 é determinística: sem mudanças, o resultado é igual ao que está gravado.
fn assinar_no_envio(ctx: &Contexto, mut documento: Value) -> Result<Value, String> {
    let assinado = json!({
        "documentNo": documento["documentNo"],
        "taxRegistrationNumber": ctx.nif,
        "documentType": documento["documentType"],
        "documentDate": documento["documentDate"],
        "customerTaxID": documento["customerTaxID"],
        "customerCountry": documento["customerCountry"],
        "companyName": documento["companyName"],
        "documentTotals": documento["documentTotals"]
    });
    documento["jwsDocumentSignature"] = Value::from(assinatura::assinar_jws(&assinado, ctx.chave)?);
    Ok(documento)
}

/// `registarFactura`: o pedido não leva `jwsSignature` próprio; cada documento leva a sua
/// `jwsDocumentSignature` e o software a sua `jwsSoftwareSignature`. Máximo oficial de 30 documentos
/// por pedido; o DH s.fact envia um de cada vez.
pub fn montar_pedido(ctx: &Contexto, documento: Value, uuid: &str, agora: &str) -> Value {
    json!({
        "schemaVersion": ESQUEMA,
        "submissionUUID": uuid,
        "taxRegistrationNumber": ctx.nif,
        "submissionTimeStamp": agora,
        "softwareInfo": ctx.software,
        "numberOfEntries": 1,
        "documents": [documento]
    })
}

/// `obterEstado`: o `jwsSignature` assina taxRegistrationNumber e requestID.
pub fn montar_consulta(ctx: &Contexto, uuid: &str, agora: &str, request_id: &str) -> Result<Value, String> {
    let assinado = json!({ "taxRegistrationNumber": ctx.nif, "requestID": request_id });
    let jws = assinatura::assinar_jws(&assinado, ctx.chave)?;
    Ok(json!({
        "schemaVersion": ESQUEMA,
        "submissionUUID": uuid,
        "taxRegistrationNumber": ctx.nif,
        "submissionTimeStamp": agora,
        "softwareInfo": ctx.software,
        "requestID": request_id,
        "jwsSignature": jws
    }))
}

/// `solicitarSerie` (série do regime normal): o `jwsSignature` assina taxRegistrationNumber,
/// establishmentNumber, seriesYear e documentType, por esta ordem.
/// A CONFIRMAR: `seriesYear` vai como número (a tabela diz integer; os exemplos usam texto).
pub fn montar_pedido_serie(ctx: &Contexto, agora: &str, ano: i64, tipo: &str, estabelecimento: &str) -> Result<Value, String> {
    let assinado = json!({
        "taxRegistrationNumber": ctx.nif,
        "establishmentNumber": estabelecimento,
        "seriesYear": ano,
        "documentType": tipo
    });
    let jws = assinatura::assinar_jws(&assinado, ctx.chave)?;
    Ok(json!({
        "schemaVersion": ESQUEMA,
        "submissionUUID": uuid_v4(),
        "taxRegistrationNumber": ctx.nif,
        "submissionTimeStamp": agora,
        "softwareInfo": ctx.software,
        "seriesYear": ano,
        "documentType": tipo,
        "establishmentNumber": estabelecimento,
        "seriesContingencyIndicator": "N",
        "jwsSignature": jws
    }))
}

/// `listarSeries`, sem filtros.
/// O `jwsSignature` assina só o taxRegistrationNumber ("Payload assinatura Listar Serie").
pub fn montar_lista_series(ctx: &Contexto, uuid: &str, agora: &str) -> Result<Value, String> {
    let jws = assinatura::assinar_jws(&json!({ "taxRegistrationNumber": ctx.nif }), ctx.chave)?;
    Ok(json!({
        "schemaVersion": ESQUEMA,
        "submissionUUID": uuid,
        "taxRegistrationNumber": ctx.nif,
        "submissionTimeStamp": agora,
        "softwareInfo": ctx.software,
        "jwsSignature": jws
    }))
}

#[derive(Serialize, Debug)]
pub struct SerieAgt {
    pub codigo: String,
    pub tipo: String,
    pub ano: String,
    pub estado: String,
    pub criada_em: String,
    pub metodo: String,
}

/// Lê o `seriesInfo` da resposta. Campos que não venham ficam vazios.
pub fn interpretar_lista_series(r: &RespostaHttp) -> Result<Vec<SerieAgt>, String> {
    let corpo: Option<Value> = serde_json::from_str(&r.corpo).ok();
    if !(200..=299).contains(&r.estado) {
        return Err(format!("A AGT respondeu {}. {}", r.estado, resumo_corpo(&corpo, &r.corpo)));
    }
    let v = corpo.ok_or_else(|| "Resposta inesperada da AGT (não é JSON).".to_string())?;
    let erros = erros_de(&v);
    if !erros.is_empty() {
        return Err(cortar(&erros.join("; ")));
    }
    let lista = v
        .get("seriesInfo")
        // o exemplo de resposta da AGT escreve "seriresInfo"
        .or_else(|| v.get("seriresInfo"))
        .and_then(Value::as_array)
        .ok_or_else(|| "Resposta da AGT sem a lista de séries.".to_string())?;
    Ok(lista
        .iter()
        .map(|s| {
            let c = |k: &str| texto_ou_numero(s.get(k)).unwrap_or_default();
            SerieAgt {
                codigo: c("seriesCode"),
                tipo: c("documentType"),
                ano: c("seriesYear"),
                estado: c("seriesStatus"),
                criada_em: c("seriesCreationDate"),
                metodo: c("invoicingMethod"),
            }
        })
        .collect())
}

/// Devolve o endereço do serviço e o corpo do pedido.
pub fn preparar_lista_series(conn: &Connection, versao_programa: &str) -> Result<(String, String), String> {
    let (base, nif, software, agora, chave) = contexto_dados(conn, versao_programa)?;
    let ctx = Contexto { nif: &nif, software: &software, chave: &chave };
    let pedido = montar_lista_series(&ctx, &uuid_v4(), &agora)?;
    Ok((format!("{}/{}", base, SERVICO_LISTAR), pedido.to_string()))
}

/// Identificador aleatório (UUID versão 4) de cada pedido.
pub fn uuid_v4() -> String {
    use argon2::password_hash::rand_core::{OsRng, RngCore};
    let mut b = [0u8; 16];
    OsRng.fill_bytes(&mut b);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{:02x}", x)).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

// ---------------------------------------------------------------- respostas

pub struct RespostaHttp {
    pub estado: u16,
    pub corpo: String,
}

#[derive(Debug, PartialEq)]
pub enum ResultadoEnvio {
    /// Aceite para processamento, com o `requestID` devolvido pela AGT.
    Aceite(String),
    /// A AGT recusou o pedido (HTTP 400 com lista de erros): não adianta repetir sem mudar alguma coisa.
    Rejeitado(String),
    /// Falha passageira (sem ligação, servidor, autenticação, limite de pedidos): repete-se mais tarde.
    Repetir(String),
}

#[derive(Debug, PartialEq)]
pub enum ResultadoEstado {
    Validado,
    Rejeitado(String),
    EmCurso,
    Falha(String),
}

#[derive(Debug, PartialEq)]
pub enum ResultadoSerie {
    Criada { codigo: String, primeiro: String, ultimo: String },
    Recusada(String),
    Repetir(String),
}

fn cortar(s: &str) -> String {
    s.chars().take(400).collect()
}

/// Lê a `errorList` da AGT: cada erro é um objecto {idError, descriptionError}. Textos vazios
/// (a documentação mostra `[""]` numa resposta de sucesso) são ignorados.
/// O `obterEstado` usa {errorCode, errorDescription}; aceitam-se os dois formatos.
fn erros_de(v: &Value) -> Vec<String> {
    erros_na_lista(v, "errorList")
}

fn codigo_de(e: &Value) -> Option<&str> {
    e.get("idError").or_else(|| e.get("errorCode")).and_then(Value::as_str)
}

fn tem_e09(v: &Value, chave: &str) -> bool {
    v.get(chave).and_then(Value::as_array).map_or(false, |l| l.iter().any(|e| codigo_de(e) == Some("E09")))
}

fn erros_na_lista(v: &Value, chave: &str) -> Vec<String> {
    let mut saida: Vec<String> = Vec::new();
    if let Some(Value::Array(lista)) = v.get(chave) {
        for e in lista {
            match e {
                Value::String(s) => {
                    if !s.trim().is_empty() {
                        saida.push(s.clone());
                    }
                }
                Value::Object(o) => {
                    let id = codigo_de(e);
                    let descricao = o.get("descriptionError").or_else(|| o.get("errorDescription")).and_then(Value::as_str);
                    match (id, descricao) {
                        (Some(c), Some(m)) => saida.push(format!("{}: {}", c, m)),
                        (None, Some(m)) => saida.push(m.to_string()),
                        (Some(c), None) => saida.push(c.to_string()),
                        (None, None) => saida.push(e.to_string()),
                    }
                }
                outro => saida.push(outro.to_string()),
            }
        }
    }
    saida
}

fn resumo_corpo(corpo: &Option<Value>, bruto: &str) -> String {
    if let Some(v) = corpo {
        let e = erros_de(v);
        if !e.is_empty() {
            return cortar(&e.join("; "));
        }
    }
    cortar(bruto)
}

fn texto_ou_numero(v: Option<&Value>) -> Option<String> {
    match v {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

/// Resposta ao `registarFactura`: 200 com `requestID` (a validação é diferida); 400 com `errorList`.
pub fn interpretar_registo(r: &RespostaHttp) -> ResultadoEnvio {
    let corpo: Option<Value> = serde_json::from_str(&r.corpo).ok();
    // A AGT devolve o requestID do primeiro registo quando o pedido é repetido: segue para a consulta.
    if matches!(r.estado, 200..=299 | 400 | 409 | 422) {
        if let Some(id) = corpo.as_ref().and_then(|v| texto_ou_numero(v.get("requestID"))) {
            return ResultadoEnvio::Aceite(id);
        }
    }
    match r.estado {
        200..=299 => {
            let v = match &corpo {
                Some(v) => v,
                None => return ResultadoEnvio::Repetir("Resposta inesperada da AGT (não é JSON).".to_string()),
            };
            let erros = erros_de(v);
            if !erros.is_empty() {
                return ResultadoEnvio::Rejeitado(cortar(&erros.join("; ")));
            }
            ResultadoEnvio::Repetir("Resposta da AGT sem requestID.".to_string())
        }
        401 | 403 | 404 | 408 | 429 => {
            ResultadoEnvio::Repetir(format!("A AGT respondeu {}. {}", r.estado, resumo_corpo(&corpo, &r.corpo)))
        }
        400..=499 => ResultadoEnvio::Rejeitado(resumo_corpo(&corpo, &r.corpo)),
        _ => ResultadoEnvio::Repetir(format!("A AGT respondeu {}. {}", r.estado, resumo_corpo(&corpo, &r.corpo))),
    }
}

/// Resposta ao `obterEstado`. `resultCode`: 0 concluído sem inválidas; 1 concluído com válidas e
/// inválidas; 2 concluído sem válidas; 7 pedido prematuro ou repetido (aguardar); 8 em curso;
/// 9 cancelado. Nos códigos 0, 1 e 2 vem `documentStatusList` com V (válida) ou I (inválida) por
/// documento. Um documento inválido com o erro E09 foi validado noutro pedido (`successRequestID`).
pub fn interpretar_estado(r: &RespostaHttp, documento_no: &str) -> ResultadoEstado {
    if !(200..=299).contains(&r.estado) {
        return ResultadoEstado::Falha(format!("A AGT respondeu {} ao pedir o estado.", r.estado));
    }
    let v: Value = match serde_json::from_str(&r.corpo) {
        Ok(v) => v,
        Err(_) => return ResultadoEstado::Falha("Resposta inesperada da AGT (não é JSON).".to_string()),
    };
    let codigo: Option<i64> = match v.get("resultCode") {
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    };
    match codigo {
        Some(7) | Some(8) => ResultadoEstado::EmCurso,
        Some(9) => ResultadoEstado::Rejeitado("A AGT cancelou o processamento do pedido.".to_string()),
        Some(0) | Some(1) | Some(2) => {
            let lista: Vec<&Value> = match v.get("documentStatusList") {
                Some(Value::Array(l)) => l.iter().collect(),
                _ => Vec::new(),
            };
            let do_documento = lista
                .iter()
                .find(|d| d.get("documentNo").and_then(Value::as_str) == Some(documento_no))
                .copied()
                .or_else(|| if lista.len() == 1 { Some(lista[0]) } else { None });
            let item = match do_documento {
                Some(i) => i,
                // o pedido inteiro foi recusado: o motivo vem em requestErrorList
                None if tem_e09(&v, "requestErrorList") => return ResultadoEstado::Validado,
                None if !erros_na_lista(&v, "requestErrorList").is_empty() => {
                    return ResultadoEstado::Rejeitado(cortar(&erros_na_lista(&v, "requestErrorList").join("; ")))
                }
                None => return ResultadoEstado::Falha("A resposta da AGT não traz o estado deste documento.".to_string()),
            };
            let erros = erros_de(item);
            match item.get("documentStatus").and_then(Value::as_str) {
                Some("V") => ResultadoEstado::Validado,
                Some("I") => {
                    let ja_validado = tem_e09(item, "errorList");
                    if ja_validado {
                        ResultadoEstado::Validado
                    } else if erros.is_empty() {
                        ResultadoEstado::Rejeitado("A AGT considerou o documento inválido.".to_string())
                    } else {
                        ResultadoEstado::Rejeitado(cortar(&erros.join("; ")))
                    }
                }
                _ => ResultadoEstado::Falha("Estado do documento desconhecido na resposta da AGT.".to_string()),
            }
        }
        _ => ResultadoEstado::Falha("Resposta da AGT sem resultCode válido.".to_string()),
    }
}

/// Resposta ao `solicitarSerie`: `seriesFEResult` com o código da série e a gama autorizada.
pub fn interpretar_serie(r: &RespostaHttp) -> ResultadoSerie {
    let corpo: Option<Value> = serde_json::from_str(&r.corpo).ok();
    match r.estado {
        200..=299 => {
            let v = match &corpo {
                Some(v) => v,
                None => return ResultadoSerie::Repetir("Resposta inesperada da AGT (não é JSON).".to_string()),
            };
            let erros = erros_de(v);
            if !erros.is_empty() {
                return ResultadoSerie::Recusada(cortar(&erros.join("; ")));
            }
            let s = v.get("seriesFEResult");
            let codigo = texto_ou_numero(s.and_then(|x| x.get("seriesCode")));
            let primeiro = texto_ou_numero(s.and_then(|x| x.get("firstDocumentNo")));
            let ultimo = texto_ou_numero(s.and_then(|x| x.get("lastDocumentNo")));
            match (codigo, primeiro, ultimo) {
                (Some(codigo), Some(primeiro), Some(ultimo)) => ResultadoSerie::Criada { codigo, primeiro, ultimo },
                _ => ResultadoSerie::Repetir("Resposta da AGT sem os dados da série.".to_string()),
            }
        }
        401 | 403 | 404 | 408 | 429 => {
            ResultadoSerie::Repetir(format!("A AGT respondeu {}. {}", r.estado, resumo_corpo(&corpo, &r.corpo)))
        }
        400..=499 => ResultadoSerie::Recusada(resumo_corpo(&corpo, &r.corpo)),
        _ => ResultadoSerie::Repetir(format!("A AGT respondeu {}. {}", r.estado, resumo_corpo(&corpo, &r.corpo))),
    }
}

// ---------------------------------------------------------------- transporte

pub trait Transporte {
    fn post(&self, url: &str, corpo: &str) -> Result<RespostaHttp, String>;
}

/// Pedidos HTTPS reais, com autenticação Basic. Corre num fio próprio para não depender do contexto
/// assíncrono do programa.
pub struct Http {
    utilizador: String,
    senha: String,
}

impl Http {
    pub fn novo(utilizador: String, senha: String) -> Http {
        Http { utilizador, senha }
    }
}

impl Transporte for Http {
    fn post(&self, url: &str, corpo: &str) -> Result<RespostaHttp, String> {
        let url = url.to_string();
        let corpo = corpo.to_string();
        let utilizador = self.utilizador.clone();
        let senha = self.senha.clone();
        std::thread::spawn(move || -> Result<RespostaHttp, String> {
            let cliente = reqwest::blocking::Client::builder()
                .timeout(std::time::Duration::from_secs(30))
                .build()
                .map_err(|e| e.to_string())?;
            let r = cliente
                .post(&url)
                .basic_auth(&utilizador, Some(&senha))
                .header("Content-Type", "application/json")
                .header("Accept", "application/json")
                .body(corpo)
                .send()
                .map_err(|e| format!("Sem ligação à AGT: {}", e))?;
            let estado = r.status().as_u16();
            let corpo = r.text().map_err(|e| e.to_string())?;
            Ok(RespostaHttp { estado, corpo })
        })
        .join()
        .map_err(|_| "Erro interno na ligação à AGT.".to_string())?
    }
}

/// Impede dois pedidos à AGT ao mesmo tempo (botão, envio automático, pedido de série).
static EM_CURSO: AtomicBool = AtomicBool::new(false);

pub struct EmCurso;

impl EmCurso {
    pub fn tentar() -> Result<EmCurso, String> {
        if EM_CURSO.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
            Ok(EmCurso)
        } else {
            Err("Já há um pedido à AGT em curso.".to_string())
        }
    }
}

impl Drop for EmCurso {
    fn drop(&mut self) {
        EM_CURSO.store(false, Ordering::SeqCst);
    }
}

// ---------------------------------------------------------------- fila de envio

fn actualizar(conn: &Connection, id: i64, estado: &str, submissao: Option<&str>, mensagem: Option<&str>, tentativa: bool) -> Result<(), String> {
    let incremento: i64 = if tentativa { 1 } else { 0 };
    conn.execute(
        "UPDATE envio SET estado = ?2, tentativas = tentativas + ?3, submissao = COALESCE(?4, submissao), mensagem = ?5,
             actualizado_em = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
         WHERE id = ?1",
        params![id, estado, incremento, submissao, mensagem],
    )
    .map_err(es)?;
    Ok(())
}

pub struct Preparado {
    pub envio_id: i64,
    pub uuid: String,
    pub corpo: String,
}

pub struct Desfecho {
    pub envio_id: i64,
    pub uuid: String,
    pub resultado: ResultadoEnvio,
}

#[derive(Serialize, Default)]
pub struct ResumoEnvio {
    pub enviados: usize,
    pub rejeitados: usize,
    pub por_repetir: usize,
    pub mensagem: Option<String>,
}

impl ResumoEnvio {
    pub fn somar(&mut self, o: &ResumoEnvio) {
        self.enviados += o.enviados;
        self.rejeitados += o.rejeitados;
        self.por_repetir += o.por_repetir;
        if self.mensagem.is_none() {
            self.mensagem = o.mensagem.clone();
        }
    }
}

pub(crate) fn contexto_dados(conn: &Connection, versao_programa: &str) -> Result<(String, String, Value, String, RsaPrivateKey), String> {
    if let Some(primeiro) = problemas(conn, versao_programa)?.into_iter().next() {
        return Err(primeiro);
    }
    let base = config(conn, CHAVE_URL)?.ok_or_else(|| "Falta configurar a ligação à AGT.".to_string())?;
    let software = ler_software(conn)?.ok_or_else(|| "Falta importar a assinatura do software.".to_string())?.0;
    let nif: String = conn
        .query_row("SELECT nif FROM empresa WHERE id = 1", [], |r| r.get(0))
        .map_err(|_| "A empresa ainda não está configurada.".to_string())?;
    let agora: String = conn
        .query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now')", [], |r| r.get(0))
        .map_err(es)?;
    let chave = crate::cmds::chave_activa(conn)?;
    Ok((base, nif, software, agora, chave))
}

/// Fase 1 (com a base): monta os pedidos dos próximos envios pendentes. Devolve o endereço de registo
/// e os pedidos. Um erro ao montar um pedido marca esse envio como rejeitado.
pub fn preparar_envios(conn: &Connection, versao_programa: &str, limite: i64) -> Result<(String, Vec<Preparado>), String> {
    let (base, nif, software, agora, chave) = contexto_dados(conn, versao_programa)?;
    let ctx = Contexto { nif: &nif, software: &software, chave: &chave };
    crate::emissao::limpar_series_locais(conn)?;
    let url = format!("{}/{}", base, SERVICO_REGISTAR);
    let mut st = conn
        .prepare("SELECT id, tipo, documento_id, recibo_id, submissao FROM envio WHERE estado = 'pendente' ORDER BY id LIMIT ?1")
        .map_err(es)?;
    let fila = st
        .query_map(params![limite], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<i64>>(2)?, r.get::<_, Option<i64>>(3)?, r.get::<_, Option<String>>(4)?))
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    let mut preparados: Vec<Preparado> = Vec::new();
    for (envio_id, tipo, documento_id, recibo_id, anterior) in fila {
        let documento = match (tipo.as_str(), documento_id, recibo_id) {
            ("documento", Some(d), _) => json_documento(conn, d),
            ("recibo", _, Some(r)) => json_recibo(conn, r),
            _ => Err("Envio sem documento.".to_string()),
        };
        // Um reenvio usa o mesmo submissionUUID. Grava-se antes de enviar, para resistir a um fecho do programa.
        let uuid = anterior.filter(|u| u.len() == 36).unwrap_or_else(uuid_v4);
        conn.execute("UPDATE envio SET submissao = ?2 WHERE id = ?1", params![envio_id, uuid]).map_err(es)?;
        let pedido = documento
            .and_then(|d| assinar_no_envio(&ctx, d))
            .map(|d| montar_pedido(&ctx, d, &uuid, &agora))
            .and_then(|p| serde_json::to_string(&p).map_err(|e| e.to_string()));
        match pedido {
            Ok(corpo) => preparados.push(Preparado { envio_id, uuid, corpo }),
            Err(e) => {
                let mensagem = cortar(&format!("Erro ao montar o pedido: {}", e));
                actualizar(conn, envio_id, "rejeitado", None, Some(mensagem.as_str()), true)?;
            }
        }
    }
    Ok((url, preparados))
}

/// Fase 2 (sem a base): envia os pedidos. Na primeira falha de ligação pára, para não esperar em vão.
pub fn executar_envios(t: &dyn Transporte, url: &str, preparados: &[Preparado]) -> Vec<Desfecho> {
    let mut v: Vec<Desfecho> = Vec::new();
    for p in preparados {
        match t.post(url, &p.corpo) {
            Ok(r) => v.push(Desfecho { envio_id: p.envio_id, uuid: p.uuid.clone(), resultado: interpretar_registo(&r) }),
            Err(e) => {
                v.push(Desfecho { envio_id: p.envio_id, uuid: p.uuid.clone(), resultado: ResultadoEnvio::Repetir(e) });
                break;
            }
        }
    }
    v
}

/// Fase 3 (com a base): regista o que aconteceu a cada envio.
pub fn registar_desfechos(conn: &Connection, desfechos: &[Desfecho]) -> Result<ResumoEnvio, String> {
    let mut r = ResumoEnvio::default();
    for d in desfechos {
        match &d.resultado {
            ResultadoEnvio::Aceite(request_id) => {
                actualizar(conn, d.envio_id, "enviado", Some(request_id.as_str()), None, true)?;
                r.enviados += 1;
            }
            ResultadoEnvio::Rejeitado(m) => {
                actualizar(conn, d.envio_id, "rejeitado", Some(d.uuid.as_str()), Some(m.as_str()), true)?;
                r.rejeitados += 1;
            }
            ResultadoEnvio::Repetir(m) => {
                actualizar(conn, d.envio_id, "pendente", Some(d.uuid.as_str()), Some(m.as_str()), true)?;
                r.por_repetir += 1;
                if r.mensagem.is_none() {
                    r.mensagem = Some(m.clone());
                }
            }
        }
    }
    Ok(r)
}

pub struct Consulta {
    pub envio_id: i64,
    pub documento_no: String,
    pub corpo: String,
}

#[derive(Serialize, Default)]
pub struct ResumoEstados {
    pub validados: usize,
    pub rejeitados: usize,
    pub em_curso: usize,
    pub falhas: usize,
    pub mensagem: Option<String>,
}

impl ResumoEstados {
    pub fn somar(&mut self, o: &ResumoEstados) {
        self.validados += o.validados;
        self.rejeitados += o.rejeitados;
        self.em_curso += o.em_curso;
        self.falhas += o.falhas;
        if self.mensagem.is_none() {
            self.mensagem = o.mensagem.clone();
        }
    }
}

/// Fase 1 das consultas: pedidos do estado dos envios já aceites (têm `requestID`).
pub fn preparar_consultas(conn: &Connection, versao_programa: &str, limite: i64) -> Result<(String, Vec<Consulta>), String> {
    let (base, nif, software, agora, chave) = contexto_dados(conn, versao_programa)?;
    let ctx = Contexto { nif: &nif, software: &software, chave: &chave };
    let url = format!("{}/{}", base, SERVICO_ESTADO);
    let mut st = conn
        .prepare("SELECT id, documento_no, submissao FROM envio WHERE estado = 'enviado' AND submissao IS NOT NULL ORDER BY actualizado_em, id LIMIT ?1")
        .map_err(es)?;
    let fila = st
        .query_map(params![limite], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    let mut v: Vec<Consulta> = Vec::new();
    for (envio_id, documento_no, request_id) in fila {
        let pedido = montar_consulta(&ctx, &uuid_v4(), &agora, &request_id)?;
        let corpo = serde_json::to_string(&pedido).map_err(|e| e.to_string())?;
        v.push(Consulta { envio_id, documento_no, corpo });
    }
    Ok((url, v))
}

/// Fase 2 das consultas (sem a base).
pub fn executar_consultas(t: &dyn Transporte, url: &str, consultas: &[Consulta]) -> Vec<(i64, ResultadoEstado)> {
    let mut v: Vec<(i64, ResultadoEstado)> = Vec::new();
    for c in consultas {
        match t.post(url, &c.corpo) {
            Ok(r) => v.push((c.envio_id, interpretar_estado(&r, &c.documento_no))),
            Err(e) => {
                v.push((c.envio_id, ResultadoEstado::Falha(e)));
                break;
            }
        }
    }
    v
}

/// Fase 3 das consultas (com a base).
pub fn registar_estados(conn: &Connection, resultados: &[(i64, ResultadoEstado)]) -> Result<ResumoEstados, String> {
    let mut r = ResumoEstados::default();
    for (id, res) in resultados {
        match res {
            ResultadoEstado::Validado => {
                actualizar(conn, *id, "validado", None, None, false)?;
                r.validados += 1;
            }
            ResultadoEstado::Rejeitado(m) => {
                actualizar(conn, *id, "rejeitado", None, Some(m.as_str()), false)?;
                r.rejeitados += 1;
            }
            ResultadoEstado::EmCurso => {
                actualizar(conn, *id, "enviado", None, None, false)?;
                r.em_curso += 1;
            }
            ResultadoEstado::Falha(m) => {
                actualizar(conn, *id, "enviado", None, Some(m.as_str()), false)?;
                r.falhas += 1;
                if r.mensagem.is_none() {
                    r.mensagem = Some(m.clone());
                }
            }
        }
    }
    Ok(r)
}

/// Põe de novo na fila um envio rejeitado.
pub fn tentar_de_novo(conn: &Connection, id: i64) -> Result<(), String> {
    let n = conn
        .execute(
            "UPDATE envio SET estado = 'pendente', submissao = NULL, mensagem = NULL, actualizado_em = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
             WHERE id = ?1 AND estado = 'rejeitado'
               AND documento_no NOT IN (SELECT rejeitado_no FROM correccao)",
            params![id],
        )
        .map_err(es)?;
    if n == 0 {
        return Err("Só se pode tentar de novo um envio rejeitado e ainda não corrigido.".to_string());
    }
    Ok(())
}

#[derive(Serialize)]
pub struct LinhaEnvio {
    pub id: i64,
    pub tipo: String,
    pub documento_no: String,
    pub estado: String,
    pub tentativas: i64,
    pub mensagem: Option<String>,
    pub actualizado_em: String,
    pub data_documento: String,
    pub cliente_nome: String,
}

/// Lista os envios: rejeitados e estornos por comunicar à cabeça, depois os mais recentes (no máximo 300), opcionalmente de um só estado.
pub fn listar(conn: &Connection, estado: Option<&str>) -> Result<Vec<LinhaEnvio>, String> {
    let mut st = conn
        .prepare(
            "SELECT e.id, e.tipo, e.documento_no, e.estado, e.tentativas,
                    CASE WHEN e.estado IN ('enviado', 'validado') AND e.recibo_id IN (SELECT recibo_id FROM estorno)
                         THEN 'Recibo estornado no programa, mas a AGT não foi avisada. Confirme com a AGT como o anular.'
                         ELSE e.mensagem END,
                    e.actualizado_em,
                    COALESCE(d.data_documento, r.data_documento), COALESCE(d.cliente_nome, r.cliente_nome)
             FROM envio e
             LEFT JOIN documento d ON d.id = e.documento_id
             LEFT JOIN recibo r ON r.id = e.recibo_id
             WHERE (?1 IS NULL OR e.estado = ?1)
             ORDER BY CASE WHEN e.estado = 'rejeitado' THEN 0
                           WHEN e.estado IN ('enviado', 'validado') AND e.recibo_id IN (SELECT recibo_id FROM estorno) THEN 1
                           ELSE 2 END,
                      e.id DESC LIMIT 300",
        )
        .map_err(es)?;
    let v = st
        .query_map(params![estado], |r| {
            Ok(LinhaEnvio {
                id: r.get(0)?,
                tipo: r.get(1)?,
                documento_no: r.get(2)?,
                estado: r.get(3)?,
                tentativas: r.get(4)?,
                mensagem: r.get(5)?,
                actualizado_em: r.get(6)?,
                data_documento: r.get(7)?,
                cliente_nome: r.get(8)?,
            })
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    Ok(v)
}

// ---------------------------------------------------------------- séries

pub struct PedidoSerie {
    pub estabelecimento_id: i64,
    pub tipo: String,
    pub ano: i64,
    /// Número do estabelecimento na AGT (`establishmentNumber`).
    pub numero_estabelecimento: String,
    /// Série para o regime de contingência (`seriesContingencyIndicator` = "C").
    pub contingencia: bool,
}

#[derive(Serialize, Debug)]
pub struct SerieCriada {
    pub codigo: String,
    pub tipo_documento: String,
    pub ano: i64,
    pub primeiro: String,
    pub ultimo: String,
}

/// Fase 1: valida o pedido e monta-o. Devolve o endereço do serviço e o corpo.
pub fn preparar_serie(conn: &Connection, versao_programa: &str, p: &PedidoSerie) -> Result<(String, String), String> {
    if !TIPOS_SERIE.contains(&p.tipo.as_str()) {
        return Err("Tipo de documento não suportado (FT, FR, FA, NC ou RG).".to_string());
    }
    if !(2025..=2100).contains(&p.ano) {
        return Err("Ano inválido.".to_string());
    }
    let estab = p.numero_estabelecimento.trim();
    if estab.is_empty() || estab.chars().count() > 200 || estab.chars().any(|c| c.is_control()) {
        return Err("Indique o número do estabelecimento na AGT.".to_string());
    }
    let existe: i64 = conn
        .query_row("SELECT count(*) FROM estabelecimento WHERE id = ?1", params![p.estabelecimento_id], |r| r.get(0))
        .map_err(es)?;
    if existe == 0 {
        return Err("O estabelecimento não existe.".to_string());
    }
    let (base, nif, software, agora, chave) = contexto_dados(conn, versao_programa)?;
    let ctx = Contexto { nif: &nif, software: &software, chave: &chave };
    let mut pedido = montar_pedido_serie(&ctx, &agora, p.ano, &p.tipo, estab)?;
    if p.contingencia {
        pedido["seriesContingencyIndicator"] = Value::from("C");
    }
    let corpo = serde_json::to_string(&pedido).map_err(|e| e.to_string())?;
    Ok((format!("{}/{}", base, SERVICO_SERIE), corpo))
}

/// Fase 3: depois de a AGT atribuir a série, regista-a no DH s.fact. O DH s.fact numera a partir de 1,
/// por isso uma gama que não comece em 1 é recusada (e a série fica criada na AGT).
pub fn concluir_serie(conn: &Connection, p: &PedidoSerie, resultado: ResultadoSerie) -> Result<SerieCriada, String> {
    match resultado {
        ResultadoSerie::Recusada(m) => Err(format!("A AGT recusou o pedido de série: {}", m)),
        ResultadoSerie::Repetir(m) => Err(m),
        ResultadoSerie::Criada { codigo, primeiro, ultimo } => {
            if codigo.len() > 60 || !codigo.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) {
                return Err(format!("A AGT devolveu a série «{}», com caracteres que o DH s.fact não aceita. Registe-a à mão se for válida.", codigo));
            }
            if primeiro != "1" {
                return Err(format!(
                    "A AGT criou a série {} com a gama de {} a {}, mas o DH s.fact só numera a partir de 1. Contacte o suporte antes de a usar.",
                    codigo, primeiro, ultimo
                ));
            }
            conn.execute(
                "INSERT INTO serie (estabelecimento_id, tipo_documento, codigo, ano, contingencia) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![p.estabelecimento_id, p.tipo, codigo, p.ano, p.contingencia],
            )
            .map_err(|_| format!("A AGT criou a série {}, mas ela já está registada no DH s.fact (ou o estabelecimento não existe).", codigo))?;
            Ok(SerieCriada { codigo, tipo_documento: p.tipo.clone(), ano: p.ano, primeiro, ultimo })
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::documentos::testes::{base, hoje_t, l};
    use crate::documentos::{anular, emitir};
    use crate::recibos::{emitir as emitir_recibo, ItemIn};
    use rsa::RsaPublicKey;
    use std::cell::RefCell;

    #[test]
    fn lista_de_series_e_lida_e_os_erros_passam() {
        let ok = RespostaHttp { estado: 200, corpo: r#"{"seriesResultCount":1,"seriesInfo":[{"seriesCode":"FT2627A","seriesYear":2027}]}"#.to_string() };
        let l = interpretar_lista_series(&ok).unwrap();
        assert_eq!((l[0].codigo.as_str(), l[0].ano.as_str(), l[0].tipo.as_str()), ("FT2627A", "2027", ""));
        let mau = RespostaHttp { estado: 401, corpo: String::new() };
        assert!(interpretar_lista_series(&mau).is_err());
    }

    const VERSAO: &str = "9.9.9";
    const URL: &str = "https://exemplo.invalid/fe/v1";

    // Cabeçalho e payload do exemplo oficial de jwsSoftwareSignature (documentação da AGT):
    // {"typ":"JOSE","alg":"RS256"} e {"productId":"Meu ERP CERTO","productVersion":"1.0.1","softwareValidationNumber":"C_134"}
    const CABECALHO_OFICIAL: &str = "eyJ0eXAiOiJKT1NFIiwiYWxnIjoiUlMyNTYifQ";
    const PAYLOAD_OFICIAL: &str = "eyJwcm9kdWN0SWQiOiJNZXUgRVJQIENFUlRPIiwicHJvZHVjdFZlcnNpb24iOiIxLjAuMSIsInNvZnR3YXJlVmFsaWRhdGlvbk51bWJlciI6IkNfMTM0In0";

    struct Falso {
        respostas: RefCell<Vec<Result<RespostaHttp, String>>>,
        pedidos: RefCell<Vec<(String, String)>>,
    }

    impl Falso {
        fn novo(respostas: Vec<Result<RespostaHttp, String>>) -> Falso {
            Falso { respostas: RefCell::new(respostas), pedidos: RefCell::new(Vec::new()) }
        }
    }

    impl Transporte for Falso {
        fn post(&self, url: &str, corpo: &str) -> Result<RespostaHttp, String> {
            self.pedidos.borrow_mut().push((url.to_string(), corpo.to_string()));
            let mut r = self.respostas.borrow_mut();
            if r.is_empty() {
                Ok(RespostaHttp { estado: 200, corpo: r#"{"requestID":"000000000000001","errorList":[]}"#.to_string() })
            } else {
                r.remove(0)
            }
        }
    }

    fn resp(estado: u16, corpo: &str) -> Result<RespostaHttp, String> {
        Ok(RespostaHttp { estado, corpo: corpo.to_string() })
    }

    fn software_json(c: &Connection, versao: &str) -> String {
        let detalhe = json!({"productId": "DH s.fact", "productVersion": versao, "softwareValidationNumber": "123"});
        // nos testes a chave do contribuinte faz de chave do produtor
        let chave = crate::cmds::chave_activa(c).unwrap();
        let jws = assinatura::assinar_jws(&detalhe, &chave).unwrap();
        json!({"softwareInfoDetail": detalhe, "jwsSoftwareSignature": jws}).to_string()
    }

    fn configurar(c: &Connection) {
        guardar_ligacao(c, "homologacao", URL, false, "produtor1", Some("segredo")).unwrap();
        importar_software(c, &software_json(c, VERSAO), VERSAO).unwrap();
    }

    fn linha_envio(c: &Connection, no: &str) -> (String, i64, Option<String>, Option<String>) {
        c.query_row(
            "SELECT estado, tentativas, submissao, mensagem FROM envio WHERE documento_no = ?1",
            params![no],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap()
    }

    fn enviar_tudo(c: &Connection, t: &dyn Transporte) -> ResumoEnvio {
        let (url, prep) = preparar_envios(c, VERSAO, LOTE).unwrap();
        let d = executar_envios(t, &url, &prep);
        registar_desfechos(c, &d).unwrap()
    }

    fn consultar_tudo(c: &Connection, t: &dyn Transporte) -> ResumoEstados {
        let (url, cons) = preparar_consultas(c, VERSAO, LOTE).unwrap();
        let r = executar_consultas(t, &url, &cons);
        registar_estados(c, &r).unwrap()
    }

    fn pedido(tipo: &str, ano: i64) -> PedidoSerie {
        PedidoSerie { estabelecimento_id: 1, tipo: tipo.to_string(), ano, numero_estabelecimento: "10".to_string(), contingencia: false }
    }

    // ---- ligação e credenciais

    #[test]
    fn urls_validas_e_invalidas() {
        assert_eq!(validar_url(" https://exemplo.ao/fe/v1/ ").unwrap(), "https://exemplo.ao/fe/v1");
        assert_eq!(validar_url(BASE_HOMOLOGACAO).unwrap(), BASE_HOMOLOGACAO);
        assert_eq!(validar_url(BASE_PRODUCAO).unwrap(), BASE_PRODUCAO);
        assert!(validar_url("http://127.0.0.1:8080/fe").is_ok());
        assert!(validar_url("http://localhost:3000").is_ok());
        assert!(validar_url("http://exemplo.ao/fe").is_err());
        assert!(validar_url("ftp://exemplo.ao/fe").is_err());
        assert!(validar_url("https://exemplo .ao/fe").is_err());
        assert!(validar_url("").is_err());
        assert!(validar_url("https://a").is_err());
    }

    #[test]
    fn enderecos_oficiais() {
        assert_eq!(BASE_HOMOLOGACAO, "https://sifphml.minfin.gov.ao/sigt/fe/v1");
        assert_eq!(BASE_PRODUCAO, "https://sifp.minfin.gov.ao/sigt/fe/v1");
        let c = base(true);
        let e = estado(&c, VERSAO).unwrap();
        assert_eq!(e.base_homologacao, BASE_HOMOLOGACAO);
        assert_eq!(e.base_producao, BASE_PRODUCAO);
    }

    #[test]
    fn ligacao_e_credenciais() {
        let c = base(true);
        assert!(guardar_ligacao(&c, "teste", URL, false, "u", Some("s")).is_err());
        assert!(guardar_ligacao(&c, "homologacao", "lixo", false, "u", Some("s")).is_err());
        assert!(guardar_ligacao(&c, "homologacao", URL, false, "", Some("s")).is_err());
        assert!(guardar_ligacao(&c, "homologacao", URL, false, "a:b", Some("s")).is_err());
        // sem senha guardada e sem senha nova
        assert!(guardar_ligacao(&c, "homologacao", URL, false, "u", None).unwrap_err().contains("senha"));
        assert!(credenciais(&c).is_err());

        guardar_ligacao(&c, "producao", URL, true, "produtor1", Some("segredo")).unwrap();
        let e = estado(&c, VERSAO).unwrap();
        assert_eq!(e.ambiente.as_deref(), Some("producao"));
        assert_eq!(e.url.as_deref(), Some(URL));
        assert!(e.automatico);
        assert_eq!(e.utilizador.as_deref(), Some("produtor1"));
        assert!(e.tem_senha);
        assert_eq!(credenciais(&c).unwrap(), ("produtor1".to_string(), "segredo".to_string()));

        // senha vazia ou ausente mantém a que estava
        guardar_ligacao(&c, "homologacao", URL, false, "produtor1", Some("")).unwrap();
        guardar_ligacao(&c, "homologacao", URL, false, "produtor1", None).unwrap();
        assert_eq!(credenciais(&c).unwrap().1, "segredo");
        assert!(!estado(&c, VERSAO).unwrap().automatico);
        // senha nova
        guardar_ligacao(&c, "homologacao", URL, false, "outro", Some("nova")).unwrap();
        assert_eq!(credenciais(&c).unwrap(), ("outro".to_string(), "nova".to_string()));
    }

    #[test]
    fn software_importa_e_recusa_o_que_nao_bate() {
        let c = base(true);
        let bom = software_json(&c, VERSAO);
        let info = importar_software(&c, &bom, VERSAO).unwrap();
        assert_eq!(info.produto, "DH s.fact");
        assert_eq!(info.validacao, "123");
        assert_eq!(info.versao, VERSAO);
        // versão diferente da do programa
        assert!(importar_software(&c, &software_json(&c, "1.0.0"), VERSAO).unwrap_err().contains("1.0.0"));
        // dados alterados depois de assinar
        let mut v: Value = serde_json::from_str(&bom).unwrap();
        v["softwareInfoDetail"]["softwareValidationNumber"] = Value::from("999");
        assert!(importar_software(&c, &v.to_string(), VERSAO).unwrap_err().contains("não corresponde"));
        // faltam campos e texto inválido
        assert!(importar_software(&c, "{}", VERSAO).is_err());
        assert!(importar_software(&c, "isto não é json", VERSAO).is_err());
        let sem_assinatura = json!({"softwareInfoDetail": {"productId": "F", "productVersion": VERSAO, "softwareValidationNumber": "1"}, "jwsSoftwareSignature": "a.b"});
        assert!(importar_software(&c, &sem_assinatura.to_string(), VERSAO).is_err());
        // formato antigo, com signatureVersion: a AGT não o define
        let chave = crate::cmds::chave_activa(&c).unwrap();
        let antigo = json!({"productId": "DH s.fact", "productVersion": VERSAO, "softwareValidationNumber": "123", "signatureVersion": 1});
        let jws = assinatura::assinar_jws(&antigo, &chave).unwrap();
        let ficheiro = json!({"softwareInfoDetail": antigo, "jwsSoftwareSignature": jws});
        assert!(importar_software(&c, &ficheiro.to_string(), VERSAO).unwrap_err().contains("AGT não define"));
    }

    #[test]
    fn software_no_formato_do_exemplo_oficial() {
        // o ficheiro do exemplo da AGT (a parte da assinatura não se verifica aqui)
        let ficheiro = json!({
            "softwareInfoDetail": {"productId": "Meu ERP CERTO", "productVersion": "1.0.1", "softwareValidationNumber": "C_134"},
            "jwsSoftwareSignature": format!("{}.{}.assinatura", CABECALHO_OFICIAL, PAYLOAD_OFICIAL)
        });
        let (objecto, info) = info_de(&ficheiro).unwrap();
        assert_eq!(info.produto, "Meu ERP CERTO");
        assert_eq!(info.versao, "1.0.1");
        assert_eq!(info.validacao, "C_134");
        assert_eq!(objecto["softwareInfoDetail"]["softwareValidationNumber"], "C_134");
        // o cabeçalho que o DH s.fact usa é o mesmo do exemplo oficial
        assert_eq!(URL_SAFE_NO_PAD.encode(assinatura::CABECALHO), CABECALHO_OFICIAL);
    }

    #[test]
    fn problemas_por_ordem() {
        let c = base(false); // sem chave do contribuinte
        let p = problemas(&c, VERSAO).unwrap();
        assert_eq!(p.len(), 4);
        assert!(p[0].contains("ligação"));
        assert!(p[1].contains("utilizador"));
        assert!(p[2].contains("software"));
        assert!(p[3].contains("chave"));
        let c = base(true);
        configurar(&c);
        assert!(problemas(&c, VERSAO).unwrap().is_empty());
        assert!(estado(&c, VERSAO).unwrap().pronto);
        // o programa foi actualizado e a assinatura ficou para trás
        let p = problemas(&c, "10.0.0").unwrap();
        assert_eq!(p.len(), 1);
        assert!(p[0].contains("9.9.9"));
    }

    #[test]
    fn uuid_tem_o_formato_certo() {
        let u = uuid_v4();
        assert_eq!(u.len(), 36);
        for i in [8, 13, 18, 23] {
            assert_eq!(u.as_bytes()[i], b'-');
        }
        assert_eq!(u.as_bytes()[14], b'4');
        assert!(matches!(u.as_bytes()[19], b'8' | b'9' | b'a' | b'b'));
        assert_ne!(u, uuid_v4());
    }

    // ---- pedidos

    #[test]
    fn documento_com_os_campos_da_documentacao() {
        let c = base(true);
        let d = hoje_t(&c);
        let f1 = emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 1500), l(2, 1000)]).unwrap();
        let f2 = emitir(&c, None, "FT", 1, &d, None, &[l(1, 1000)]).unwrap();
        let nc = anular(&c, None, f2, 2, "Erro de facturação").unwrap();

        let v = json_documento(&c, f1).unwrap();
        assert_eq!(v["documentNo"], "FT FT2026A/1");
        assert_eq!(v["documentStatus"], "N");
        assert_eq!(v["documentType"], "FT");
        assert_eq!(v["customerTaxID"], "5001234567");
        assert_eq!(v["customerCountry"], "AO");
        assert_eq!(v["companyName"], "Cliente X");
        assert_eq!(v["documentDate"], Value::from(d.clone()));
        assert!(v["systemEntryDate"].as_str().unwrap().ends_with('Z'));
        let jws: String = c.query_row("SELECT jws FROM documento WHERE id = ?1", params![f1], |r| r.get(0)).unwrap();
        assert_eq!(v["jwsDocumentSignature"], Value::from(jws));
        let linhas = v["lines"].as_array().unwrap();
        assert_eq!(linhas.len(), 2);
        assert_eq!(linhas[0]["lineNumber"], 1);
        assert_eq!(linhas[0]["operationType"], "SG");
        assert_eq!(linhas[0]["productCode"], "LIMP");
        assert_eq!(linhas[0]["quantity"].as_f64(), Some(1.5));
        assert_eq!(linhas[0]["unitPrice"].as_f64(), Some(385000.5));
        assert_eq!(linhas[0]["unitPriceBase"].as_f64(), Some(385000.5));
        assert_eq!(linhas[0]["creditAmount"].as_f64(), Some(577500.75));
        assert!(linhas[0].get("debitAmount").is_none());
        assert!(linhas[0].get("referenceInfo").is_none());
        assert_eq!(linhas[0]["settlementAmount"], 0);
        assert!(linhas[0].get("taxPointDate").is_none());
        assert_eq!(linhas[0]["taxes"][0]["taxType"], "IVA");
        assert_eq!(linhas[0]["taxes"][0]["taxCountryRegion"], "AO");
        assert_eq!(linhas[0]["taxes"][0]["taxCode"], "NOR");
        assert_eq!(linhas[0]["taxes"][0]["taxPercentage"], 14);
        assert!(linhas[0]["taxes"][0].get("taxExemptionCode").is_none());
        assert_eq!(linhas[1]["quantity"], 1);
        assert_eq!(linhas[1]["taxes"][0]["taxPercentage"], 0);
        assert_eq!(linhas[1]["taxes"][0]["taxExemptionCode"], "M00");
        assert_eq!(linhas[1]["taxes"][0]["taxContribution"], 0);
        let soma: f64 = linhas.iter().map(|x| x["taxes"][0]["taxContribution"].as_f64().unwrap()).sum();
        assert!((soma - 80850.11).abs() < 0.001);
        assert!(linhas[1]["taxes"][0].get("taxExemptionReason").is_none());
        assert_eq!(v["documentTotals"]["taxPayable"].as_f64(), Some(80850.11));
        assert_eq!(v["documentTotals"]["netTotal"].as_f64(), Some(578500.75));
        assert_eq!(v["documentTotals"]["grossTotal"].as_f64(), Some(659350.86));
        assert!(v.get("paymentReceipt").is_none());

        // nota de crédito: débito na linha e referência ao documento base
        let n = json_documento(&c, nc).unwrap();
        assert_eq!(n["documentType"], "NC");
        let nl = n["lines"].as_array().unwrap();
        assert_eq!(nl[0]["debitAmount"].as_f64(), Some(385000.5));
        assert!(nl[0].get("creditAmount").is_none());
        assert_eq!(nl[0]["referenceInfo"]["reference"], "FT FT2026A/2");
        assert_eq!(nl[0]["referenceInfo"]["reason"], "Erro de facturação");
        assert!(json_documento(&c, 9999).is_err());
    }

    #[test]
    fn recibo_com_payment_receipt_e_sem_linhas() {
        let c = base(true);
        let d = hoje_t(&c);
        let f1 = emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 1000)]).unwrap();
        let rec = emitir_recibo(&c, None, 4, &d, Some(1), "Transferência bancária", Some("TB1"), &[ItemIn { documento_id: f1, valor_cent: 1000 }]).unwrap();
        let v = json_recibo(&c, rec).unwrap();
        assert_eq!(v["documentNo"], "RG RG2026A/1");
        assert_eq!(v["documentType"], "RG");
        assert_eq!(v["customerTaxID"], "5001234567");
        assert!(v.get("lines").is_none());
        let origem = &v["paymentReceipt"]["sourceDocuments"][0];
        assert_eq!(origem["lineNo"], 1);
        assert_eq!(origem["sourceDocumentID"]["OriginatingON"], "FT FT2026A/1");
        assert_eq!(origem["sourceDocumentID"]["documentDate"], Value::from(d));
        assert_eq!(origem["creditAmount"].as_f64(), Some(8.77));
        assert!(v["paymentReceipt"].get("paymentMethod").is_none());
        assert_eq!(v["documentTotals"]["taxPayable"].as_f64(), Some(1.23));
        assert_eq!(v["documentTotals"]["netTotal"].as_f64(), Some(8.77));
        assert_eq!(v["documentTotals"]["grossTotal"], 10);
        assert!(json_recibo(&c, 9999).is_err());
    }

    #[test]
    fn pedidos_e_assinaturas_dos_servicos() {
        let c = base(true);
        let chave = crate::cmds::chave_activa(&c).unwrap();
        let publica = RsaPublicKey::from(&chave);
        let software = serde_json::from_str::<Value>(&software_json(&c, VERSAO)).unwrap();
        let ctx = Contexto { nif: "5003085775", software: &software, chave: &chave };

        // registarFactura: sem jwsSignature no pedido
        let p = montar_pedido(&ctx, json!({"documentNo": "X"}), "uuid-1", "2026-12-05T10:00:00Z");
        assert_eq!(p["schemaVersion"], ESQUEMA);
        assert_eq!(p["submissionUUID"], "uuid-1");
        assert_eq!(p["taxRegistrationNumber"], "5003085775");
        assert_eq!(p["submissionTimeStamp"], "2026-12-05T10:00:00Z");
        assert_eq!(p["numberOfEntries"], 1);
        assert_eq!(p["documents"].as_array().unwrap().len(), 1);
        assert_eq!(p["softwareInfo"]["softwareInfoDetail"]["productId"], "DH s.fact");
        assert!(p["softwareInfo"]["jwsSoftwareSignature"].as_str().is_some());
        assert!(p.get("jwsSignature").is_none());

        // obterEstado: o jwsSignature assina taxRegistrationNumber e requestID
        let q = montar_consulta(&ctx, "uuid-2", "2026-12-05T10:00:00Z", "202500000010689").unwrap();
        assert_eq!(q["requestID"], "202500000010689");
        assert_eq!(q["submissionUUID"], "uuid-2");
        assert_eq!(q["softwareInfo"]["softwareInfoDetail"]["productVersion"], VERSAO);
        let assinado = assinatura::verificar_jws(q["jwsSignature"].as_str().unwrap(), &publica).unwrap();
        assert_eq!(assinado["requestID"], "202500000010689");
        assert_eq!(assinado["taxRegistrationNumber"], "5003085775");
        assert_eq!(assinado.as_object().unwrap().len(), 2);

        // solicitarSerie: o jwsSignature assina NIF, estabelecimento, ano e tipo
        let s = montar_pedido_serie(&ctx, "2026-12-05T10:00:00Z", 2027, "FT", "10").unwrap();
        assert_eq!(s["seriesYear"], 2027);
        assert_eq!(s["documentType"], "FT");
        assert_eq!(s["establishmentNumber"], "10");
        assert_eq!(s["seriesContingencyIndicator"], "N");
        assert_eq!(s["taxRegistrationNumber"], "5003085775");
        let assinado = assinatura::verificar_jws(s["jwsSignature"].as_str().unwrap(), &publica).unwrap();
        assert_eq!(assinado["taxRegistrationNumber"], "5003085775");
        assert_eq!(assinado["establishmentNumber"], "10");
        assert_eq!(assinado["seriesYear"], 2027);
        assert_eq!(assinado["documentType"], "FT");
        assert_eq!(assinado.as_object().unwrap().len(), 4);
    }

    // ---- respostas (os exemplos vêm da documentação oficial)

    #[test]
    fn leitura_das_respostas_de_registo() {
        let r = |e: u16, c: &str| interpretar_registo(&RespostaHttp { estado: e, corpo: c.to_string() });
        // exemplo oficial de sucesso
        assert_eq!(r(200, r#"{"requestID":"202500000010689","errorList":[]}"#), ResultadoEnvio::Aceite("202500000010689".to_string()));
        assert_eq!(r(200, r#"{"requestID":123456789012345,"errorList":[]}"#), ResultadoEnvio::Aceite("123456789012345".to_string()));
        // o texto vazio numa lista de erros não conta
        assert_eq!(r(200, r#"{"requestID":"R1","errorList":[""]}"#), ResultadoEnvio::Aceite("R1".to_string()));
        assert!(matches!(r(200, "{}"), ResultadoEnvio::Repetir(_)));
        assert!(matches!(r(200, "não é json"), ResultadoEnvio::Repetir(_)));
        assert_eq!(
            r(200, r#"{"errorList":[{"idError":"E13","descriptionError":"Falta a referência"}]}"#),
            ResultadoEnvio::Rejeitado("E13: Falta a referência".to_string())
        );
        // erros com HTTP 400
        assert_eq!(
            r(400, r#"{"errorList":[{"idError":"E26","descriptionError":"Utilização incorrecta do campo lines"},{"idError":"E12","descriptionError":"Linha repetida"}]}"#),
            ResultadoEnvio::Rejeitado("E26: Utilização incorrecta do campo lines; E12: Linha repetida".to_string())
        );
        assert_eq!(r(422, "campo em falta"), ResultadoEnvio::Rejeitado("campo em falta".to_string()));
        for e in [401, 403, 404, 408, 429, 500, 502, 503] {
            assert!(matches!(r(e, ""), ResultadoEnvio::Repetir(_)), "{}", e);
        }
        match r(400, &"x".repeat(1000)) {
            ResultadoEnvio::Rejeitado(m) => assert_eq!(m.chars().count(), 400),
            outro => panic!("{:?}", outro),
        }
    }

    #[test]
    fn pedido_repetido_e_recusa_do_pedido_inteiro() {
        let resp_de = |e: u16, c: &str| RespostaHttp { estado: e, corpo: c.to_string() };
        assert_eq!(
            interpretar_registo(&resp_de(400, r#"{"requestID":"R1","errorList":[{"idError":"E99","descriptionError":"repetido"}]}"#)),
            ResultadoEnvio::Aceite("R1".to_string())
        );
        let estado = |c: &str| interpretar_estado(&resp_de(200, c), "FT A/1");
        assert_eq!(
            estado(r#"{"resultCode":"2","documentStatusList":[],"requestErrorList":[{"errorCode":"E40","errorDescription":"Assinatura"}]}"#),
            ResultadoEstado::Rejeitado("E40: Assinatura".to_string())
        );
        assert_eq!(estado(r#"{"resultCode":2,"documentStatusList":[],"requestErrorList":[{"errorCode":"E09"}]}"#), ResultadoEstado::Validado);
    }

    #[test]
    fn leitura_das_respostas_de_estado() {
        let r = |e: u16, c: &str| interpretar_estado(&RespostaHttp { estado: e, corpo: c.to_string() }, "FT A/1");
        // resultCode 0: concluído sem inválidas
        assert_eq!(
            r(200, r#"{"requestID":"R","resultCode":0,"documentStatusList":[{"documentNo":"FT A/1","documentStatus":"V"}]}"#),
            ResultadoEstado::Validado
        );
        // resultCode 1: válidas e inválidas; vale o documento pedido
        assert_eq!(
            r(200, r#"{"resultCode":1,"documentStatusList":[{"documentNo":"FT A/2","documentStatus":"I","errorList":[{"idError":"E01","descriptionError":"x"}]},{"documentNo":"FT A/1","documentStatus":"V"}]}"#),
            ResultadoEstado::Validado
        );
        // resultCode 2 (também aceite como texto): sem válidas
        assert_eq!(
            r(200, r#"{"resultCode":"2","documentStatusList":[{"documentNo":"FT A/1","documentStatus":"I","errorList":[{"idError":"E10","descriptionError":"Total errado"}]}]}"#),
            ResultadoEstado::Rejeitado("E10: Total errado".to_string())
        );
        assert_eq!(
            r(200, r#"{"resultCode":2,"documentStatusList":[{"documentNo":"FT A/1","documentStatus":"I"}]}"#),
            ResultadoEstado::Rejeitado("A AGT considerou o documento inválido.".to_string())
        );
        // E09: já validado noutro pedido (successRequestID)
        assert_eq!(
            r(200, r#"{"resultCode":2,"successRequestID":"R0","documentStatusList":[{"documentNo":"FT A/1","documentStatus":"I","errorList":[{"idError":"E09","descriptionError":"duplicado"}]}]}"#),
            ResultadoEstado::Validado
        );
        // 8 em curso, 7 pedido prematuro ou repetido, 9 cancelado
        assert_eq!(r(200, r#"{"requestID":"R","resultCode":8}"#), ResultadoEstado::EmCurso);
        assert_eq!(r(200, r#"{"requestID":"R","resultCode":7}"#), ResultadoEstado::EmCurso);
        assert!(matches!(r(200, r#"{"resultCode":9}"#), ResultadoEstado::Rejeitado(_)));
        // um só documento na lista, com outro número: é o do pedido
        assert_eq!(r(200, r#"{"resultCode":0,"documentStatusList":[{"documentNo":"OUTRO","documentStatus":"V"}]}"#), ResultadoEstado::Validado);
        // respostas que não se conseguem ler
        assert!(matches!(r(200, "{}"), ResultadoEstado::Falha(_)));
        assert!(matches!(r(200, r#"{"resultCode":0,"documentStatusList":[]}"#), ResultadoEstado::Falha(_)));
        assert!(matches!(r(200, r#"{"resultCode":0,"documentStatusList":[{"documentNo":"FT A/1","documentStatus":"X"}]}"#), ResultadoEstado::Falha(_)));
        assert!(matches!(r(200, "lixo"), ResultadoEstado::Falha(_)));
        assert!(matches!(r(500, ""), ResultadoEstado::Falha(_)));
    }

    #[test]
    fn leitura_das_respostas_de_serie() {
        let r = |e: u16, c: &str| interpretar_serie(&RespostaHttp { estado: e, corpo: c.to_string() });
        // exemplo oficial de resposta do solicitarSerie
        assert_eq!(
            r(200, r#"{"resultCode":1,"errorList":[""],"seriesFEResult":{"seriesCode":"LD6325S2042N","authorizedQuantity":"999999999999","firstDocumentNo":"1","lastDocumentNo":"999999999999"}}"#),
            ResultadoSerie::Criada { codigo: "LD6325S2042N".to_string(), primeiro: "1".to_string(), ultimo: "999999999999".to_string() }
        );
        assert_eq!(
            r(400, r#"{"errorList":[{"idError":"E50","descriptionError":"Série já existe"}]}"#),
            ResultadoSerie::Recusada("E50: Série já existe".to_string())
        );
        assert!(matches!(r(200, r#"{"errorList":[{"idError":"E50","descriptionError":"x"}]}"#), ResultadoSerie::Recusada(_)));
        assert!(matches!(r(200, r#"{"resultCode":1}"#), ResultadoSerie::Repetir(_)));
        assert!(matches!(r(200, "lixo"), ResultadoSerie::Repetir(_)));
        assert!(matches!(r(401, ""), ResultadoSerie::Repetir(_)));
        assert!(matches!(r(503, ""), ResultadoSerie::Repetir(_)));
    }

    // ---- fila

    #[test]
    fn gatilhos_criam_uma_linha_por_documento_e_recibo() {
        let c = base(true);
        let d = hoje_t(&c);
        assert_eq!(listar(&c, None).unwrap().len(), 0);
        let f1 = emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 1000)]).unwrap();
        emitir_recibo(&c, None, 4, &d, Some(1), "Numerário", None, &[ItemIn { documento_id: f1, valor_cent: 500 }]).unwrap();
        let v = listar(&c, None).unwrap();
        assert_eq!(v.len(), 2);
        // mais recentes primeiro
        assert_eq!(v[0].tipo, "recibo");
        assert_eq!(v[0].documento_no, "RG RG2026A/1");
        assert_eq!(v[1].tipo, "documento");
        assert_eq!(v[1].estado, "pendente");
        assert_eq!(v[1].tentativas, 0);
        assert_eq!(v[1].cliente_nome, "Cliente X");
        assert_eq!(listar(&c, Some("validado")).unwrap().len(), 0);
        assert_eq!(estado(&c, VERSAO).unwrap().pendentes, 2);
    }

    #[test]
    fn envio_aceite_e_depois_validado() {
        let c = base(true);
        configurar(&c);
        let d = hoje_t(&c);
        let f1 = emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 1000)]).unwrap();
        emitir_recibo(&c, None, 4, &d, Some(1), "Numerário", None, &[ItemIn { documento_id: f1, valor_cent: 500 }]).unwrap();

        let t = Falso::novo(vec![
            resp(200, r#"{"requestID":"202500000010689","errorList":[]}"#),
            resp(200, r#"{"requestID":"202500000010690","errorList":[]}"#),
        ]);
        let r = enviar_tudo(&c, &t);
        assert_eq!((r.enviados, r.rejeitados, r.por_repetir), (2, 0, 0));
        {
            let pedidos = t.pedidos.borrow();
            assert_eq!(pedidos.len(), 2);
            assert_eq!(pedidos[0].0, format!("{}/registarFactura", URL));
            let corpo: Value = serde_json::from_str(&pedidos[0].1).unwrap();
            assert_eq!(corpo["documents"][0]["documentNo"], "FT FT2026A/1");
            assert_eq!(corpo["taxRegistrationNumber"], "5003085775");
            assert!(corpo.get("jwsSignature").is_none());
            let corpo2: Value = serde_json::from_str(&pedidos[1].1).unwrap();
            assert_eq!(corpo2["documents"][0]["documentType"], "RG");
            assert_ne!(corpo["submissionUUID"], corpo2["submissionUUID"]);
        }
        let (est, tent, sub, msg) = linha_envio(&c, "FT FT2026A/1");
        assert_eq!((est.as_str(), tent), ("enviado", 1));
        assert_eq!(sub.as_deref(), Some("202500000010689"));
        assert!(msg.is_none());
        assert_eq!(linha_envio(&c, "RG RG2026A/1").2.as_deref(), Some("202500000010690"));
        // nada por enviar
        assert_eq!(enviar_tudo(&c, &Falso::novo(vec![])).enviados, 0);

        // consulta do estado: o documento passa a validado, o recibo continua em curso
        let t = Falso::novo(vec![
            resp(200, r#"{"requestID":"202500000010689","resultCode":0,"documentStatusList":[{"documentNo":"FT FT2026A/1","documentStatus":"V"}]}"#),
            resp(200, r#"{"requestID":"202500000010690","resultCode":8}"#),
        ]);
        let r = consultar_tudo(&c, &t);
        assert_eq!((r.validados, r.em_curso, r.rejeitados, r.falhas), (1, 1, 0, 0));
        {
            let pedidos = t.pedidos.borrow();
            assert_eq!(pedidos[0].0, format!("{}/obterEstado", URL));
            let corpo: Value = serde_json::from_str(&pedidos[0].1).unwrap();
            assert_eq!(corpo["requestID"], "202500000010689");
        }
        assert_eq!(linha_envio(&c, "FT FT2026A/1").0, "validado");
        assert_eq!(linha_envio(&c, "RG RG2026A/1").0, "enviado");
        let e = estado(&c, VERSAO).unwrap();
        assert_eq!((e.pendentes, e.enviados, e.validados, e.rejeitados), (0, 1, 1, 0));
        // só os enviados voltam a ser consultados
        let t = Falso::novo(vec![resp(200, r#"{"resultCode":0,"documentStatusList":[{"documentNo":"RG RG2026A/1","documentStatus":"V"}]}"#)]);
        consultar_tudo(&c, &t);
        assert_eq!(t.pedidos.borrow().len(), 1);
        assert_eq!(linha_envio(&c, "RG RG2026A/1").0, "validado");
    }

    #[test]
    fn rejeitado_repetir_e_falha_de_ligacao() {
        let c = base(true);
        configurar(&c);
        let d = hoje_t(&c);
        emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 1000)]).unwrap();
        emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 1000)]).unwrap();
        emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 1000)]).unwrap();

        let t = Falso::novo(vec![
            resp(400, r#"{"errorList":[{"idError":"E13","descriptionError":"Falta a referência"}]}"#),
            resp(500, "erro interno"),
            resp(200, r#"{"requestID":"R3","errorList":[]}"#),
        ]);
        let r = enviar_tudo(&c, &t);
        assert_eq!((r.enviados, r.rejeitados, r.por_repetir), (1, 1, 1));
        assert!(r.mensagem.as_deref().unwrap().contains("500"));
        let (est, tent, _, msg) = linha_envio(&c, "FT FT2026A/1");
        assert_eq!((est.as_str(), tent), ("rejeitado", 1));
        assert_eq!(msg.as_deref(), Some("E13: Falta a referência"));
        let (est, tent, _, msg) = linha_envio(&c, "FT FT2026A/2");
        assert_eq!((est.as_str(), tent), ("pendente", 1));
        assert!(msg.unwrap().contains("500"));
        assert_eq!(linha_envio(&c, "FT FT2026A/3").0, "enviado");

        // sem ligação: tenta a primeira e pára
        let t = Falso::novo(vec![Err("Sem ligação à AGT: teste".to_string())]);
        let r = enviar_tudo(&c, &t);
        assert_eq!(r.por_repetir, 1);
        assert_eq!(t.pedidos.borrow().len(), 1);
        let (est, tent, _, msg) = linha_envio(&c, "FT FT2026A/2");
        assert_eq!((est.as_str(), tent), ("pendente", 2));
        assert!(msg.unwrap().contains("Sem ligação"));
        // o reenvio leva o mesmo submissionUUID
        let uuid = linha_envio(&c, "FT FT2026A/2").2.unwrap();
        assert!(t.pedidos.borrow()[0].1.contains(&uuid));

        // um rejeitado não volta à fila sozinho, mas pode voltar a pedido
        assert_eq!(enviar_tudo(&c, &Falso::novo(vec![])).enviados, 1);
        assert_eq!(linha_envio(&c, "FT FT2026A/1").0, "rejeitado");
        let id: i64 = c.query_row("SELECT id FROM envio WHERE documento_no = 'FT FT2026A/1'", [], |r| r.get(0)).unwrap();
        tentar_de_novo(&c, id).unwrap();
        let (est, _, _, msg) = linha_envio(&c, "FT FT2026A/1");
        assert_eq!(est, "pendente");
        assert!(msg.is_none());
        assert!(tentar_de_novo(&c, id).is_err()); // já não está rejeitado
        assert!(tentar_de_novo(&c, 9999).is_err());
    }

    #[test]
    fn estado_rejeitado_na_consulta_e_falha_de_ligacao() {
        let c = base(true);
        configurar(&c);
        let d = hoje_t(&c);
        emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 1000)]).unwrap();
        emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 1000)]).unwrap();
        enviar_tudo(&c, &Falso::novo(vec![resp(200, r#"{"requestID":"A","errorList":[]}"#), resp(200, r#"{"requestID":"B","errorList":[]}"#)]));
        let t = Falso::novo(vec![
            resp(200, r#"{"resultCode":2,"documentStatusList":[{"documentNo":"FT FT2026A/1","documentStatus":"I","errorList":[{"idError":"E10","descriptionError":"Total errado"}]}]}"#),
            Err("Sem ligação à AGT: x".to_string()),
        ]);
        let r = consultar_tudo(&c, &t);
        assert_eq!((r.rejeitados, r.falhas), (1, 1));
        let (est, _, _, msg) = linha_envio(&c, "FT FT2026A/1");
        assert_eq!(est, "rejeitado");
        assert_eq!(msg.as_deref(), Some("E10: Total errado"));
        // a falha de ligação deixa o envio como estava, com a mensagem
        let (est, _, _, msg) = linha_envio(&c, "FT FT2026A/2");
        assert_eq!(est, "enviado");
        assert!(msg.unwrap().contains("Sem ligação"));
    }

    #[test]
    fn sem_configuracao_nao_envia() {
        let c = base(true);
        let d = hoje_t(&c);
        emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 1000)]).unwrap();
        assert!(preparar_envios(&c, VERSAO, LOTE).err().unwrap().contains("ligação"));
        assert!(preparar_consultas(&c, VERSAO, LOTE).is_err());
        assert_eq!(linha_envio(&c, "FT FT2026A/1").1, 0);
        // só com o endereço e o software, faltam as credenciais
        guardar_ligacao(&c, "homologacao", URL, false, "u", Some("s")).unwrap();
        c.execute("DELETE FROM configuracao WHERE chave = 'agt_senha'", []).unwrap();
        importar_software(&c, &software_json(&c, VERSAO), VERSAO).unwrap();
        assert!(preparar_envios(&c, VERSAO, LOTE).err().unwrap().contains("senha"));
    }

    #[test]
    fn atrasados_ha_mais_de_24_horas() {
        let c = base(true);
        configurar(&c);
        let d = hoje_t(&c);
        emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 1000)]).unwrap();
        emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 1000)]).unwrap();
        assert_eq!(estado(&c, VERSAO).unwrap().atrasados, 0);
        c.execute("UPDATE envio SET criado_em = '2020-01-01T00:00:00Z' WHERE documento_no = 'FT FT2026A/1'", []).unwrap();
        assert_eq!(estado(&c, VERSAO).unwrap().atrasados, 1);
        // depois de enviado já não conta
        enviar_tudo(&c, &Falso::novo(vec![]));
        assert_eq!(estado(&c, VERSAO).unwrap().atrasados, 0);
    }

    #[test]
    fn so_um_pedido_de_cada_vez() {
        let a = EmCurso::tentar().unwrap();
        assert!(EmCurso::tentar().is_err());
        drop(a);
        let b = EmCurso::tentar().unwrap();
        drop(b);
    }

    // ---- séries

    #[test]
    fn serie_pedida_a_agt_fica_registada_no_fiskora() {
        let c = base(true);
        configurar(&c);
        let p = pedido("FT", 2027);
        let (url, corpo) = preparar_serie(&c, VERSAO, &p).unwrap();
        assert_eq!(url, format!("{}/solicitarSerie", URL));
        let v: Value = serde_json::from_str(&corpo).unwrap();
        assert_eq!(v["seriesYear"], 2027);
        assert_eq!(v["documentType"], "FT");
        assert_eq!(v["establishmentNumber"], "10");
        assert_eq!(v["seriesContingencyIndicator"], "N");
        assert!(v["jwsSignature"].as_str().is_some());

        let resposta = RespostaHttp {
            estado: 200,
            corpo: r#"{"resultCode":1,"errorList":[""],"seriesFEResult":{"seriesCode":"FT6325S2027N","authorizedQuantity":"999999999999","firstDocumentNo":"1","lastDocumentNo":"999999999999"}}"#.to_string(),
        };
        let s = concluir_serie(&c, &p, interpretar_serie(&resposta)).unwrap();
        assert_eq!(s.codigo, "FT6325S2027N");
        assert_eq!(s.tipo_documento, "FT");
        assert_eq!(s.ano, 2027);
        assert_eq!(s.ultimo, "999999999999");
        let n: i64 = c
            .query_row(
                "SELECT count(*) FROM serie WHERE codigo = 'FT6325S2027N' AND tipo_documento = 'FT' AND ano = 2027 AND estabelecimento_id = 1 AND activa = 1",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 1);

        // a mesma série outra vez: já está registada
        let outra = ResultadoSerie::Criada { codigo: "FT6325S2027N".to_string(), primeiro: "1".to_string(), ultimo: "99".to_string() };
        assert!(concluir_serie(&c, &p, outra).unwrap_err().contains("já está registada"));
        // a gama não começa em 1
        let tarde = ResultadoSerie::Criada { codigo: "FT9999".to_string(), primeiro: "100".to_string(), ultimo: "199".to_string() };
        assert!(concluir_serie(&c, &p, tarde).unwrap_err().contains("a partir de 1"));
        // código com caracteres estranhos
        let estranho = ResultadoSerie::Criada { codigo: "FT 99/9".to_string(), primeiro: "1".to_string(), ultimo: "9".to_string() };
        assert!(concluir_serie(&c, &p, estranho).is_err());
        // recusada e a repetir
        assert!(concluir_serie(&c, &p, ResultadoSerie::Recusada("E50: x".to_string())).unwrap_err().starts_with("A AGT recusou"));
        assert_eq!(concluir_serie(&c, &p, ResultadoSerie::Repetir("sem rede".to_string())).unwrap_err(), "sem rede");
        // nada mais foi registado
        let total: i64 = c.query_row("SELECT count(*) FROM serie WHERE codigo LIKE 'FT6325%' OR codigo LIKE 'FT9999%'", [], |r| r.get(0)).unwrap();
        assert_eq!(total, 1);
    }

    #[test]
    fn pedido_de_serie_valida_antes_de_enviar() {
        let c = base(true);
        configurar(&c);
        assert!(preparar_serie(&c, VERSAO, &pedido("XX", 2027)).is_err());
        assert!(preparar_serie(&c, VERSAO, &pedido("FT", 1999)).is_err());
        assert!(preparar_serie(&c, VERSAO, &pedido("FT", 2101)).is_err());
        let mut p = pedido("FT", 2027);
        p.numero_estabelecimento = "  ".to_string();
        assert!(preparar_serie(&c, VERSAO, &p).is_err());
        let mut p = pedido("FT", 2027);
        p.estabelecimento_id = 99;
        assert!(preparar_serie(&c, VERSAO, &p).unwrap_err().contains("estabelecimento"));
        for tipo in TIPOS_SERIE {
            assert!(preparar_serie(&c, VERSAO, &pedido(tipo, 2027)).is_ok(), "{}", tipo);
        }
        // sem configuração
        let c2 = base(true);
        assert!(preparar_serie(&c2, VERSAO, &pedido("FT", 2027)).unwrap_err().contains("ligação"));
    }
}

/// Mais de 60 dias sem conseguir comunicar um documento à AGT pára a emissão de novas facturas.
/// Só se aplica com a ligação à AGT configurada e fora do modo de experiência.
pub fn exigir_comunicacao_em_dia(c: &rusqlite::Connection) -> Result<(), String> {
    if crate::modo::experiencia() {
        return Ok(());
    }
    // Com a chave local não há nada que se possa comunicar à AGT.
    if crate::emissao::chave_e_local(c)? {
        return Ok(());
    }
    crate::emissao::limpar_series_locais(c)?;
    verificar_atraso(c)
}

fn verificar_atraso(c: &rusqlite::Connection) -> Result<(), String> {
    let atrasado: bool = c
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM configuracao WHERE chave = ?1 AND trim(valor) <> '')
                AND EXISTS (SELECT 1 FROM envio WHERE estado = 'pendente'
                    AND criado_em < strftime('%Y-%m-%dT%H:%M:%SZ', 'now', '-60 days'))",
            [CHAVE_UTILIZADOR],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if atrasado {
        return Err("Há documentos por comunicar à AGT há mais de 60 dias. Abra «Envios à AGT», envie-os e volte a tentar.".into());
    }
    Ok(())
}

#[cfg(test)]
mod testes_atraso {
    use super::*;

    #[test]
    fn so_bloqueia_com_ligacao_e_atraso() {
        let mut c = rusqlite::Connection::open_in_memory().unwrap();
        crate::db::migrar(&mut c).unwrap();
        c.execute_batch(
            "PRAGMA foreign_keys = OFF;
             INSERT INTO envio (tipo, documento_id, documento_no, criado_em) VALUES ('documento', 1, 'FT A/1', '2020-01-01T00:00:00Z');",
        )
        .unwrap();
        assert!(verificar_atraso(&c).is_ok());
        c.execute("INSERT INTO configuracao (chave, valor) VALUES (?1, 'x')", [CHAVE_UTILIZADOR]).unwrap();
        assert!(verificar_atraso(&c).is_err());
    }
}

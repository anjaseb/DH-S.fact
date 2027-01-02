//! Dados para imprimir e guardar em PDF os documentos e os recibos, com o código QR da AGT.
//!
//! Tudo o que se imprime vem do que ficou gravado na emissão (nada é recalculado com dados
//! actuais), excepto o contacto da empresa e o número de certificação do programa.
//!
//! QR (especificação da AGT): QR Code modelo 2, correcção de erros M, modo byte, UTF-8, com o URL
//! `https://quiosqueagt.minfin.gov.ao/facturacao-eletronica/consultar-fe?emissor=<NIF>&document=<documentNo>`
//! e cada espaço do documentNo substituído por `%20`. A AGT pede "versão 4 (33x33)", mas esse URL
//! não cabe na versão 4 (62 bytes com correcção M): usa-se a menor versão em que cabe.

use qrcode::{Color, EcLevel, QrCode, Version};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::BTreeMap;

fn es(e: rusqlite::Error) -> String {
    e.to_string()
}

const CHAVE_CERTIFICADO: &str = "software_certificado_agt";

#[derive(Serialize)]
pub struct Entidade {
    pub nome: String,
    pub nif: String,
    pub morada: Option<String>,
    pub pais: Option<String>,
    pub telefone: Option<String>,
    pub email: Option<String>,
}

#[derive(Serialize)]
pub struct LinhaFolha {
    pub codigo: String,
    pub descricao: String,
    pub unidade: String,
    pub quantidade_milesimos: i64,
    pub preco_unit_cent: i64,
    pub taxa_iva_bp: i64,
    pub valor_linha_cent: i64,
    pub codigo_isencao: Option<String>,
}

#[derive(Serialize)]
pub struct ResumoImposto {
    pub codigo_iva: String,
    pub taxa_iva_bp: i64,
    pub codigo_isencao: Option<String>,
    pub motivo_isencao: Option<String>,
    pub incidencia_cent: i64,
    pub iva_cent: i64,
}

#[derive(Serialize)]
pub struct ItemFolha {
    pub documento_no: String,
    pub valor_cent: i64,
}

#[derive(Serialize)]
pub struct PagamentoFolha {
    pub forma: String,
    pub referencia: Option<String>,
    pub itens: Vec<ItemFolha>,
    pub retido_cent: i64,
    pub cativo_cent: i64,
}

#[derive(Serialize)]
pub struct Qr {
    pub url: String,
    pub versao: usize,
    pub largura: usize,
    /// Um carácter por módulo, linha a linha: '1' escuro, '0' claro.
    pub modulos: String,
}

#[derive(Serialize)]
pub struct Software {
    pub nome: String,
    pub versao: String,
    pub certificado: Option<String>,
}

#[derive(Serialize)]
pub struct Folha {
    /// Nota de crédito pelo valor total do documento de origem (senão é rectificação).
    pub anulacao: bool,
    pub tipo: String,
    pub titulo: String,
    pub documento_no: String,
    pub data_documento: String,
    pub data_registo: String,
    pub empresa: Entidade,
    pub estabelecimento: Option<String>,
    pub cliente: Entidade,
    pub linhas: Vec<LinhaFolha>,
    pub impostos: Vec<ResumoImposto>,
    pub total_sem_iva_cent: i64,
    pub total_iva_cent: i64,
    pub total_cent: i64,
    pub referencia: Option<String>,
    pub motivo: Option<String>,
    pub pagamento: Option<PagamentoFolha>,
    pub qr: Qr,
    pub software: Software,
    /// Extracto da assinatura do documento (4 caracteres), exigido no documento impresso (art. 10.º do
    /// Regime Jurídico das Facturas). Convenção provisória: posições 1, 11, 21 e 31 da assinatura.
    pub codigo_hash: Option<String>,
    /// Logótipo da empresa (endereço `data:`); sem ele, a interface mostra o monograma «DH».
    pub logo: Option<String>,
    /// Emitido em contingência e ainda não validado pela AGT: leva a menção obrigatória.
    pub contingencia: bool,
    /// Já foi impresso antes: leva «2.ª via» em vez de «original» (art. 7.º, n.os 4 e 5).
    pub reimpressao: bool,
    /// Data e hora (`AAAA-MM-DDTHH:MM`) e local da entrega ou prestação; só em FT, FR e FA.
    pub operacao_em: Option<String>,
    pub operacao_local: Option<String>,
    pub repasse: bool,
    /// Retenção na fonte da factura (0 quando não há).
    pub retencao_cent: i64,
}

fn ja_impresso(c: &Connection, tipo: &str, id: i64) -> Result<bool, String> {
    c.query_row(
        "SELECT EXISTS (SELECT 1 FROM impressao_feita WHERE tipo = ?1 AND origem_id = ?2)",
        params![tipo, id],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

/// Regista uma impressão; devolve verdadeiro se não era a primeira.
pub(crate) fn registar_impressao(c: &Connection, tipo: &str, id: i64) -> Result<bool, String> {
    c.execute("INSERT OR IGNORE INTO impressao_feita (tipo, origem_id) VALUES (?1, ?2)", params![tipo, id])
        .map(|novas| novas == 0)
        .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- QR

pub fn url_qr(nif_emissor: &str, documento_no: &str) -> String {
    format!(
        "https://quiosqueagt.minfin.gov.ao/facturacao-eletronica/consultar-fe?emissor={}&document={}",
        nif_emissor,
        documento_no.replace(' ', "%20")
    )
}

pub fn gerar_qr(url: &str) -> Result<Qr, String> {
    let dados = url.as_bytes();
    let auto = QrCode::with_error_correction_level(dados, EcLevel::M).map_err(|e| format!("QR: {e}"))?;
    // A AGT pede pelo menos a versão 4.
    let versao_auto = (auto.width() - 17) / 4;
    let qr = if versao_auto < 4 {
        QrCode::with_version(dados, Version::Normal(4), EcLevel::M).map_err(|e| format!("QR: {e}"))?
    } else {
        auto
    };
    let largura = qr.width();
    let modulos: String = qr
        .to_colors()
        .iter()
        .map(|c| if *c == Color::Dark { '1' } else { '0' })
        .collect();
    Ok(Qr { url: url.to_string(), versao: (largura - 17) / 4, largura, modulos })
}

// ---------------------------------------------------------------- código hash impresso

/// Quatro caracteres da assinatura do documento (posições 1, 11, 21 e 31, como no regime anterior
/// da AGT/SAF-T), tirados da parte da assinatura do JWS. A confirmar com a AGT na homologação.
pub fn extracto_hash(jws: &str) -> Option<String> {
    let assinatura = jws.split('.').nth(2)?;
    let c: Vec<char> = assinatura.chars().collect();
    if c.len() < 31 {
        return None;
    }
    Some([0usize, 10, 20, 30].iter().map(|i| c[*i]).collect())
}

fn hash_do(conn: &Connection, tabela: &str, id: i64) -> Result<Option<String>, String> {
    // `tabela` vem só do código (documento ou recibo), nunca do utilizador.
    let jws: Option<String> = conn
        .query_row(&format!("SELECT jws FROM {tabela} WHERE id = ?1"), params![id], |r| r.get(0))
        .optional()
        .map_err(es)?;
    Ok(jws.as_deref().and_then(extracto_hash))
}

// ---------------------------------------------------------------- configuração

pub fn certificado(conn: &Connection) -> Result<Option<String>, String> {
    // Só conta o número que vem no instalador. Os testes lêem o da base.
    if !cfg!(test) {
        return Ok(crate::agt::numero_embutido());
    }
    conn.query_row("SELECT valor FROM configuracao WHERE chave = ?1", params![CHAVE_CERTIFICADO], |r| r.get(0))
        .optional()
        .map_err(es)
}

/// Guarda (ou apaga, se vazio) o número de certificação atribuído pela AGT, tal como foi atribuído.
#[cfg(test)]
pub fn guardar_certificado(conn: &Connection, numero: Option<&str>) -> Result<(), String> {
    match numero.map(str::trim).filter(|s| !s.is_empty()) {
        None => {
            conn.execute("DELETE FROM configuracao WHERE chave = ?1", params![CHAVE_CERTIFICADO]).map_err(es)?;
        }
        Some(n) => {
            if n.chars().count() > 40 || !n.chars().all(|c| c.is_ascii_alphanumeric() || "/._- ".contains(c)) {
                return Err("Número de certificação: até 40 caracteres (letras, algarismos e / . _ - espaço).".into());
            }
            conn.execute(
                "INSERT INTO configuracao (chave, valor) VALUES (?1, ?2)
                 ON CONFLICT(chave) DO UPDATE SET valor = excluded.valor",
                params![CHAVE_CERTIFICADO, n],
            )
            .map_err(es)?;
        }
    }
    Ok(())
}

fn software(conn: &Connection, versao: &str) -> Result<Software, String> {
    Ok(Software { nome: "DH s.fact".into(), versao: versao.into(), certificado: certificado(conn)? })
}

fn contacto_empresa(conn: &Connection) -> Result<(Option<String>, Option<String>), String> {
    conn.query_row("SELECT telefone, email FROM empresa WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(es)
}

fn titulo(tipo: &str) -> &'static str {
    match tipo {
        "FT" => "Factura",
        "FR" => "Factura-recibo",
        "FA" => "Factura de adiantamento",
        "NC" => "Nota de crédito",
        "RG" => "Recibo",
        _ => "Documento",
    }
}

fn estabelecimento(conn: &Connection, id: i64) -> Result<Option<String>, String> {
    let r: Option<(String, String)> = conn
        .query_row("SELECT nome, morada FROM estabelecimento WHERE id = ?1", params![id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(es)?;
    Ok(r.map(|(n, m)| format!("{n} · {m}")))
}

// ---------------------------------------------------------------- documentos

pub fn folha_documento(conn: &Connection, id: i64, versao: &str) -> Result<Folha, String> {
    let c: Option<(String, String, String, String, String, String, Option<String>, String, String, String, Option<String>, i64, i64, i64, Option<String>, Option<String>, i64)> = conn
        .query_row(
            "SELECT d.tipo, d.documento_no, d.data_documento, d.data_registo, d.empresa_nome, d.empresa_nif,
                    COALESCE(d.empresa_morada, (SELECT morada FROM empresa WHERE id = 1)),
                    d.cliente_nome, d.cliente_nif, d.cliente_pais, d.cliente_morada,
                    d.total_sem_iva_cent, d.total_iva_cent, d.total_cent, d.motivo,
                    (SELECT r.documento_no FROM documento r WHERE r.id = d.referencia_id), d.estabelecimento_id
             FROM documento d WHERE d.id = ?1",
            params![id],
            |r| {
                Ok((
                    r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?,
                    r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?, r.get(13)?, r.get(14)?, r.get(15)?, r.get(16)?,
                ))
            },
        )
        .optional()
        .map_err(es)?;
    let (tipo, documento_no, data_documento, data_registo, e_nome, e_nif, e_morada, c_nome, c_nif, c_pais, c_morada, liquido, iva, total, motivo, referencia, est_id) =
        c.ok_or("Documento não encontrado.")?;

    let mut st = conn
        .prepare(
            "SELECT codigo, descricao || CASE WHEN desconto_cent > 0 THEN printf(' (desconto %.2f Kz)', desconto_cent / 100.0) ELSE '' END,
                    unidade, quantidade_milesimos, preco_unit_cent, taxa_iva_bp, valor_linha_cent,
                    iva_linha_cent, codigo_iva, codigo_isencao, motivo_isencao
             FROM documento_linha WHERE documento_id = ?1 ORDER BY numero_linha",
        )
        .map_err(es)?;
    let mut linhas = Vec::new();
    let mut grupos: BTreeMap<(String, i64, Option<String>), (Option<String>, i64, i64)> = BTreeMap::new();
    let rows = st
        .query_map(params![id], |r| {
            Ok((
                LinhaFolha {
                    codigo: r.get(0)?,
                    descricao: r.get(1)?,
                    unidade: r.get(2)?,
                    quantidade_milesimos: r.get(3)?,
                    preco_unit_cent: r.get(4)?,
                    taxa_iva_bp: r.get(5)?,
                    valor_linha_cent: r.get(6)?,
                    codigo_isencao: r.get(9)?,
                },
                r.get::<_, i64>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, Option<String>>(10)?,
            ))
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    for (l, iva_linha, codigo_iva, motivo_isencao) in rows {
        let g = grupos
            .entry((codigo_iva, l.taxa_iva_bp, l.codigo_isencao.clone()))
            .or_insert((motivo_isencao, 0, 0));
        g.1 += l.valor_linha_cent;
        g.2 += iva_linha;
        linhas.push(l);
    }
    let impostos = grupos
        .into_iter()
        .map(|((codigo_iva, taxa_iva_bp, codigo_isencao), (motivo_isencao, incidencia_cent, iva_cent))| ResumoImposto {
            codigo_iva,
            taxa_iva_bp,
            codigo_isencao,
            motivo_isencao,
            incidencia_cent,
            iva_cent,
        })
        .collect();

    let (operacao_em, operacao_local): (Option<String>, Option<String>) = conn
        .query_row("SELECT operacao_em, operacao_local FROM documento WHERE id = ?1", params![id], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(es)?;
    let repasse: bool = conn
        .query_row("SELECT EXISTS (SELECT 1 FROM repasse WHERE documento_id = ?1)", params![id], |r| r.get(0))
        .map_err(es)?;
    let (telefone, email) = contacto_empresa(conn)?;
    let qr = gerar_qr(&url_qr(&e_nif, &documento_no))?;
    let anulacao: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM documento n JOIN documento o ON o.id = n.referencia_id
             WHERE n.id = ?1 AND n.total_cent >= o.total_cent)",
            params![id],
            |r| r.get(0),
        )
        .map_err(es)?;
    Ok(Folha {
        anulacao,
        operacao_em,
        operacao_local,
        repasse,
        contingencia: crate::contingencia::pendente(conn, "documento", id)?,
        reimpressao: ja_impresso(conn, "documento", id)?,
        titulo: titulo(&tipo).to_string(),
        tipo,
        documento_no,
        data_documento,
        data_registo,
        empresa: Entidade { nome: e_nome, nif: e_nif, morada: e_morada, pais: None, telefone, email },
        estabelecimento: estabelecimento(conn, est_id)?,
        cliente: Entidade { nome: c_nome, nif: c_nif, morada: c_morada, pais: Some(c_pais), telefone: None, email: None },
        linhas,
        impostos,
        total_sem_iva_cent: liquido,
        total_iva_cent: iva,
        total_cent: total,
        referencia,
        motivo,
        pagamento: None,
        retencao_cent: crate::retencao::de(conn, id)?.map_or(0, |r| r.1),
        qr,
        software: software(conn, versao)?,
        codigo_hash: hash_do(conn, "documento", id)?,
        logo: crate::marca::ler(conn)?,
    })
}

// ---------------------------------------------------------------- recibos

/// Incidência e imposto incluídos num recibo: a parte de cada factura proporcional ao valor liquidado.
fn impostos_do_recibo(conn: &Connection, itens: &[ItemFolha]) -> Result<Vec<ResumoImposto>, String> {
    let mut q = conn
        .prepare(
            "SELECT l.codigo_iva, l.taxa_iva_bp, l.codigo_isencao, MAX(l.motivo_isencao),
                    SUM(l.valor_linha_cent), SUM(l.iva_linha_cent), d.total_cent
             FROM documento d JOIN documento_linha l ON l.documento_id = d.id
             WHERE d.documento_no = ?1 GROUP BY l.codigo_iva, l.taxa_iva_bp, l.codigo_isencao",
        )
        .map_err(es)?;
    let mut soma: Vec<ResumoImposto> = Vec::new();
    for item in itens {
        let grupos = q
            .query_map(params![item.documento_no], |r| {
                Ok((
                    ResumoImposto {
                        codigo_iva: r.get(0)?,
                        taxa_iva_bp: r.get(1)?,
                        codigo_isencao: r.get(2)?,
                        motivo_isencao: r.get(3)?,
                        incidencia_cent: r.get(4)?,
                        iva_cent: r.get(5)?,
                    },
                    r.get::<_, i64>(6)?,
                ))
            })
            .map_err(es)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(es)?;
        for (mut g, total) in grupos {
            if total <= 0 {
                continue;
            }
            let parte = |v: i64| ((i128::from(v) * i128::from(item.valor_cent) + i128::from(total) / 2) / i128::from(total)) as i64;
            g.incidencia_cent = parte(g.incidencia_cent);
            g.iva_cent = parte(g.iva_cent);
            match soma
                .iter_mut()
                .find(|x| x.codigo_iva == g.codigo_iva && x.taxa_iva_bp == g.taxa_iva_bp && x.codigo_isencao == g.codigo_isencao)
            {
                Some(x) => {
                    x.incidencia_cent += g.incidencia_cent;
                    x.iva_cent += g.iva_cent;
                }
                None => soma.push(g),
            }
        }
    }
    Ok(soma)
}

pub fn folha_recibo(conn: &Connection, id: i64, versao: &str) -> Result<Folha, String> {
    let c: Option<(String, String, String, String, String, Option<String>, String, String, String, Option<String>, i64, String, Option<String>, i64)> = conn
        .query_row(
            "SELECT documento_no, data_documento, data_registo, empresa_nome, empresa_nif,
                    COALESCE(empresa_morada, (SELECT morada FROM empresa WHERE id = 1)),
                    cliente_nome, cliente_nif, cliente_pais, cliente_morada, total_cent,
                    forma_pagamento || CASE WHEN id IN (SELECT recibo_id FROM estorno) THEN ' (RECIBO ESTORNADO)' ELSE '' END,
                    referencia_pagamento, estabelecimento_id
             FROM recibo WHERE id = ?1",
            params![id],
            |r| {
                Ok((
                    r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?,
                    r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?, r.get(13)?,
                ))
            },
        )
        .optional()
        .map_err(es)?;
    let (documento_no, data_documento, data_registo, e_nome, e_nif, e_morada, c_nome, c_nif, c_pais, c_morada, total, forma, referencia, est_id) =
        c.ok_or("Recibo não encontrado.")?;
    let mut st = conn
        .prepare("SELECT documento_no, valor_cent FROM recibo_item WHERE recibo_id = ?1 ORDER BY id")
        .map_err(es)?;
    let itens = st
        .query_map(params![id], |r| Ok(ItemFolha { documento_no: r.get(0)?, valor_cent: r.get(1)? }))
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    let (retido_cent, cativo_cent): (i64, i64) = conn
        .query_row(
            "SELECT COALESCE(SUM(retido_cent), 0), COALESCE(SUM(cativo_cent), 0) FROM recibo_retencao WHERE recibo_id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(es)?;
    let (telefone, email) = contacto_empresa(conn)?;
    let qr = gerar_qr(&url_qr(&e_nif, &documento_no))?;
    Ok(Folha {
        anulacao: false,
        operacao_em: None,
        operacao_local: None,
        repasse: false,
        contingencia: crate::contingencia::pendente(conn, "recibo", id)?,
        reimpressao: ja_impresso(conn, "recibo", id)?,
        tipo: "RG".into(),
        titulo: titulo("RG").to_string(),
        documento_no,
        data_documento,
        data_registo,
        empresa: Entidade { nome: e_nome, nif: e_nif, morada: e_morada, pais: None, telefone, email },
        estabelecimento: estabelecimento(conn, est_id)?,
        cliente: Entidade { nome: c_nome, nif: c_nif, morada: c_morada, pais: Some(c_pais), telefone: None, email: None },
        linhas: Vec::new(),
        impostos: impostos_do_recibo(conn, &itens)?,
        total_sem_iva_cent: total,
        total_iva_cent: 0,
        total_cent: total,
        referencia: None,
        motivo: None,
        retencao_cent: 0,
        pagamento: Some(PagamentoFolha { forma, referencia, itens, retido_cent, cativo_cent }),
        qr,
        software: software(conn, versao)?,
        codigo_hash: hash_do(conn, "recibo", id)?,
        logo: crate::marca::ler(conn)?,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn extracto_hash_usa_as_posicoes_1_11_21_31_da_assinatura() {
        // 40 caracteres: A..Z a..n; a assinatura é a 3.ª parte do JWS
        let sig = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmn";
        let jws = format!("cab.corpo.{sig}");
        assert_eq!(extracto_hash(&jws).as_deref(), Some("AKUe"));
        assert_eq!(extracto_hash("cab.corpo.curta"), None);
        assert_eq!(extracto_hash("sem-pontos"), None);
    }
    use crate::documentos::testes::{base, hoje_t, l};
    use crate::documentos::{anular, emitir};
    use crate::recibos::{emitir as emitir_recibo, ItemIn};

    #[test]
    fn url_do_qr_substitui_os_espacos() {
        assert_eq!(
            url_qr("5003085775", "FT FT2026A/1"),
            "https://quiosqueagt.minfin.gov.ao/facturacao-eletronica/consultar-fe?emissor=5003085775&document=FT%20FT2026A/1"
        );
    }

    #[test]
    fn qr_tem_a_forma_certa() {
        let q = gerar_qr(&url_qr("5003085775", "FT FT6325S2C/10006")).unwrap();
        assert!(q.versao >= 4);
        assert_eq!(q.largura, 4 * q.versao + 17);
        assert_eq!(q.modulos.len(), q.largura * q.largura);
        assert_eq!(&q.modulos[..7], "1111111"); // canto do padrão de localização
        // o URL da AGT não cabe na versão 4 com correcção M (62 bytes)
        assert!(q.versao > 4);
        // texto curto: sobe-se à versão 4, como pede a AGT
        assert_eq!(gerar_qr("abc").unwrap().versao, 4);
    }

    #[test]
    fn folha_de_factura_com_resumo_de_impostos() {
        let c = base(true);
        c.execute("UPDATE cliente SET morada = 'Rua A', cidade = 'Moçâmedes' WHERE id = 1", []).unwrap();
        let id = emitir(&c, None, "FT", 1, &hoje_t(&c), Some(1), &[l(1, 1000), l(2, 1000), l(1, 2000)]).unwrap();
        let f = folha_documento(&c, id, "0.8.0").unwrap();
        assert_eq!(f.titulo, "Factura");
        assert_eq!(f.documento_no, "FT FT2026A/1");
        assert_eq!(f.cliente.morada.as_deref(), Some("Rua A, Moçâmedes"));
        assert_eq!(f.empresa.morada.as_deref(), Some("Rua 1"));
        assert_eq!(f.linhas.len(), 3);
        assert_eq!(f.impostos.len(), 2); // 14% e isento (M00)
        let normal = f.impostos.iter().find(|i| i.taxa_iva_bp == 1400).unwrap();
        assert_eq!(normal.incidencia_cent, 38500050 * 3);
        let isento = f.impostos.iter().find(|i| i.taxa_iva_bp == 0).unwrap();
        assert_eq!(isento.codigo_isencao.as_deref(), Some("M00"));
        assert_eq!(isento.iva_cent, 0);
        assert_eq!(f.impostos.iter().map(|i| i.incidencia_cent).sum::<i64>(), f.total_sem_iva_cent);
        assert_eq!(f.impostos.iter().map(|i| i.iva_cent).sum::<i64>(), f.total_iva_cent);
        assert_eq!(f.total_sem_iva_cent + f.total_iva_cent, f.total_cent);
        assert!(f.qr.url.ends_with("document=FT%20FT2026A/1"));
        assert!(f.qr.url.contains("emissor=5003085775"));
        assert!(f.software.certificado.is_none());
        assert_eq!(f.software.versao, "0.8.0");
    }

    #[test]
    fn morada_do_cliente_fica_gravada_no_documento() {
        let c = base(true);
        c.execute("UPDATE cliente SET morada = 'Rua A' WHERE id = 1", []).unwrap();
        let id = emitir(&c, None, "FT", 1, &hoje_t(&c), Some(1), &[l(1, 1000)]).unwrap();
        c.execute("UPDATE cliente SET morada = 'Rua Nova' WHERE id = 1", []).unwrap();
        assert_eq!(folha_documento(&c, id, "x").unwrap().cliente.morada.as_deref(), Some("Rua A"));
        // a nota de crédito repete a morada do documento anulado
        let nc = anular(&c, None, id, 2, "Erro").unwrap();
        let f = folha_documento(&c, nc, "x").unwrap();
        assert_eq!(f.cliente.morada.as_deref(), Some("Rua A"));
        assert_eq!(f.titulo, "Nota de crédito");
        assert_eq!(f.referencia.as_deref(), Some("FT FT2026A/1"));
        assert_eq!(f.motivo.as_deref(), Some("Erro"));
    }

    #[test]
    fn certificado_do_programa() {
        let c = base(true);
        let id = emitir(&c, None, "FT", 1, &hoje_t(&c), Some(1), &[l(1, 1000)]).unwrap();
        assert!(folha_documento(&c, id, "x").unwrap().software.certificado.is_none());
        guardar_certificado(&c, Some("  FE/123/AGT/2026 ")).unwrap();
        assert_eq!(folha_documento(&c, id, "x").unwrap().software.certificado.as_deref(), Some("FE/123/AGT/2026"));
        guardar_certificado(&c, Some("FE/456/AGT/2026")).unwrap(); // substitui
        assert_eq!(certificado(&c).unwrap().as_deref(), Some("FE/456/AGT/2026"));
        assert!(guardar_certificado(&c, Some("com <html>")).is_err());
        guardar_certificado(&c, Some("   ")).unwrap(); // vazio apaga
        assert!(certificado(&c).unwrap().is_none());
    }

    #[test]
    fn folha_de_recibo() {
        let c = base(true);
        let f1 = emitir(&c, None, "FT", 1, &hoje_t(&c), Some(1), &[l(1, 1000)]).unwrap();
        let r = emitir_recibo(
            &c, None, 4, &hoje_t(&c), Some(1), "Transferência bancária", Some("TB-1"),
            &[ItemIn { documento_id: f1, valor_cent: 10_000_000 }],
        )
        .unwrap();
        let f = folha_recibo(&c, r, "0.8.0").unwrap();
        assert_eq!(f.titulo, "Recibo");
        assert_eq!(f.documento_no, "RG RG2026A/1");
        assert_eq!(f.total_cent, 10_000_000);
        assert!(f.linhas.is_empty());
        let p = f.pagamento.unwrap();
        assert_eq!(p.forma, "Transferência bancária");
        assert_eq!(p.referencia.as_deref(), Some("TB-1"));
        assert_eq!(p.itens[0].documento_no, "FT FT2026A/1");
        assert!(f.qr.url.ends_with("document=RG%20RG2026A/1"));
    }

    #[test]
    fn documentos_inexistentes() {
        let c = base(true);
        assert!(folha_documento(&c, 99, "x").is_err());
        assert!(folha_recibo(&c, 99, "x").is_err());
    }
}

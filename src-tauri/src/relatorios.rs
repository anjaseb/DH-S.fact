//! Passo 10: relatórios para o contabilista e para a declaração de IVA.
//!
//! Regras:
//! - os valores vêm do que ficou gravado em cada documento: nada se recalcula com dados actuais;
//! - as notas de crédito entram com sinal negativo. Uma factura e a nota de crédito que a anula, no
//!   mesmo período, somam zero; se a nota de crédito for de um período posterior, corrige esse período;
//! - o relatório "Por receber" é a situação de hoje, não de um período. O DH s.fact ainda não guarda
//!   datas de vencimento: a idade conta-se desde a data do documento.

use rusqlite::{params, Connection};
use serde::Serialize;

fn es(e: rusqlite::Error) -> String {
    e.to_string()
}

/// Verifica as duas datas (AAAA-MM-DD, existentes no calendário) e que a inicial não é posterior à final.
pub fn validar_periodo(conn: &Connection, inicio: &str, fim: &str) -> Result<(), String> {
    for (d, campo) in [(inicio, "Data inicial"), (fim, "Data final")] {
        let normal: Option<String> = conn
            .query_row("SELECT date(?1)", params![d], |r| r.get(0))
            .map_err(es)?;
        if normal.as_deref() != Some(d) {
            return Err(format!("{campo}: data inválida (use AAAA-MM-DD)."));
        }
    }
    if inicio > fim {
        return Err("A data inicial não pode ser posterior à data final.".into());
    }
    Ok(())
}

// ---------------------------------------------------------------- resumo do IVA

#[derive(Serialize)]
pub struct LinhaIva {
    pub codigo_iva: String,
    pub taxa_iva_bp: i64,
    pub codigo_isencao: Option<String>,
    pub motivo_isencao: Option<String>,
    pub linhas: i64,
    pub incidencia_cent: i64,
    pub iva_cent: i64,
}

const SQL_IVA: &str = "SELECT l.codigo_iva, l.taxa_iva_bp, l.codigo_isencao, l.motivo_isencao, COUNT(*),
        COALESCE(SUM(CASE WHEN d.tipo = 'NC' THEN -l.valor_linha_cent ELSE l.valor_linha_cent END), 0),
        COALESCE(SUM(CASE WHEN d.tipo = 'NC' THEN -l.iva_linha_cent ELSE l.iva_linha_cent END), 0)
    FROM documento_linha l JOIN documento d ON d.id = l.documento_id
    WHERE d.data_documento >= ?1 AND d.data_documento <= ?2 AND d.id NOT IN (SELECT id FROM documento_substituido)
    GROUP BY l.codigo_iva, l.taxa_iva_bp, l.codigo_isencao, l.motivo_isencao
    ORDER BY l.taxa_iva_bp DESC, l.codigo_iva, l.codigo_isencao";

/// Incidência e IVA por taxa (e por motivo de isenção) no período.
pub fn iva(conn: &Connection, inicio: &str, fim: &str) -> Result<Vec<LinhaIva>, String> {
    validar_periodo(conn, inicio, fim)?;
    let mut st = conn.prepare(SQL_IVA).map_err(es)?;
    let v = st
        .query_map(params![inicio, fim], |r| {
            Ok(LinhaIva {
                codigo_iva: r.get(0)?,
                taxa_iva_bp: r.get(1)?,
                codigo_isencao: r.get(2)?,
                motivo_isencao: r.get(3)?,
                linhas: r.get(4)?,
                incidencia_cent: r.get(5)?,
                iva_cent: r.get(6)?,
            })
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    Ok(v)
}

// ---------------------------------------------------------------- vendas por cliente

#[derive(Serialize)]
pub struct LinhaCliente {
    pub nif: String,
    pub nome: String,
    pub documentos: i64,
    pub liquido_cent: i64,
    pub iva_cent: i64,
    pub total_cent: i64,
}

const SQL_CLIENTES: &str = "SELECT d.cliente_nif, MAX(d.cliente_nome), COUNT(*),
        COALESCE(SUM(CASE WHEN d.tipo = 'NC' THEN -d.total_sem_iva_cent ELSE d.total_sem_iva_cent END), 0),
        COALESCE(SUM(CASE WHEN d.tipo = 'NC' THEN -d.total_iva_cent ELSE d.total_iva_cent END), 0),
        COALESCE(SUM(CASE WHEN d.tipo = 'NC' THEN -d.total_cent ELSE d.total_cent END), 0)
    FROM documento d
    WHERE d.data_documento >= ?1 AND d.data_documento <= ?2 AND d.id NOT IN (SELECT id FROM documento_substituido)
    GROUP BY d.cliente_nif
    ORDER BY 6 DESC, d.cliente_nif";

/// Vendas líquidas por cliente (agrupadas pelo NIF) no período.
pub fn clientes(conn: &Connection, inicio: &str, fim: &str) -> Result<Vec<LinhaCliente>, String> {
    validar_periodo(conn, inicio, fim)?;
    let mut st = conn.prepare(SQL_CLIENTES).map_err(es)?;
    let v = st
        .query_map(params![inicio, fim], |r| {
            Ok(LinhaCliente {
                nif: r.get(0)?,
                nome: r.get(1)?,
                documentos: r.get(2)?,
                liquido_cent: r.get(3)?,
                iva_cent: r.get(4)?,
                total_cent: r.get(5)?,
            })
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    Ok(v)
}

// ---------------------------------------------------------------- vendas por artigo

#[derive(Serialize)]
pub struct LinhaArtigo {
    pub codigo: String,
    pub descricao: String,
    pub quantidade_milesimos: i64,
    pub liquido_cent: i64,
    pub iva_cent: i64,
}

const SQL_ARTIGOS: &str = "SELECT l.codigo, COALESCE(MAX(a.descricao), MIN(l.descricao)),
        COALESCE(SUM(CASE WHEN d.tipo = 'NC' THEN -l.quantidade_milesimos ELSE l.quantidade_milesimos END), 0),
        COALESCE(SUM(CASE WHEN d.tipo = 'NC' THEN -l.valor_linha_cent ELSE l.valor_linha_cent END), 0),
        COALESCE(SUM(CASE WHEN d.tipo = 'NC' THEN -l.iva_linha_cent ELSE l.iva_linha_cent END), 0)
    FROM documento_linha l
    JOIN documento d ON d.id = l.documento_id
    LEFT JOIN artigo a ON a.id = l.artigo_id
    WHERE d.data_documento >= ?1 AND d.data_documento <= ?2 AND d.id NOT IN (SELECT id FROM documento_substituido)
    GROUP BY l.codigo
    ORDER BY 4 DESC, l.codigo";

/// Quantidades e vendas líquidas por artigo no período.
pub fn artigos(conn: &Connection, inicio: &str, fim: &str) -> Result<Vec<LinhaArtigo>, String> {
    validar_periodo(conn, inicio, fim)?;
    let mut st = conn.prepare(SQL_ARTIGOS).map_err(es)?;
    let v = st
        .query_map(params![inicio, fim], |r| {
            Ok(LinhaArtigo {
                codigo: r.get(0)?,
                descricao: r.get(1)?,
                quantidade_milesimos: r.get(2)?,
                liquido_cent: r.get(3)?,
                iva_cent: r.get(4)?,
            })
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    Ok(v)
}

// ---------------------------------------------------------------- por receber

#[derive(Serialize)]
pub struct LinhaPorReceber {
    pub id: i64,
    pub documento_no: String,
    pub tipo: String,
    pub data_documento: String,
    pub cliente_nome: String,
    pub cliente_nif: String,
    pub total_cent: i64,
    pub pago_cent: i64,
    pub em_aberto_cent: i64,
    pub dias: i64,
}

#[derive(Serialize)]
pub struct PorReceber {
    /// Dia a que a situação se refere (hoje, em Angola).
    pub data: String,
    pub linhas: Vec<LinhaPorReceber>,
    pub ate_30_cent: i64,
    pub de_31_a_60_cent: i64,
    pub de_61_a_90_cent: i64,
    pub mais_de_90_cent: i64,
    pub total_cent: i64,
}

const SQL_POR_RECEBER: &str = "SELECT id, documento_no, tipo, data_documento, cliente_nome, cliente_nif, total_cent, pago,
        MAX(0, CAST(julianday(?1) - julianday(data_documento) AS INTEGER))
    FROM (
        SELECT d.id AS id, d.documento_no AS documento_no, d.tipo AS tipo, d.data_documento AS data_documento,
               d.cliente_nome AS cliente_nome, d.cliente_nif AS cliente_nif,
               d.total_cent - COALESCE((SELECT c.creditado_cent FROM doc_credito c WHERE c.documento_id = d.id), 0) AS total_cent,
               COALESCE((SELECT SUM(i.valor_cent) FROM recibo_item_activo i WHERE i.documento_id = d.id), 0) AS pago
        FROM documento d
        WHERE d.tipo IN ('FT', 'FA') AND d.id NOT IN (SELECT id FROM documento_substituido)
    ) WHERE total_cent > pago
    ORDER BY data_documento, id";

/// Facturas e facturas de adiantamento com valor em aberto, hoje, com a idade em dias e o total por faixa.
pub fn por_receber(conn: &Connection) -> Result<PorReceber, String> {
    let hoje = crate::documentos::hoje(conn)?;
    let mut st = conn.prepare(SQL_POR_RECEBER).map_err(es)?;
    let linhas = st
        .query_map(params![hoje], |r| {
            let total: i64 = r.get(6)?;
            let pago: i64 = r.get(7)?;
            Ok(LinhaPorReceber {
                id: r.get(0)?,
                documento_no: r.get(1)?,
                tipo: r.get(2)?,
                data_documento: r.get(3)?,
                cliente_nome: r.get(4)?,
                cliente_nif: r.get(5)?,
                total_cent: total,
                pago_cent: pago,
                em_aberto_cent: total - pago,
                dias: r.get(8)?,
            })
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    let mut res = PorReceber {
        data: hoje,
        linhas: Vec::new(),
        ate_30_cent: 0,
        de_31_a_60_cent: 0,
        de_61_a_90_cent: 0,
        mais_de_90_cent: 0,
        total_cent: 0,
    };
    for l in &linhas {
        if l.dias <= 30 {
            res.ate_30_cent += l.em_aberto_cent;
        } else if l.dias <= 60 {
            res.de_31_a_60_cent += l.em_aberto_cent;
        } else if l.dias <= 90 {
            res.de_61_a_90_cent += l.em_aberto_cent;
        } else {
            res.mais_de_90_cent += l.em_aberto_cent;
        }
        res.total_cent += l.em_aberto_cent;
    }
    res.linhas = linhas;
    Ok(res)
}

// ---------------------------------------------------------------- recebimentos

#[derive(Serialize)]
pub struct RecebimentoForma {
    pub forma: String,
    pub recibos: i64,
    pub total_cent: i64,
}

#[derive(Serialize)]
pub struct Recebimentos {
    pub formas: Vec<RecebimentoForma>,
    /// Facturas-recibo emitidas no período (já nascem pagas; não têm forma de pagamento registada).
    pub facturas_recibo: i64,
    /// Valor das facturas-recibo, líquido das notas de crédito que as anulam.
    pub facturas_recibo_cent: i64,
    pub total_cent: i64,
}

const SQL_RECEBIMENTOS: &str = "SELECT forma_pagamento, COUNT(*),
        COALESCE(SUM(total_cent - COALESCE((SELECT retido_cent + cativo_cent FROM recibo_retencao WHERE recibo_id = recibo.id), 0)), 0)
    FROM recibo
    WHERE id NOT IN (SELECT recibo_id FROM estorno) AND data_documento >= ?1 AND data_documento <= ?2
    GROUP BY forma_pagamento
    ORDER BY 3 DESC, forma_pagamento";

const SQL_FACTURAS_RECIBO: &str = "SELECT COALESCE(SUM(CASE WHEN d.tipo = 'FR' THEN 1 ELSE 0 END), 0),
        COALESCE(SUM(CASE WHEN d.tipo = 'NC' THEN -d.total_cent ELSE d.total_cent END), 0)
    FROM documento d
    WHERE d.data_documento >= ?1 AND d.data_documento <= ?2 AND d.id NOT IN (SELECT id FROM documento_substituido)
      AND (d.tipo = 'FR' OR (d.tipo = 'NC' AND d.referencia_id IN (SELECT f.id FROM documento f WHERE f.tipo = 'FR')))";

/// Dinheiro recebido no período: recibos por forma de pagamento e facturas-recibo.
pub fn recebimentos(conn: &Connection, inicio: &str, fim: &str) -> Result<Recebimentos, String> {
    validar_periodo(conn, inicio, fim)?;
    let mut st = conn.prepare(SQL_RECEBIMENTOS).map_err(es)?;
    let formas = st
        .query_map(params![inicio, fim], |r| {
            Ok(RecebimentoForma { forma: r.get(0)?, recibos: r.get(1)?, total_cent: r.get(2)? })
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    let (facturas_recibo, facturas_recibo_cent): (i64, i64) = conn
        .query_row(SQL_FACTURAS_RECIBO, params![inicio, fim], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(es)?;
    let total_cent = formas.iter().map(|f| f.total_cent).sum::<i64>() + facturas_recibo_cent;
    Ok(Recebimentos { formas, facturas_recibo, facturas_recibo_cent, total_cent })
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::documentos::testes::{base, hoje_t, l};
    use crate::documentos::{anular, emitir};
    use crate::recibos::{emitir as emitir_recibo, ItemIn};

    // Artigo LIMP: 385000,50 Kz + 14% por 1 unidade = 438900,57 Kz (43890057 cêntimos).
    const TOTAL_LIMP: i64 = 43890057;

    fn ano_inteiro(c: &Connection) -> (String, String) {
        let ano = hoje_t(c)[..4].to_string();
        (format!("{ano}-01-01"), format!("{ano}-12-31"))
    }

    /// f1 (cliente X): 1,5 x LIMP + 1 x ISE1. f2 (consumidor final): 1 x LIMP, anulada pela NC.
    /// Um recibo de 10,00 Kz sobre f1. Devolve (f1, f2).
    fn cenario(c: &Connection) -> (i64, i64) {
        let d = hoje_t(c);
        let f1 = emitir(c, None, "FT", 1, &d, Some(1), &[l(1, 1500), l(2, 1000)]).unwrap();
        let f2 = emitir(c, None, "FT", 1, &d, None, &[l(1, 1000)]).unwrap();
        anular(c, None, f2, 2, "Erro de facturação").unwrap();
        emitir_recibo(c, None, 4, &d, Some(1), "Transferência bancária", Some("TB1"), &[ItemIn { documento_id: f1, valor_cent: 1000 }]).unwrap();
        (f1, f2)
    }

    #[test]
    fn periodo_invalido_e_recusado() {
        let c = base(true);
        assert!(validar_periodo(&c, "2026-01-01", "2026-12-31").is_ok());
        assert!(validar_periodo(&c, "2026-01-01", "2026-01-01").is_ok());
        assert!(validar_periodo(&c, "2026-02-30", "2026-12-31").is_err());
        assert!(validar_periodo(&c, "2026-1-1", "2026-12-31").is_err());
        assert!(validar_periodo(&c, "2026-12-31", "2026-01-01").is_err());
        assert!(validar_periodo(&c, "", "2026-01-01").is_err());
        assert!(iva(&c, "x", "y").is_err());
    }

    #[test]
    fn iva_por_taxa_com_notas_de_credito_a_negativo() {
        let c = base(true);
        cenario(&c);
        let (i, f) = ano_inteiro(&c);
        let v = iva(&c, &i, &f).unwrap();
        assert_eq!(v.len(), 2);
        // 14%: f1 (1,5 x LIMP) + f2 - NC de f2
        assert_eq!(v[0].codigo_iva, "NOR");
        assert_eq!(v[0].taxa_iva_bp, 1400);
        assert_eq!(v[0].linhas, 3);
        assert_eq!(v[0].incidencia_cent, 57750075);
        assert_eq!(v[0].iva_cent, 8085011);
        // isento
        assert_eq!(v[1].codigo_iva, "ISE");
        assert_eq!(v[1].codigo_isencao.as_deref(), Some("M00"));
        assert_eq!(v[1].incidencia_cent, 100000);
        assert_eq!(v[1].iva_cent, 0);
        // fora do período: nada
        assert!(iva(&c, "2001-01-01", "2001-12-31").unwrap().is_empty());
    }

    #[test]
    fn vendas_por_cliente() {
        let c = base(true);
        cenario(&c);
        let (i, f) = ano_inteiro(&c);
        let v = clientes(&c, &i, &f).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].nif, "5001234567");
        assert_eq!(v[0].nome, "Cliente X");
        assert_eq!(v[0].documentos, 1);
        assert_eq!(v[0].liquido_cent, 57850075);
        assert_eq!(v[0].iva_cent, 8085011);
        assert_eq!(v[0].total_cent, 65935086);
        // consumidor final: factura + nota de crédito somam zero
        assert_eq!(v[1].nif, "999999999");
        assert_eq!(v[1].documentos, 2);
        assert_eq!(v[1].total_cent, 0);
    }

    #[test]
    fn vendas_por_artigo() {
        let c = base(true);
        cenario(&c);
        let (i, f) = ano_inteiro(&c);
        let v = artigos(&c, &i, &f).unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].codigo, "LIMP");
        assert_eq!(v[0].descricao, "Limpeza mensal");
        assert_eq!(v[0].quantidade_milesimos, 1500);
        assert_eq!(v[0].liquido_cent, 57750075);
        assert_eq!(v[0].iva_cent, 8085011);
        assert_eq!(v[1].codigo, "ISE1");
        assert_eq!(v[1].quantidade_milesimos, 1000);
    }

    #[test]
    fn por_receber_ignora_anuladas_e_desconta_recibos() {
        let c = base(true);
        let (f1, _) = cenario(&c);
        let r = por_receber(&c).unwrap();
        assert_eq!(r.linhas.len(), 1);
        assert_eq!(r.linhas[0].id, f1);
        assert_eq!(r.linhas[0].total_cent, 65935086);
        assert_eq!(r.linhas[0].pago_cent, 1000);
        assert_eq!(r.linhas[0].em_aberto_cent, 65934086);
        assert_eq!(r.linhas[0].dias, 0);
        assert_eq!(r.ate_30_cent, 65934086);
        assert_eq!(r.de_31_a_60_cent + r.de_61_a_90_cent + r.mais_de_90_cent, 0);
        assert_eq!(r.total_cent, 65934086);
        // pagar o resto: deixa de estar por receber
        emitir_recibo(&c, None, 4, &hoje_t(&c), Some(1), "Numerário", None, &[ItemIn { documento_id: f1, valor_cent: 65934086 }]).unwrap();
        assert!(por_receber(&c).unwrap().linhas.is_empty());
    }

    #[test]
    fn por_receber_separa_por_idade() {
        let c = base(false);
        // documentos antigos inseridos à mão (gatilhos só impedem alterar e apagar)
        for (no, data, n) in [("FT X/1", "2020-01-01", 1), ("FT X/2", "2099-01-01", 2)] {
            c.execute(
                "INSERT INTO documento (serie_id, estabelecimento_id, tipo, numero, documento_no, data_documento, data_registo,
                     cliente_nome, cliente_nif, cliente_pais, empresa_nome, empresa_nif,
                     total_sem_iva_cent, total_iva_cent, total_cent, jws)
                 VALUES (1, 1, 'FT', ?1, ?2, ?3, '2020-01-01T00:00:00Z', 'Cliente', '999999999', 'AO', 'E', '5003085775', 100, 0, 100, 'a.b.c')",
                params![n, no, data],
            )
            .unwrap();
        }
        let r = por_receber(&c).unwrap();
        assert_eq!(r.linhas.len(), 2);
        assert_eq!(r.mais_de_90_cent, 100);
        assert_eq!(r.ate_30_cent, 100); // a de 2099 ainda não tem idade (conta 0 dias)
        assert_eq!(r.total_cent, 200);
        assert!(r.linhas[0].dias > 90);
        assert_eq!(r.linhas[1].dias, 0);
    }

    #[test]
    fn recebimentos_por_forma_e_facturas_recibo() {
        let c = base(true);
        cenario(&c);
        c.execute("INSERT INTO serie (estabelecimento_id, tipo_documento, codigo, ano) VALUES (1, 'FR', 'FR2026A', CAST(strftime('%Y', 'now', '+1 hour') AS INTEGER))", []).unwrap();
        let fr_serie: i64 = c.query_row("SELECT id FROM serie WHERE codigo = 'FR2026A'", [], |r| r.get(0)).unwrap();
        let d = hoje_t(&c);
        let fr = emitir(&c, None, "FR", fr_serie, &d, Some(1), &[l(1, 1000)]).unwrap();
        let (i, f) = ano_inteiro(&c);

        let r = recebimentos(&c, &i, &f).unwrap();
        assert_eq!(r.formas.len(), 1);
        assert_eq!(r.formas[0].forma, "Transferência bancária");
        assert_eq!(r.formas[0].recibos, 1);
        assert_eq!(r.formas[0].total_cent, 1000);
        assert_eq!(r.facturas_recibo, 1);
        assert_eq!(r.facturas_recibo_cent, TOTAL_LIMP);
        assert_eq!(r.total_cent, 1000 + TOTAL_LIMP);

        // anular a factura-recibo: o valor desce a zero, a contagem não muda
        anular(&c, None, fr, 2, "Engano").unwrap();
        let r = recebimentos(&c, &i, &f).unwrap();
        assert_eq!(r.facturas_recibo, 1);
        assert_eq!(r.facturas_recibo_cent, 0);
        assert_eq!(r.total_cent, 1000);
    }
}

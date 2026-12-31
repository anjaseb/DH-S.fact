//! Retenção na fonte nas facturas (`withholdingTaxList` da AGT e `WithholdingTax` do SAF-T).
//!
//! Incide sobre o valor, sem IVA, das linhas de serviço. Não altera os totais do documento:
//! diz quanto o cliente retém e, portanto, quanto tem a pagar.

use rusqlite::{params, Connection, OptionalExtension};

/// Tipos que incidem sobre serviços. A CONFIRMAR com o contabilista a taxa aplicável a cada caso.
pub const TIPOS: [&str; 2] = ["II", "IRT"];

pub struct Retencao {
    pub tipo: String,
    pub taxa_bp: i64,
    pub base_cent: i64,
    pub valor_cent: i64,
}

fn es(e: rusqlite::Error) -> String {
    e.to_string()
}

pub fn descricao(tipo: &str) -> &'static str {
    match tipo {
        "IRT" => "Retenção na fonte de IRT",
        _ => "Retenção na fonte de Imposto Industrial",
    }
}

fn aplicar(base: i64, taxa_bp: i64) -> i64 {
    ((base as i128 * taxa_bp as i128 + 5_000) / 10_000) as i64
}

/// Soma do valor das linhas (artigo, valor) cujo artigo é um serviço.
fn base_servicos(conn: &Connection, linhas: &[(Option<i64>, i64)]) -> Result<i64, String> {
    let mut base = 0i64;
    for (artigo, valor) in linhas {
        if let Some(id) = artigo {
            let servico: bool = conn
                .query_row("SELECT EXISTS (SELECT 1 FROM artigo WHERE id = ?1 AND tipo = 'servico')", params![id], |r| r.get(0))
                .map_err(es)?;
            if servico {
                base = base.checked_add(*valor).ok_or("Total demasiado grande.")?;
            }
        }
    }
    Ok(base)
}

pub fn calcular(conn: &Connection, tipo: &str, taxa_bp: i64, linhas: &[(Option<i64>, i64)]) -> Result<Retencao, String> {
    if !TIPOS.contains(&tipo) {
        return Err("Tipo de retenção inválido (II ou IRT).".into());
    }
    if !(1..10_000).contains(&taxa_bp) {
        return Err("A taxa de retenção tem de ser maior que 0% e menor que 100%.".into());
    }
    let base_cent = base_servicos(conn, linhas)?;
    let valor_cent = aplicar(base_cent, taxa_bp);
    if valor_cent <= 0 {
        return Err("A retenção na fonte só se aplica a serviços, e este documento não tem valor de serviços a reter.".into());
    }
    Ok(Retencao { tipo: tipo.to_string(), taxa_bp, base_cent, valor_cent })
}

/// A nota de crédito devolve a retenção na proporção dos serviços creditados, sem passar o que resta.
pub fn da_nota_credito(conn: &Connection, origem: i64, linhas: &[(Option<i64>, i64)]) -> Result<Option<Retencao>, String> {
    let original: Option<(String, i64, i64)> = conn
        .query_row(
            "SELECT tipo, taxa_bp, valor_cent FROM documento_retencao WHERE documento_id = ?1",
            params![origem],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(es)?;
    let Some((tipo, taxa_bp, total)) = original else { return Ok(None) };
    let ja: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(t.valor_cent), 0) FROM documento_retencao t
             JOIN documento n ON n.id = t.documento_id WHERE n.referencia_id = ?1",
            params![origem],
            |r| r.get(0),
        )
        .map_err(es)?;
    let base_cent = base_servicos(conn, linhas)?;
    let valor_cent = aplicar(base_cent, taxa_bp).min(total - ja);
    Ok((valor_cent > 0).then(|| Retencao { tipo, taxa_bp, base_cent, valor_cent }))
}

pub fn gravar(conn: &Connection, documento_id: i64, r: &Retencao) -> Result<(), String> {
    conn.execute(
        "INSERT INTO documento_retencao (documento_id, tipo, taxa_bp, base_cent, valor_cent) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![documento_id, r.tipo, r.taxa_bp, r.base_cent, r.valor_cent],
    )
    .map_err(es)?;
    Ok(())
}

/// (tipo, valor) da retenção de um documento, se houver.
pub fn de(conn: &Connection, documento_id: i64) -> Result<Option<(String, i64)>, String> {
    conn.query_row(
        "SELECT tipo, valor_cent FROM documento_retencao WHERE documento_id = ?1",
        params![documento_id],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .map_err(es)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::documentos::testes::{base, hoje_t, l};
    use crate::documentos::{anular, emitir_com_origem, Operacao};

    #[test]
    fn factura_com_retencao_e_nota_de_credito_devolvem_o_mesmo_valor() {
        let c = base(true);
        c.execute("UPDATE artigo SET tipo = 'servico' WHERE id = 1", []).unwrap();
        let op = Operacao { retencao: Some(("II", 650)), ..Default::default() };
        let ft = emitir_com_origem(&c, None, "FT", 1, &hoje_t(&c), Some(1), &[l(1, 1000)], None, op).unwrap();
        let valor = de(&c, ft).unwrap().unwrap().1;
        assert!(valor > 0);
        let nc = anular(&c, None, ft, 2, "Teste").unwrap();
        assert_eq!(de(&c, nc).unwrap().unwrap().1, valor);
        let j = crate::agt::json_documento(&c, ft).unwrap();
        assert_eq!(j["withholdingTaxList"][0]["withholdingTaxType"], "II");
    }
}

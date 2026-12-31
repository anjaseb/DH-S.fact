//! Pagamentos e recibos: o recibo (RG) regulariza uma ou mais facturas, total ou parcialmente.
//!
//! Regras desta versão:
//! - só se emite o recibo com o dinheiro já recebido: o valor do recibo é a soma dos valores
//!   regularizados em cada factura (não há "troco" nem crédito do cliente);
//! - regulariza facturas (FT) e facturas de adiantamento (FA) do mesmo cliente, não anuladas, e
//!   nunca acima do valor em aberto;
//! - um recibo emitido não se altera nem se apaga. O estorno de recibos ainda não existe, por isso
//!   um documento com recibos não pode ser anulado.
//!
//! A documentação da AGT que consegui ler indica que o recibo é um documento próprio (RC, RG ou AR),
//! sem linhas, com um objecto `paymentReceipt` que lista os documentos regularizados. Os totais
//! separam o imposto do valor sem imposto. A CONFIRMAR: num pagamento parcial reparte-se na proporção.

use crate::assinatura::{self, DocAssinar};
use crate::documentos::{hoje, snapshot_cliente, ClienteSnap};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

fn es(e: rusqlite::Error) -> String {
    e.to_string()
}

/// Formas de pagamento (rótulos internos; a correspondência com os códigos da AGT virá com o envio).
pub const FORMAS: [&str; 5] = ["Numerário", "Transferência bancária", "Multicaixa/TPA", "Cheque", "Outro"];

#[derive(Deserialize)]
pub struct ItemIn {
    pub documento_id: i64,
    pub valor_cent: i64,
}

#[derive(Serialize)]
pub struct EmAberto {
    pub id: i64,
    pub documento_no: String,
    pub tipo: String,
    pub data_documento: String,
    pub total_cent: i64,
    pub pago_cent: i64,
    pub em_aberto_cent: i64,
}

#[derive(Serialize)]
pub struct ReciboResumo {
    pub id: i64,
    pub documento_no: String,
    pub data_documento: String,
    pub cliente_nome: String,
    pub cliente_nif: String,
    pub total_cent: i64,
    pub forma_pagamento: String,
    pub referencia_pagamento: Option<String>,
    pub documentos: String,
}

#[derive(Serialize)]
pub struct ItemRecibo {
    pub documento_no: String,
    pub valor_cent: i64,
}

#[derive(Serialize)]
pub struct ReciboDet {
    pub resumo: ReciboResumo,
    pub data_registo: String,
    pub itens: Vec<ItemRecibo>,
}

const SQL_PARTE: &str = "SELECT
    d.total_cent - COALESCE((SELECT SUM(n.total_cent) FROM documento n WHERE n.referencia_id = d.id
        AND (?2 IS NULL OR n.data_registo <= (SELECT data_registo FROM recibo WHERE id = ?2))), 0),
    d.total_iva_cent - COALESCE((SELECT SUM(n.total_iva_cent) FROM documento n WHERE n.referencia_id = d.id
        AND (?2 IS NULL OR n.data_registo <= (SELECT data_registo FROM recibo WHERE id = ?2))), 0),
    COALESCE((SELECT SUM(i.valor_cent) FROM recibo_item i WHERE i.documento_id = d.id
        AND (?2 IS NULL OR i.recibo_id < ?2)
        AND i.recibo_id NOT IN (SELECT e.recibo_id FROM estorno e
            WHERE ?2 IS NULL OR e.registado_em <= (SELECT datetime(data_registo) FROM recibo WHERE id = ?2))), 0)
    FROM documento d WHERE d.id = ?1";

/// Imposto contido em `valor_cent` pago sobre um documento. A repartição é acumulada: pagando tudo,
/// a soma das partes é exactamente o imposto do documento (líquido das notas de crédito).
/// `recibo_id` é `None` na emissão; no envio, é o recibo, e conta só o que existia antes dele.
pub(crate) fn parte_iva(conn: &Connection, documento_id: i64, valor_cent: i64, recibo_id: Option<i64>) -> Result<i64, String> {
    let (total, iva, pago): (i64, i64, i64) = conn
        .query_row(SQL_PARTE, params![documento_id, recibo_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(es)?;
    if total <= 0 {
        return Ok(0);
    }
    let ate = |v: i64| (i128::from(iva) * i128::from(v) / i128::from(total)) as i64;
    Ok(ate(pago + valor_cent) - ate(pago))
}

/// Facturas do cliente (ou de consumidor final, se `None`) com valor em aberto.
pub fn listar_em_aberto(conn: &Connection, cliente_id: Option<i64>) -> Result<Vec<EmAberto>, String> {
    let mut st = conn
        .prepare(
            "SELECT id, documento_no, tipo, data_documento, total_cent, pago FROM (
                 SELECT d.id AS id, d.documento_no AS documento_no, d.tipo AS tipo, d.data_documento AS data_documento,
                        d.total_cent - COALESCE((SELECT c.creditado_cent FROM doc_credito c WHERE c.documento_id = d.id), 0) AS total_cent,
                        COALESCE((SELECT SUM(i.valor_cent) FROM recibo_item_activo i WHERE i.documento_id = d.id), 0) AS pago
                 FROM documento d
                 WHERE d.tipo IN ('FT', 'FA') AND d.id NOT IN (SELECT id FROM documento_substituido)
                   AND ((?1 IS NULL AND d.cliente_id IS NULL) OR d.cliente_id = ?1)
             ) WHERE total_cent > pago ORDER BY data_documento, id",
        )
        .map_err(es)?;
    let v = st
        .query_map(params![cliente_id], |r| {
            let total: i64 = r.get(4)?;
            let pago: i64 = r.get(5)?;
            Ok(EmAberto {
                id: r.get(0)?,
                documento_no: r.get(1)?,
                tipo: r.get(2)?,
                data_documento: r.get(3)?,
                total_cent: total,
                pago_cent: pago,
                em_aberto_cent: total - pago,
            })
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    Ok(v)
}

/// Emite um recibo que regulariza os documentos indicados.
#[allow(clippy::too_many_arguments)]
pub fn emitir(
    conn: &Connection,
    utilizador_id: Option<i64>,
    serie_id: i64,
    data_documento: &str,
    cliente_id: Option<i64>,
    forma: &str,
    referencia: Option<&str>,
    itens: &[ItemIn],
) -> Result<i64, String> {
    emitir_com_retencoes(conn, utilizador_id, serie_id, data_documento, cliente_id, forma, referencia, itens, 0, 0)
}

/// Como `emitir`, com o imposto retido na fonte e o IVA cativo escritos pelo utilizador.
#[allow(clippy::too_many_arguments)]
pub fn emitir_com_retencoes(
    conn: &Connection,
    utilizador_id: Option<i64>,
    serie_id: i64,
    data_documento: &str,
    cliente_id: Option<i64>,
    forma: &str,
    referencia: Option<&str>,
    itens: &[ItemIn],
    retido_cent: i64,
    cativo_cent: i64,
) -> Result<i64, String> {
    let soma = itens.iter().try_fold(0i64, |s, i| s.checked_add(i.valor_cent));
    if retido_cent < 0 || cativo_cent < 0 || retido_cent.checked_add(cativo_cent).zip(soma).map_or(true, |(d, t)| d > t) {
        return Err("A retenção e o IVA cativo não podem ser negativos nem passar o total do recibo.".into());
    }
    if !FORMAS.contains(&forma) {
        return Err("Forma de pagamento inválida.".into());
    }
    let referencia = referencia.map(str::trim).filter(|s| !s.is_empty());
    if referencia.map_or(false, |r| r.chars().count() > 60) {
        return Err("Referência: máximo de 60 caracteres.".into());
    }
    if itens.is_empty() {
        return Err("Escolha pelo menos uma factura a regularizar.".into());
    }
    if itens.len() > 200 {
        return Err("Demasiados documentos num só recibo (máximo 200).".into());
    }
    let mut vistos = HashSet::new();
    for i in itens {
        if i.valor_cent <= 0 {
            return Err("Os valores a receber têm de ser maiores que zero.".into());
        }
        if !vistos.insert(i.documento_id) {
            return Err("O mesmo documento aparece duas vezes no recibo.".into());
        }
    }
    let chave = crate::cmds::chave_activa(conn)
        .map_err(|_| "Importe a chave de assinatura em Definições antes de emitir documentos.".to_string())?;
    let (emp_nome, emp_nif, emp_morada): (String, String, String) = conn
        .query_row("SELECT nome, nif, morada FROM empresa WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(|_| "A empresa ainda não está configurada.".to_string())?;

    let serie: Option<(i64, String, String, bool, bool)> = conn
        .query_row(
            "SELECT s.estabelecimento_id, s.tipo_documento, s.codigo, s.activa, e.activo
             FROM serie s JOIN estabelecimento e ON e.id = s.estabelecimento_id WHERE s.id = ?1",
            params![serie_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()
        .map_err(es)?;
    let (est_id, s_tipo, s_codigo, s_activa, e_activo) = serie.ok_or("Série não encontrada. Registe-a em Definições.")?;
    if !s_activa || !e_activo {
        return Err("A série ou o estabelecimento está inactivo.".into());
    }
    if s_tipo != "RG" {
        return Err(format!("A série escolhida é do tipo {s_tipo}; os recibos usam séries do tipo RG."));
    }
    let ClienteSnap { id: c_id, nome: c_nome, nif: c_nif, pais: c_pais, morada: c_morada } = snapshot_cliente(conn, cliente_id)?;

    // Cada documento: do mesmo cliente, regularizável, e dentro do valor em aberto.
    let mut total: i64 = 0;
    let mut doc_nos: Vec<String> = Vec::with_capacity(itens.len());
    let mut data_min = String::new();
    for i in itens {
        let d: Option<(String, Option<i64>, String, i64, String)> = conn
            .query_row(
                "SELECT tipo, cliente_id, data_documento,
                        total_cent - COALESCE((SELECT c.creditado_cent FROM doc_credito c WHERE c.documento_id = documento.id), 0),
                        documento_no FROM documento WHERE id = ?1",
                params![i.documento_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()
            .map_err(es)?;
        let (tipo, d_cli, d_data, d_total, d_no) = d.ok_or("Documento não encontrado.")?;
        if tipo != "FT" && tipo != "FA" {
            return Err(format!("O documento {d_no} não se regulariza com recibo."));
        }
        if d_cli != c_id {
            return Err(format!("O documento {d_no} não pertence a este cliente."));
        }
        let anulado: i64 = conn
            .query_row("SELECT count(*) FROM doc_credito WHERE documento_id = ?1 AND anulado", params![i.documento_id], |r| r.get(0))
            .map_err(es)?;
        if anulado > 0 {
            return Err(format!("O documento {d_no} está anulado."));
        }
        let pago: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(valor_cent), 0) FROM recibo_item_activo WHERE documento_id = ?1",
                params![i.documento_id],
                |r| r.get(0),
            )
            .map_err(es)?;
        let restante = d_total - pago;
        if i.valor_cent > restante {
            return Err(format!("O valor para {d_no} excede o valor em aberto."));
        }
        total = total.checked_add(i.valor_cent).ok_or("Total demasiado grande.")?;
        if d_data > data_min {
            data_min = d_data;
        }
        doc_nos.push(d_no);
    }

    // Data válida, não futura, não anterior às facturas nem ao último recibo da série.
    let normal: Option<String> = conn
        .query_row("SELECT date(?1)", params![data_documento], |r| r.get(0))
        .map_err(es)?;
    if normal.as_deref() != Some(data_documento) {
        return Err("Data inválida (use AAAA-MM-DD).".into());
    }
    if data_documento > hoje(conn)?.as_str() {
        return Err("A data do recibo não pode ser futura.".into());
    }
    if data_documento < data_min.as_str() {
        return Err(format!("A data do recibo não pode ser anterior à da factura ({data_min})."));
    }
    let ultima: Option<String> = conn
        .query_row("SELECT MAX(data_documento) FROM recibo WHERE serie_id = ?1", params![serie_id], |r| r.get(0))
        .map_err(es)?;
    if let Some(u) = &ultima {
        if data_documento < u.as_str() {
            return Err(format!("A data não pode ser anterior à do último recibo desta série ({u})."));
        }
    }

    crate::licenca::serie_deste_computador(conn, serie_id)?;
    let tx = conn.unchecked_transaction().map_err(es)?;
    let numero: i64 = tx
        .query_row("SELECT COALESCE(MAX(numero), 0) + 1 FROM recibo WHERE serie_id = ?1", params![serie_id], |r| r.get(0))
        .map_err(es)?;
    let documento_no = format!("RG {s_codigo}/{numero}");
    if documento_no.chars().count() < 8 {
        return Err(format!(
            "O número de documento \"{documento_no}\" é demasiado curto (a AGT exige pelo menos 8 caracteres). Use a série atribuída pela AGT."
        ));
    }
    let data_registo: String = tx
        .query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now')", [], |r| r.get(0))
        .map_err(es)?;

    // Totais do recibo: o imposto e o valor sem imposto das facturas pagas.
    let mut iva = 0i64;
    for i in itens {
        iva += parte_iva(conn, i.documento_id, i.valor_cent, None)?;
    }
    let payload = assinatura::payload_documento(&DocAssinar {
        document_no: &documento_no,
        tax_registration_number: &emp_nif,
        document_type: "RG",
        document_date: data_documento,
        customer_tax_id: &c_nif,
        customer_country: &c_pais,
        company_name: &c_nome,
        tax_payable: iva,
        net_total: total - iva,
        gross_total: total,
    });
    let jws = assinatura::assinar_jws(&payload, &chave)?;

    tx.execute(
        "INSERT INTO recibo (serie_id, estabelecimento_id, numero, documento_no, data_documento, data_registo,
             cliente_id, cliente_nome, cliente_nif, cliente_pais, empresa_nome, empresa_nif, total_cent,
             forma_pagamento, referencia_pagamento, jws, criado_por, cliente_morada, empresa_morada)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
        params![
            serie_id, est_id, numero, documento_no, data_documento, data_registo, c_id, c_nome, c_nif, c_pais,
            emp_nome, emp_nif, total, forma, referencia, jws, utilizador_id, c_morada, emp_morada
        ],
    )
    .map_err(es)?;
    let id = tx.last_insert_rowid();
    if retido_cent > 0 || cativo_cent > 0 {
        tx.execute(
            "INSERT INTO recibo_retencao (recibo_id, retido_cent, cativo_cent) VALUES (?1, ?2, ?3)",
            params![id, retido_cent, cativo_cent],
        )
        .map_err(es)?;
    }
    for (i, d_no) in itens.iter().zip(doc_nos.iter()) {
        tx.execute(
            "INSERT INTO recibo_item (recibo_id, documento_id, documento_no, valor_cent) VALUES (?1, ?2, ?3, ?4)",
            params![id, i.documento_id, d_no, i.valor_cent],
        )
        .map_err(es)?;
    }
    tx.commit().map_err(es)?;
    Ok(id)
}

/// Estorna um recibo: o valor volta a ficar em dívida e, se foi em numerário, sai da caixa.
pub fn estornar(conn: &Connection, utilizador_id: Option<i64>, id: i64, motivo: &str) -> Result<(), String> {
    let motivo = motivo.trim();
    if motivo.is_empty() || motivo.chars().count() > 60 {
        return Err("Indique o motivo do estorno (até 60 caracteres).".into());
    }
    let n = conn
        .execute(
            "INSERT OR IGNORE INTO estorno (recibo_id, motivo, registado_em, criado_por)
             SELECT id, ?2, datetime('now'), ?3 FROM recibo WHERE id = ?1",
            params![id, motivo, utilizador_id],
        )
        .map_err(es)?;
    if n == 0 {
        return Err("Recibo não encontrado ou já estornado.".into());
    }
    Ok(())
}

// ---------------------------------------------------------------- consulta

const SQL_RESUMO: &str = "SELECT r.id, r.documento_no, r.data_documento, r.cliente_nome, r.cliente_nif, r.total_cent,
        r.forma_pagamento || CASE WHEN r.id IN (SELECT recibo_id FROM estorno) THEN ' (ESTORNADO)' ELSE '' END,
        r.referencia_pagamento,
        COALESCE((SELECT group_concat(i.documento_no, ', ') FROM recibo_item i WHERE i.recibo_id = r.id), '')
    FROM recibo r";

fn ler_resumo(r: &rusqlite::Row<'_>) -> rusqlite::Result<ReciboResumo> {
    Ok(ReciboResumo {
        id: r.get(0)?,
        documento_no: r.get(1)?,
        data_documento: r.get(2)?,
        cliente_nome: r.get(3)?,
        cliente_nif: r.get(4)?,
        total_cent: r.get(5)?,
        forma_pagamento: r.get(6)?,
        referencia_pagamento: r.get(7)?,
        documentos: r.get(8)?,
    })
}

pub fn obter_resumo(conn: &Connection, id: i64) -> Result<ReciboResumo, String> {
    conn.query_row(&format!("{SQL_RESUMO} WHERE r.id = ?1"), params![id], ler_resumo)
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => "Recibo não encontrado.".to_string(),
            outro => outro.to_string(),
        })
}

pub fn listar(conn: &Connection, pesquisa: Option<&str>) -> Result<Vec<ReciboResumo>, String> {
    let sql = format!(
        "{SQL_RESUMO}
         WHERE (?1 IS NULL OR r.documento_no LIKE '%' || ?1 || '%' OR r.cliente_nome LIKE '%' || ?1 || '%'
                OR r.cliente_nif LIKE '%' || ?1 || '%' OR r.referencia_pagamento LIKE '%' || ?1 || '%')
         ORDER BY r.id DESC LIMIT 500"
    );
    let mut st = conn.prepare(&sql).map_err(es)?;
    let v = st
        .query_map(params![pesquisa], ler_resumo)
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    Ok(v)
}

pub fn obter(conn: &Connection, id: i64) -> Result<ReciboDet, String> {
    let resumo = obter_resumo(conn, id)?;
    let data_registo: String = conn
        .query_row("SELECT data_registo FROM recibo WHERE id = ?1", params![id], |r| r.get(0))
        .map_err(es)?;
    let mut st = conn
        .prepare("SELECT documento_no, valor_cent FROM recibo_item WHERE recibo_id = ?1 ORDER BY id")
        .map_err(es)?;
    let itens = st
        .query_map(params![id], |r| Ok(ItemRecibo { documento_no: r.get(0)?, valor_cent: r.get(1)? }))
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    Ok(ReciboDet { resumo, data_registo, itens })
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::documentos::testes::{base, hoje_t, l};
    use crate::documentos::{anular, emitir as emitir_doc, obter as obter_doc};
    use rsa::RsaPublicKey;

    // Artigo LIMP: 385000,50 Kz + 14% por 1 unidade = 438900,57 Kz (43890057 cêntimos).
    const TOTAL: i64 = 43890057;

    fn factura(c: &Connection) -> i64 {
        emitir_doc(c, None, "FT", 1, &hoje_t(c), Some(1), &[l(1, 1000)]).unwrap()
    }

    fn item(doc: i64, valor: i64) -> ItemIn {
        ItemIn { documento_id: doc, valor_cent: valor }
    }

    #[test]
    fn recibo_parcial_e_depois_o_resto() {
        let c = base(true);
        let f = factura(&c);
        assert_eq!(obter_doc(&c, f).unwrap().resumo.em_aberto_cent, TOTAL);
        let d = hoje_t(&c);

        let r1 = emitir(&c, None, 4, &d, Some(1), "Transferência bancária", Some("TB123"), &[item(f, 10_000_000)]).unwrap();
        let det = obter(&c, r1).unwrap();
        assert_eq!(det.resumo.documento_no, "RG RG2026A/1");
        assert_eq!(det.resumo.total_cent, 10_000_000);
        assert_eq!(det.resumo.documentos, "FT FT2026A/1");
        assert_eq!(det.resumo.referencia_pagamento.as_deref(), Some("TB123"));
        let resumo = obter_doc(&c, f).unwrap().resumo;
        assert_eq!(resumo.pago_cent, 10_000_000);
        assert_eq!(resumo.em_aberto_cent, TOTAL - 10_000_000);
        assert_eq!(listar_em_aberto(&c, Some(1)).unwrap()[0].em_aberto_cent, TOTAL - 10_000_000);

        // acima do que falta: recusado
        assert!(emitir(&c, None, 4, &d, Some(1), "Numerário", None, &[item(f, TOTAL - 10_000_000 + 1)]).is_err());
        // o resto: aceite, e a factura deixa de estar em aberto
        let r2 = emitir(&c, None, 4, &d, Some(1), "Numerário", None, &[item(f, TOTAL - 10_000_000)]).unwrap();
        assert_eq!(obter(&c, r2).unwrap().resumo.documento_no, "RG RG2026A/2");
        assert_eq!(obter_doc(&c, f).unwrap().resumo.em_aberto_cent, 0);
        assert!(listar_em_aberto(&c, Some(1)).unwrap().is_empty());
        assert!(emitir(&c, None, 4, &d, Some(1), "Numerário", None, &[item(f, 1)]).is_err());
    }

    #[test]
    fn estorno_devolve_a_divida_e_permite_anular() {
        let c = base(true);
        let f = factura(&c);
        let r = emitir(&c, None, 4, &hoje_t(&c), Some(1), "Numerário", None, &[item(f, TOTAL)]).unwrap();
        assert!(anular(&c, None, f, 2, "Engano").is_err());
        estornar(&c, None, r, "Engano no valor").unwrap();
        assert!(estornar(&c, None, r, "Outra vez").is_err());
        assert_eq!(obter_doc(&c, f).unwrap().resumo.em_aberto_cent, TOTAL);
        assert!(obter(&c, r).unwrap().resumo.forma_pagamento.ends_with("(ESTORNADO)"));
        assert!(crate::agt::json_recibo(&c, r).unwrap().to_string().contains(r#""documentStatus":"N""#));
        anular(&c, None, f, 2, "Engano").unwrap();
    }

    #[test]
    fn estorno_depois_do_envio_fica_assinalado() {
        let c = base(true);
        let f = factura(&c);
        let r = emitir(&c, None, 4, &hoje_t(&c), Some(1), "Numerário", None, &[item(f, TOTAL)]).unwrap();
        estornar(&c, None, r, "Engano no valor").unwrap();
        let aviso = |c: &Connection| {
            crate::agt::listar(c, None).unwrap().into_iter().find(|x| x.tipo == "recibo").unwrap().mensagem
        };
        assert!(aviso(&c).is_none()); // ainda por enviar
        c.execute("UPDATE envio SET estado = 'enviado' WHERE recibo_id = ?1", [r]).unwrap();
        assert!(aviso(&c).unwrap().contains("estornado"));
        factura(&c); // um envio mais recente não esconde o aviso
        assert_eq!(crate::agt::listar(&c, None).unwrap()[0].tipo, "recibo");
    }

    #[test]
    fn um_recibo_para_varias_facturas_e_assinatura() {
        let c = base(true);
        let f1 = factura(&c);
        let f2 = factura(&c);
        let d = hoje_t(&c);
        let r = emitir(&c, None, 4, &d, Some(1), "Numerário", None, &[item(f1, TOTAL), item(f2, 5_000_000)]).unwrap();
        let det = obter(&c, r).unwrap();
        assert_eq!(det.itens.len(), 2);
        assert_eq!(det.resumo.total_cent, TOTAL + 5_000_000);
        assert_eq!(det.resumo.documentos, "FT FT2026A/1, FT FT2026A/2");

        let jws: String = c.query_row("SELECT jws FROM recibo WHERE id = ?1", params![r], |x| x.get(0)).unwrap();
        let pem: String = c.query_row("SELECT pem FROM chave_contribuinte WHERE activa = 1", [], |x| x.get(0)).unwrap();
        let pk = RsaPublicKey::from(&assinatura::ler_chave_privada(&pem).unwrap());
        let p = assinatura::verificar_jws(&jws, &pk).unwrap();
        assert_eq!(p["documentType"], "RG");
        assert_eq!(p["documentNo"], "RG RG2026A/1");
        let t = &p["documentTotals"];
        let soma = t["taxPayable"].as_f64().unwrap() + t["netTotal"].as_f64().unwrap();
        assert!((soma - t["grossTotal"].as_f64().unwrap()).abs() < 0.001);
        assert_eq!(p["documentTotals"]["grossTotal"].as_f64().unwrap(), (TOTAL + 5_000_000) as f64 / 100.0);
    }

    #[test]
    fn recusa_o_que_nao_deve() {
        let c = base(true);
        let f = factura(&c);
        let d = hoje_t(&c);
        let fr = emitir_doc(&c, None, "FR", 3, &d, Some(1), &[l(1, 1000)]).err(); // série "A" curta: nem emite
        assert!(fr.is_some());
        assert!(emitir(&c, None, 4, &d, Some(1), "Dinheiro de ouro", None, &[item(f, 100)]).is_err()); // forma
        assert!(emitir(&c, None, 4, &d, Some(1), "Numerário", None, &[]).is_err()); // sem itens
        assert!(emitir(&c, None, 4, &d, Some(1), "Numerário", None, &[item(f, 0)]).is_err()); // valor 0
        assert!(emitir(&c, None, 4, &d, Some(1), "Numerário", None, &[item(f, 100), item(f, 100)]).is_err()); // duplicado
        assert!(emitir(&c, None, 1, &d, Some(1), "Numerário", None, &[item(f, 100)]).is_err()); // série FT
        assert!(emitir(&c, None, 4, &d, None, "Numerário", None, &[item(f, 100)]).is_err()); // outro cliente
        assert!(emitir(&c, None, 4, &d, Some(1), "Numerário", None, &[item(999, 100)]).is_err()); // não existe
        assert!(emitir(&c, None, 4, "2999-01-01", Some(1), "Numerário", None, &[item(f, 100)]).is_err()); // futura
        assert!(emitir(&c, None, 4, "2020-01-01", Some(1), "Numerário", None, &[item(f, 100)]).is_err()); // antes da factura
        let n: i64 = c.query_row("SELECT count(*) FROM recibo", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn documentos_anulados_e_notas_de_credito_nao_se_regularizam() {
        let c = base(true);
        let f = factura(&c);
        let d = hoje_t(&c);
        let nc = anular(&c, None, f, 2, "Erro").unwrap();
        assert!(emitir(&c, None, 4, &d, Some(1), "Numerário", None, &[item(f, 100)]).is_err()); // anulada
        assert!(emitir(&c, None, 4, &d, Some(1), "Numerário", None, &[item(nc, 100)]).is_err()); // NC
        assert!(listar_em_aberto(&c, Some(1)).unwrap().is_empty());
    }

    #[test]
    fn com_recibos_nao_se_anula() {
        let c = base(true);
        let f = factura(&c);
        emitir(&c, None, 4, &hoje_t(&c), Some(1), "Numerário", None, &[item(f, 100)]).unwrap();
        let e = anular(&c, None, f, 2, "Erro").unwrap_err();
        assert!(e.contains("recibos"));
    }

    #[test]
    fn consumidor_final_tem_os_seus_recibos() {
        let c = base(true);
        let f = emitir_doc(&c, None, "FT", 1, &hoje_t(&c), None, &[l(1, 1000)]).unwrap();
        assert_eq!(listar_em_aberto(&c, None).unwrap().len(), 1);
        assert!(listar_em_aberto(&c, Some(1)).unwrap().is_empty());
        let r = emitir(&c, None, 4, &hoje_t(&c), None, "Numerário", None, &[item(f, 100)]).unwrap();
        assert_eq!(obter(&c, r).unwrap().resumo.cliente_nif, "999999999");
    }

    #[test]
    fn recibo_emitido_e_imutavel() {
        let c = base(true);
        let f = factura(&c);
        let r = emitir(&c, None, 4, &hoje_t(&c), Some(1), "Numerário", None, &[item(f, 100)]).unwrap();
        assert!(c.execute("UPDATE recibo SET total_cent = 1 WHERE id = ?1", params![r]).is_err());
        assert!(c.execute("DELETE FROM recibo WHERE id = ?1", params![r]).is_err());
        assert!(c.execute("UPDATE recibo_item SET valor_cent = 1 WHERE recibo_id = ?1", params![r]).is_err());
        assert!(c.execute("DELETE FROM recibo_item WHERE recibo_id = ?1", params![r]).is_err());
    }

    #[test]
    fn sem_chave_nao_emite_recibos() {
        let c = base(false);
        // sem chave não há sequer facturas: insere-se uma directamente para testar o recibo
        c.execute(
            "INSERT INTO documento (serie_id, estabelecimento_id, tipo, numero, documento_no, data_documento, data_registo,
                 cliente_id, cliente_nome, cliente_nif, cliente_pais, empresa_nome, empresa_nif,
                 total_sem_iva_cent, total_iva_cent, total_cent, jws)
             VALUES (1, 1, 'FT', 1, 'FT FT2026A/1', '2026-01-01', '2026-01-01T00:00:00Z', 1, 'Cliente X', '5001234567',
                     'AO', 'Empresa Teste', '5003085775', 100, 0, 100, 'x')",
            [],
        )
        .unwrap();
        let e = emitir(&c, None, 4, &hoje_t(&c), Some(1), "Numerário", None, &[item(1, 100)]).unwrap_err();
        assert!(e.contains("chave de assinatura"));
    }

    #[test]
    fn estorno_exige_motivo_e_recibo_existente() {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::migrar(&mut c).unwrap();
        assert!(estornar(&c, None, 1, " ").is_err());
        assert!(estornar(&c, None, 999, "Engano").is_err());
    }
}

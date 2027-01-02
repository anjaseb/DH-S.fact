// Passo 5 da fase DH s.fact: entradas e saídas de caixa do dia.
use crate::cmds::{bloquear, exigir};
use crate::db::Guarda;
use rusqlite::params;
use serde::Serialize;
use tauri::State;

#[derive(Serialize)]
pub struct Movimento {
    hora: String,
    utilizador: String,
    descricao: String,
    valor_cent: i64, // positivo: entrada; negativo: saída
}

/// Movimentos de hoje: o administrador vê todos, o balconista só os seus.
#[tauri::command]
pub fn listar_caixa(estado: State<'_, Guarda>) -> Result<Vec<Movimento>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    let s = g.sessao.as_ref().ok_or("Sessão não iniciada.")?;
    movimentos(conn, s.papel == "admin", s.id)
}

fn movimentos(conn: &rusqlite::Connection, todos: bool, utilizador: i64) -> Result<Vec<Movimento>, String> {
    let mut q = conn
        .prepare(
            // Movimentos manuais, facturas-recibo em numerário (as notas de crédito saem como devolução) e recibos em numerário.
            "SELECT time(t.momento), u.nome, t.descricao, t.valor_cent FROM (
                SELECT momento, utilizador_id, descricao, valor_cent FROM movimento_caixa
                UNION ALL
                SELECT datetime(d.data_registo, 'localtime'), d.criado_por, 'Venda ' || d.documento_no,
                    d.total_cent - COALESCE((SELECT valor_cent FROM documento_retencao WHERE documento_id = d.id), 0)
                FROM documento d JOIN venda_forma v ON v.documento_id = d.id
                WHERE v.forma = 'Numerário'
                AND NOT EXISTS (SELECT 1 FROM correccao c JOIN documento o ON o.documento_no = c.rejeitado_no
                    JOIN venda_forma f ON f.documento_id = o.id WHERE c.documento_id = d.id AND f.forma = 'Numerário')
                UNION ALL
                -- Dinheiro devolvido: sai da caixa de quem fez a venda, na data da nota de crédito.
                SELECT datetime(n.data_registo, 'localtime'), COALESCE(n.criado_por, d.criado_por), 'Devolução ' || n.documento_no,
                    -(n.total_cent - COALESCE((SELECT valor_cent FROM documento_retencao WHERE documento_id = n.id), 0))
                FROM documento n JOIN documento d ON d.id = n.referencia_id JOIN venda_forma v ON v.documento_id = d.id
                WHERE n.tipo = 'NC' AND v.forma = 'Numerário'
                UNION ALL
                SELECT datetime(data_registo, 'localtime'), criado_por, 'Recibo ' || documento_no,
                    total_cent - COALESCE((SELECT retido_cent + cativo_cent FROM recibo_retencao WHERE recibo_id = recibo.id), 0)
                FROM recibo WHERE forma_pagamento = 'Numerário'
UNION ALL
      SELECT datetime(e.registado_em, 'localtime'), r.criado_por, 'Estorno ' || r.documento_no,
        -(r.total_cent - COALESCE((SELECT retido_cent + cativo_cent FROM recibo_retencao WHERE recibo_id = r.id), 0))
      FROM estorno e JOIN recibo r ON r.id = e.recibo_id WHERE r.forma_pagamento = 'Numerário'
             ) t JOIN utilizador u ON u.id = t.utilizador_id
             WHERE date(t.momento) = date('now', 'localtime') AND (?1 OR t.utilizador_id = ?2)
             ORDER BY t.momento DESC",
        )
        .map_err(|e| e.to_string())?;
    let linhas = q
        .query_map(params![todos, utilizador], |r| {
            Ok(Movimento { hora: r.get(0)?, utilizador: r.get(1)?, descricao: r.get(2)?, valor_cent: r.get(3)? })
        })
        .map_err(|e| e.to_string())?;
    linhas.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn registar_caixa(estado: State<'_, Guarda>, descricao: String, valor: i64) -> Result<(), String> {
    let descricao: String = descricao.trim().chars().take(200).collect();
    if descricao.is_empty() {
        return Err("Indique o motivo.".into());
    }
    if valor == 0 || !(-1_000_000_000_000..=1_000_000_000_000i64).contains(&valor) {
        return Err("Valor inválido.".into());
    }
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    let s = g.sessao.as_ref().ok_or("Sessão não iniciada.")?;
    conn.execute(
        "INSERT INTO movimento_caixa (utilizador_id, descricao, valor_cent) VALUES (?1, ?2, ?3)",
        params![s.id, descricao, valor],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Serialize)]
pub struct Fecho {
    momento: String,
    utilizador: String,
    esperado_cent: i64,
    contado_cent: i64,
}

/// Compara o dinheiro contado com o numerário de hoje de quem está na sessão.
#[tauri::command]
pub fn fechar_caixa(estado: State<'_, Guarda>, contado: i64) -> Result<(), String> {
    if !(0..=1_000_000_000_000i64).contains(&contado) {
        return Err("Valor inválido.".into());
    }
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    let s = g.sessao.as_ref().ok_or("Sessão não iniciada.")?;
    fechar_de(conn, s.id, contado)?;
    Ok(())
}

pub(crate) fn fechar_de(conn: &rusqlite::Connection, utilizador: i64, contado: i64) -> Result<i64, String> {
    if !(0..=1_000_000_000_000i64).contains(&contado) {
        return Err("Valor inválido.".into());
    }
    let hoje: i64 = movimentos(conn, false, utilizador)?.iter().map(|m| m.valor_cent).sum();
    let fechado: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(esperado_cent), 0) FROM fecho_caixa
             WHERE utilizador_id = ?1 AND date(momento) = date('now', 'localtime')",
            params![utilizador],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let esperado = hoje - fechado;
    conn.execute(
        "INSERT INTO fecho_caixa (utilizador_id, esperado_cent, contado_cent) VALUES (?1, ?2, ?3)",
        params![utilizador, esperado, contado],
    )
    .map_err(|e| e.to_string())?;
    Ok(esperado)
}

/// Últimos fechos: o administrador vê todos, o balconista só os seus.
#[tauri::command]
pub fn listar_fechos(estado: State<'_, Guarda>) -> Result<Vec<Fecho>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, false)?;
    let s = g.sessao.as_ref().ok_or("Sessão não iniciada.")?;
    let mut q = conn
        .prepare(
            "SELECT strftime('%d/%m/%Y %H:%M', f.momento), u.nome, f.esperado_cent, f.contado_cent
             FROM fecho_caixa f JOIN utilizador u ON u.id = f.utilizador_id
             WHERE ?1 OR f.utilizador_id = ?2 ORDER BY f.id DESC LIMIT 60",
        )
        .map_err(|e| e.to_string())?;
    let linhas = q
        .query_map(params![s.papel == "admin", s.id], |r| {
            Ok(Fecho { momento: r.get(0)?, utilizador: r.get(1)?, esperado_cent: r.get(2)?, contado_cent: r.get(3)? })
        })
        .map_err(|e| e.to_string())?;
    linhas.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

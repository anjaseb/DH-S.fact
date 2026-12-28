// Passo 5 da fase DH s.fact: contas a pagar (só o administrador).
use crate::cmds::{bloquear, exigir};
use crate::db::Guarda;
use rusqlite::params;
use serde::Serialize;
use tauri::State;

#[derive(Serialize)]
pub struct Conta {
    id: i64,
    fornecedor: String,
    descricao: String,
    valor_cent: i64,
    vence: String,
    pago_em: Option<String>,
    atrasada: bool,
}

#[tauri::command]
pub fn listar_contas(estado: State<'_, Guarda>) -> Result<Vec<Conta>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    // Por pagar primeiro, pela data de vencimento.
    let mut q = conn
        .prepare(
            "SELECT c.id, f.nome, c.descricao, c.valor_cent, c.vence, c.pago_em,
                    c.pago_em IS NULL AND c.vence < date('now', 'localtime')
             FROM conta_pagar c JOIN fornecedor f ON f.id = c.fornecedor_id
             ORDER BY c.pago_em IS NOT NULL, c.vence LIMIT 500",
        )
        .map_err(|e| e.to_string())?;
    let linhas = q
        .query_map([], |r| {
            Ok(Conta { id: r.get(0)?, fornecedor: r.get(1)?, descricao: r.get(2)?, valor_cent: r.get(3)?, vence: r.get(4)?, pago_em: r.get(5)?, atrasada: r.get(6)? })
        })
        .map_err(|e| e.to_string())?;
    linhas.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn registar_conta(estado: State<'_, Guarda>, fornecedor: i64, descricao: String, valor: i64, vence: String) -> Result<(), String> {
    let descricao: String = descricao.trim().chars().take(200).collect();
    if descricao.is_empty() {
        return Err("Indique a descrição.".into());
    }
    if !(1..=1_000_000_000_000i64).contains(&valor) {
        return Err("Valor inválido.".into());
    }
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    let n = conn
        .execute(
            "INSERT INTO conta_pagar (fornecedor_id, descricao, valor_cent, vence)
             SELECT id, ?2, ?3, date(?4) FROM fornecedor WHERE id = ?1 AND date(?4) IS NOT NULL",
            params![fornecedor, descricao, valor, vence],
        )
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Err("Escolha o fornecedor e uma data válida.".into());
    }
    Ok(())
}

#[tauri::command]
pub fn pagar_conta(estado: State<'_, Guarda>, id: i64, numerario: bool) -> Result<(), String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    let utilizador = g.sessao.as_ref().ok_or("Sessão não iniciada.")?.id;
    pagar(conn, utilizador, id, numerario)
}

// Em numerário, o pagamento também sai da caixa de quem o regista (tudo ou nada).
fn pagar(conn: &rusqlite::Connection, utilizador: i64, id: i64, numerario: bool) -> Result<(), String> {
    let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
    let n = tx
        .execute(
            "UPDATE conta_pagar SET pago_em = date('now', 'localtime') WHERE id = ?1 AND pago_em IS NULL",
            params![id],
        )
        .map_err(|e| e.to_string())?;
    if n == 1 && numerario {
        tx.execute(
            "INSERT INTO movimento_caixa (utilizador_id, descricao, valor_cent)
             SELECT ?1, substr('Pagamento a ' || f.nome || ': ' || c.descricao, 1, 200), -c.valor_cent
             FROM conta_pagar c JOIN fornecedor f ON f.id = c.fornecedor_id WHERE c.id = ?2",
            params![utilizador, id],
        )
        .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())
}

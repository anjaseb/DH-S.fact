//! Armazéns. O stock total continua no artigo (vendas e compras mexem na Loja);
//! aqui regista-se quanto desse total está guardado noutros armazéns. Loja = total - armazéns.
use crate::cmds::{bloquear, exigir};
use crate::db::Guarda;
use rusqlite::{params, Connection, OptionalExtension};
use tauri::State;

/// O armazém 0 é a Loja.
const LOJA: i64 = 0;

fn es<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[derive(serde::Serialize)]
pub struct Armazem {
    id: i64,
    nome: String,
}

#[derive(serde::Serialize)]
pub struct Saldo {
    artigo_id: i64,
    artigo: String,
    armazem_id: i64,
    quantidade_milesimos: i64,
}

#[derive(serde::Serialize)]
pub struct Armazens {
    armazens: Vec<Armazem>,
    saldos: Vec<Saldo>,
}

fn listar(c: &Connection) -> Result<Armazens, String> {
    let armazens = c
        .prepare("SELECT id, nome FROM armazem ORDER BY nome")
        .map_err(es)?
        .query_map([], |r| Ok(Armazem { id: r.get(0)?, nome: r.get(1)? }))
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    let saldos = c
        .prepare(
            "SELECT a.id, a.codigo || ' · ' || a.descricao, 0,
                    a.stock_milesimos - COALESCE((SELECT SUM(s.quantidade_milesimos) FROM stock_armazem s WHERE s.artigo_id = a.id), 0)
             FROM artigo a WHERE a.tipo = 'produto' AND a.activo
             UNION ALL
             SELECT a.id, a.codigo || ' · ' || a.descricao, s.armazem_id, s.quantidade_milesimos
             FROM stock_armazem s JOIN artigo a ON a.id = s.artigo_id WHERE s.quantidade_milesimos > 0
             ORDER BY 2, 3",
        )
        .map_err(es)?
        .query_map([], |r| {
            Ok(Saldo { artigo_id: r.get(0)?, artigo: r.get(1)?, armazem_id: r.get(2)?, quantidade_milesimos: r.get(3)? })
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    Ok(Armazens { armazens, saldos })
}

fn criar(c: &Connection, nome: &str) -> Result<(), String> {
    let nome = nome.trim();
    if nome.is_empty() || nome.chars().count() > 40 || nome.eq_ignore_ascii_case("loja") {
        return Err("Indique um nome (até 40 caracteres) diferente de Loja.".into());
    }
    c.execute("INSERT INTO armazem (nome) VALUES (?1)", params![nome])
        .map(|_| ())
        .map_err(|_| "Já existe um armazém com esse nome.".to_string())
}

fn transferir(c: &Connection, utilizador: Option<i64>, artigo: i64, de: i64, para: i64, qtd: i64) -> Result<(), String> {
    if de == para || qtd <= 0 {
        return Err("Escolha dois locais diferentes e uma quantidade maior que zero.".into());
    }
    let tx = c.unchecked_transaction().map_err(es)?;
    let total: i64 = tx
        .query_row("SELECT stock_milesimos FROM artigo WHERE id = ?1 AND tipo = 'produto'", params![artigo], |r| r.get(0))
        .optional()
        .map_err(es)?
        .ok_or("Produto não encontrado.")?;
    for local in [de, para] {
        let existe: i64 = tx.query_row("SELECT count(*) FROM armazem WHERE id = ?1", params![local], |r| r.get(0)).map_err(es)?;
        if local != LOJA && existe == 0 {
            return Err("Armazém não encontrado.".into());
        }
    }
    let disponivel: i64 = if de == LOJA {
        let fora: i64 = tx
            .query_row("SELECT COALESCE(SUM(quantidade_milesimos), 0) FROM stock_armazem WHERE artigo_id = ?1", params![artigo], |r| r.get(0))
            .map_err(es)?;
        total - fora
    } else {
        tx.query_row(
            "SELECT quantidade_milesimos FROM stock_armazem WHERE armazem_id = ?1 AND artigo_id = ?2",
            params![de, artigo],
            |r| r.get(0),
        )
        .optional()
        .map_err(es)?
        .unwrap_or(0)
    };
    if qtd > disponivel {
        return Err("Não há quantidade suficiente no local de origem.".into());
    }
    for (local, delta) in [(de, -qtd), (para, qtd)] {
        if local != LOJA {
            tx.execute(
                "INSERT INTO stock_armazem (armazem_id, artigo_id, quantidade_milesimos) VALUES (?1, ?2, ?3)
                 ON CONFLICT (armazem_id, artigo_id) DO UPDATE SET quantidade_milesimos = quantidade_milesimos + ?3",
                params![local, artigo, delta],
            )
            .map_err(es)?;
        }
    }
    tx.execute(
        "INSERT INTO transferencia (momento, artigo_id, de_id, para_id, quantidade_milesimos, criado_por)
         VALUES (datetime('now', 'localtime'), ?1, ?2, ?3, ?4, ?5)",
        params![artigo, de, para, qtd, utilizador],
    )
    .map_err(es)?;
    tx.commit().map_err(es)
}

#[tauri::command]
pub fn listar_armazens(estado: State<'_, Guarda>) -> Result<Armazens, String> {
    let g = bloquear(&estado)?;
    listar(exigir(&g, false)?)
}

#[tauri::command]
pub fn criar_armazem(estado: State<'_, Guarda>, nome: String) -> Result<(), String> {
    let g = bloquear(&estado)?;
    criar(exigir(&g, true)?, &nome)
}

#[tauri::command]
pub fn transferir_stock(estado: State<'_, Guarda>, artigo: i64, de: i64, para: i64, quantidade: i64) -> Result<(), String> {
    let g = bloquear(&estado)?;
    let uid = g.sessao.as_ref().map(|s| s.id);
    transferir(exigir(&g, true)?, uid, artigo, de, para, quantidade)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn transferencia_reparte_o_total_sem_o_alterar() {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::migrar(&mut c).unwrap();
        c.execute(
            "INSERT INTO artigo (codigo, descricao, tipo, unidade, preco_centimos, taxa_iva_bp, codigo_iva, tipo_operacao, stock_milesimos)
             VALUES ('P1', 'Produto', 'produto', 'un', 100, 1400, 'NOR', 'TB', 10000)",
            [],
        )
        .unwrap();
        let p = c.last_insert_rowid();
        criar(&c, "Depósito").unwrap();
        assert!(criar(&c, "Depósito").is_err());
        let d = c.last_insert_rowid();
        let d: i64 = c.query_row("SELECT id FROM armazem WHERE nome = 'Depósito'", [], |r| r.get(0)).unwrap_or(d);
        transferir(&c, None, p, LOJA, d, 4000).unwrap();
        assert!(transferir(&c, None, p, LOJA, d, 7000).is_err());
        assert!(transferir(&c, None, p, d, LOJA, 5000).is_err());
        transferir(&c, None, p, d, LOJA, 1000).unwrap();
        let s: Vec<(i64, i64)> = listar(&c).unwrap().saldos.iter().map(|x| (x.armazem_id, x.quantidade_milesimos)).collect();
        assert_eq!(s, vec![(0, 7000), (d, 3000)]);
    }
}

//! Validade dos produtos: avisa o que está vencido ou quase. Não mexe no stock nem nas facturas.
use crate::cmds::{bloquear, exigir};
use crate::db::Guarda;
use rusqlite::{params, Connection};
use tauri::State;

#[derive(serde::Serialize)]
pub struct Validade {
    id: i64,
    artigo: String,
    data: String,
    dias: i64,
}

fn listar(c: &Connection) -> Result<Vec<Validade>, String> {
    let mut q = c
        .prepare(
            "SELECT v.id, a.codigo || ' · ' || a.descricao, v.data,
                    CAST(julianday(v.data) - julianday(date('now', 'localtime')) AS INTEGER)
             FROM validade v JOIN artigo a ON a.id = v.artigo_id ORDER BY v.data, a.descricao",
        )
        .map_err(|e| e.to_string())?;
    let r = q
        .query_map([], |r| Ok(Validade { id: r.get(0)?, artigo: r.get(1)?, data: r.get(2)?, dias: r.get(3)? }))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string());
    r
}

fn juntar(c: &Connection, artigo: i64, data: &str) -> Result<(), String> {
    let n = c
        .execute(
            "INSERT INTO validade (artigo_id, data)
             SELECT id, ?2 FROM artigo WHERE id = ?1 AND date(?2) = ?2",
            params![artigo, data],
        )
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Err("Escolha um artigo e uma data válida.".into());
    }
    Ok(())
}

#[tauri::command]
pub fn listar_validades(estado: State<'_, Guarda>) -> Result<Vec<Validade>, String> {
    let g = bloquear(&estado)?;
    listar(exigir(&g, false)?)
}

#[tauri::command]
pub fn juntar_validade(estado: State<'_, Guarda>, artigo: i64, data: String) -> Result<(), String> {
    let g = bloquear(&estado)?;
    juntar(exigir(&g, true)?, artigo, &data)
}

#[tauri::command]
pub fn remover_validade(estado: State<'_, Guarda>, id: i64) -> Result<(), String> {
    let g = bloquear(&estado)?;
    exigir(&g, true)?
        .execute("DELETE FROM validade WHERE id = ?1", params![id])
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn recusa_artigo_ou_data_invalidos() {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::migrar(&mut c).unwrap();
        assert!(juntar(&c, 999, "2027-01-01").is_err());
        assert!(listar(&c).unwrap().is_empty());
    }
}

// Passo 7 da fase DH s.fact: lucro bruto por artigo (só o administrador).
use crate::cmds::{bloquear, exigir};
use crate::db::Guarda;
use rusqlite::params;
use serde::Serialize;
use tauri::State;

#[derive(Serialize)]
pub struct Lucro {
    artigo: String,
    vendas_cent: i64,
    custo_cent: i64,
}

/// Só conta as linhas com custo registado no momento da venda; as notas de crédito subtraem.
#[tauri::command]
pub fn relatorio_lucro(estado: State<'_, Guarda>, inicio: String, fim: String) -> Result<Vec<Lucro>, String> {
    let g = bloquear(&estado)?;
    let conn = exigir(&g, true)?;
    let mut q = conn
        .prepare(
            "SELECT l.codigo || ' · ' || l.descricao,
                    SUM(CASE d.tipo WHEN 'NC' THEN -l.valor_linha_cent ELSE l.valor_linha_cent END),
                    SUM(CASE d.tipo WHEN 'NC' THEN -1 ELSE 1 END
                        * CAST(ROUND(l.quantidade_milesimos * c.custo_unit_cent / 1000.0) AS INTEGER))
             FROM documento_linha l
             JOIN documento d ON d.id = l.documento_id
             JOIN linha_custo c ON c.linha_id = l.id
             WHERE d.data_documento BETWEEN ?1 AND ?2 AND d.id NOT IN (SELECT id FROM documento_substituido)
             GROUP BY l.codigo, l.descricao ORDER BY 2 DESC",
        )
        .map_err(|e| e.to_string())?;
    let linhas = q
        .query_map(params![inicio, fim], |r| Ok(Lucro { artigo: r.get(0)?, vendas_cent: r.get(1)?, custo_cent: r.get(2)? }))
        .map_err(|e| e.to_string())?;
    linhas.collect::<Result<_, _>>().map_err(|e| e.to_string())
}

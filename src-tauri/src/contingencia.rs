//! Contingência (art. 18.º do DP 71/25): sem comunicação com a AGT, emite-se offline, com a menção
//! no documento, e submete-se depois. A AGT deve ser informada pelo contribuinte.
//! A CONFIRMAR na homologação: se a AGT exige série própria ou um campo próprio no envio.
use crate::cmds::{bloquear, exigir};
use crate::db::Guarda;
use rusqlite::{params, Connection};
use tauri::State;

fn activa(c: &Connection) -> Result<bool, String> {
    c.query_row("SELECT EXISTS (SELECT 1 FROM configuracao WHERE chave = 'contingencia' AND valor = '1')", [], |r| r.get(0))
        .map_err(|e| e.to_string())
}

fn definir(c: &Connection, ligar: bool) -> Result<(), String> {
    c.execute(
        "INSERT INTO configuracao (chave, valor) VALUES ('contingencia', ?1)
         ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor",
        params![if ligar { "1" } else { "" }],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// Uma série de contingência só se usa com a contingência ligada. Com ela ligada, e havendo série de
/// contingência activa do mesmo tipo, estabelecimento e ano, é essa que se usa.
pub(crate) fn serie_permitida(c: &Connection, serie_id: i64) -> Result<(), String> {
    let serie = c.query_row(
        "SELECT s.contingencia, EXISTS (SELECT 1 FROM serie k WHERE k.contingencia = 1 AND k.activa = 1
             AND k.estabelecimento_id = s.estabelecimento_id AND k.tipo_documento = s.tipo_documento AND k.ano = s.ano)
         FROM serie s WHERE s.id = ?1",
        params![serie_id],
        |r| Ok((r.get::<_, bool>(0)?, r.get::<_, bool>(1)?)),
    );
    // Série inexistente: quem emite dá a mensagem própria.
    let Ok((de_contingencia, ha_contingencia)) = serie else { return Ok(()) };
    let ligada = activa(c)?;
    if de_contingencia && !ligada {
        return Err("Esta é uma série de contingência: só se usa com o modo de contingência ligado.".into());
    }
    if !de_contingencia && ligada && ha_contingencia {
        return Err("A contingência está ligada: escolha a série de contingência.".into());
    }
    Ok(())
}

/// Verdadeiro se o documento (ou recibo) saiu em contingência e a AGT ainda não o validou.
pub(crate) fn pendente(c: &Connection, tipo: &str, id: i64) -> Result<bool, String> {
    c.query_row(
        "SELECT EXISTS (SELECT 1 FROM contingencia k WHERE k.tipo = ?1 AND k.origem_id = ?2
            AND NOT EXISTS (SELECT 1 FROM envio e WHERE e.estado = 'validado'
                AND CASE ?1 WHEN 'documento' THEN e.documento_id ELSE e.recibo_id END = ?2))",
        params![tipo, id],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn estado_contingencia(estado: State<'_, Guarda>) -> Result<bool, String> {
    let g = bloquear(&estado)?;
    activa(exigir(&g, false)?)
}

#[tauri::command]
pub fn definir_contingencia(estado: State<'_, Guarda>, ligar: bool) -> Result<(), String> {
    let g = bloquear(&estado)?;
    definir(exigir(&g, true)?, ligar)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::documentos::testes::{base, hoje_t, l};

    #[test]
    fn so_marca_o_que_e_emitido_em_contingencia_ate_ser_validado() {
        let c = base(true);
        let emitir = || crate::documentos::emitir(&c, None, "FT", 1, &hoje_t(&c), Some(1), &[l(1, 1000)]).unwrap();
        let normal = emitir();
        definir(&c, true).unwrap();
        let fora = emitir();
        definir(&c, false).unwrap();
        assert!(!pendente(&c, "documento", normal).unwrap());
        assert!(pendente(&c, "documento", fora).unwrap());
        c.execute("UPDATE envio SET estado = 'validado' WHERE documento_id = ?1", [fora]).unwrap();
        assert!(!pendente(&c, "documento", fora).unwrap());
    }
}

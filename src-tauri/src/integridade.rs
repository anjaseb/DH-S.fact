//! Verifica a base de dados. Se estiver comprometida, deixa consultar e restaurar, mas não emitir.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::Connection;

/// Ficheiro que trava as cópias automáticas, para uma base estragada não substituir cópias boas.
pub const MARCADOR: &str = "integridade-falhou";

static PROBLEMA: Mutex<Option<String>> = Mutex::new(None);

fn es(e: impl ToString) -> String {
    e.to_string()
}

fn textos(c: &Connection, sql: &str) -> Result<Vec<String>, String> {
    let mut q = c.prepare(sql).map_err(es)?;
    let v = q.query_map([], |r| r.get::<_, String>(0)).map_err(es)?.collect::<Result<Vec<_>, _>>().map_err(es)?;
    Ok(v)
}

fn examinar(c: &Connection) -> Result<(), String> {
    // Páginas alteradas fora do programa (só devolve linhas quando há erros).
    let em_ficheiro = c.path().is_some_and(|p| !p.is_empty());
    if em_ficheiro && !textos(c, "PRAGMA cipher_integrity_check")?.is_empty() {
        return Err("o ficheiro foi alterado ou está danificado".into());
    }
    if textos(c, "PRAGMA quick_check")? != ["ok"] {
        return Err("a estrutura da base de dados está danificada".into());
    }
    // As protecções (gatilhos) têm de estar todas presentes.
    let mut modelo = Connection::open_in_memory().map_err(es)?;
    crate::db::migrar(&mut modelo)?;
    const GATILHOS: &str = "SELECT name FROM sqlite_master WHERE type = 'trigger'";
    let presentes = textos(c, GATILHOS)?;
    if textos(&modelo, GATILHOS)?.iter().any(|g| !presentes.contains(g)) {
        return Err("faltam protecções dos documentos".into());
    }
    // Um documento ou recibo apagado deixa um buraco na numeração da série.
    for tabela in ["documento", "recibo"] {
        let sql = format!(
            "SELECT EXISTS (SELECT 1 FROM {tabela} GROUP BY serie_id HAVING MAX(numero) - MIN(numero) + 1 <> COUNT(*))"
        );
        if c.query_row(&sql, [], |r| r.get::<_, bool>(0)).map_err(es)? {
            return Err("há números em falta numa série".into());
        }
    }
    Ok(())
}

/// Examina a base e guarda o resultado. `dir` é a pasta de dados do programa.
pub fn verificar(c: &Connection, dir: &Path) {
    let resultado = examinar(c);
    let marcador = dir.join(MARCADOR);
    match &resultado {
        Ok(()) => {
            let _ = std::fs::remove_file(marcador);
        }
        Err(e) => {
            let _ = std::fs::write(marcador, e);
        }
    }
    if let Ok(mut p) = PROBLEMA.lock() {
        *p = resultado.err();
    }
}

pub fn problema() -> Option<String> {
    PROBLEMA.lock().ok().and_then(|p| p.clone())
}

pub fn exigir_integra() -> Result<(), String> {
    match problema() {
        Some(e) => Err(format!("Emissão parada: {e}. Restaure uma cópia de segurança ou contacte o produtor.")),
        None => Ok(()),
    }
}

#[tauri::command]
pub fn estado_integridade() -> Option<String> {
    problema()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn detecta_gatilho_apagado() {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::migrar(&mut c).unwrap();
        assert!(examinar(&c).is_ok());
        c.execute_batch("DROP TRIGGER estorno_imutavel_del").unwrap();
        assert!(examinar(&c).is_err());
    }
}

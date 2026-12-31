//! Preparação para emitir logo, sem esperar pela AGT.
//!
//! Para emitir um documento são precisas duas coisas: uma chave de assinatura e uma série. Até agora
//! ambas tinham de ser registadas à mão, e sem elas o botão «Emitir» recusava. Aqui o programa cria o que
//! falta, uma só vez:
//! - uma **chave local** (RSA de 2048 bits), guardada na base cifrada, marcada como «local»;
//! - uma série por tipo de documento (FT, FR, FA, NC e RG), para o ano e para cada estabelecimento
//!   (por exemplo `FT2026DH`).
//!
//! Estes documentos não têm valor fiscal: a chave não está registada na AGT e as séries não foram
//! atribuídas por ela. A folha impressa já avisa «DOCUMENTO SEM VALOR FISCAL» enquanto o programa não
//! tiver número de certificação. Quando se passar à AGT, importa-se a chave verdadeira (que apaga a marca
//! «local») e pedem-se as séries à AGT.

use crate::assinatura;
use rsa::{
    pkcs8::{EncodePrivateKey, LineEnding},
    RsaPrivateKey, RsaPublicKey,
};
use rusqlite::{params, Connection};

fn es(e: rusqlite::Error) -> String {
    e.to_string()
}

/// Tipos de documento para os quais se criam séries.
pub const TIPOS: [&str; 5] = ["FT", "FR", "FA", "NC", "RG"];
/// Chave da tabela `configuracao` que marca a chave activa como «local».
pub const CHAVE_LOCAL: &str = "chave_local";

/// Gera uma chave RSA de 2048 bits em PEM (PKCS#8).
pub fn gerar_chave_pem() -> Result<String, String> {
    use argon2::password_hash::rand_core::OsRng;
    let chave = RsaPrivateKey::new(&mut OsRng, 2048).map_err(|e| e.to_string())?;
    let pem = chave.to_pkcs8_pem(LineEnding::LF).map_err(|e| e.to_string())?;
    Ok(pem.to_string())
}

/// Diz se a chave activa foi criada pelo próprio programa.
pub fn chave_e_local(conn: &Connection) -> Result<bool, String> {
    let n: i64 = conn
        .query_row("SELECT count(*) FROM configuracao WHERE chave = ?1 AND valor = '1'", params![CHAVE_LOCAL], |r| r.get(0))
        .map_err(es)?;
    Ok(n > 0)
}

/// Tira a marca «local» (quando se importa a chave verdadeira).
pub fn limpar_marca_local(conn: &Connection) -> Result<(), String> {
    conn.execute("DELETE FROM configuracao WHERE chave = ?1", params![CHAVE_LOCAL]).map_err(es)?;
    Ok(())
}

#[derive(Debug, Default, PartialEq)]
pub struct Preparado {
    pub chave_criada: bool,
    pub series_criadas: usize,
}

/// Condição SQL que reconhece uma série criada pelo próprio programa (ver `garantir_com`).
const SERIE_LOCAL: &str = "codigo = tipo_documento || ano || 'DH' || CASE estabelecimento_id WHEN 1 THEN '' ELSE estabelecimento_id END";

/// Com a chave verdadeira activa: desactiva as séries locais e tira da fila de envio os documentos e
/// recibos dessas séries, que não têm valor fiscal. Não faz nada enquanto a chave for a local.
pub fn limpar_series_locais(conn: &Connection) -> Result<(), String> {
    if chave_e_local(conn)? {
        return Ok(());
    }
    for (tabela, coluna) in [("documento", "documento_id"), ("recibo", "recibo_id")] {
        conn.execute(
            &format!(
                "DELETE FROM envio WHERE estado IN ('pendente', 'rejeitado') AND {coluna} IN
                     (SELECT id FROM {tabela} WHERE serie_id IN (SELECT id FROM serie WHERE {SERIE_LOCAL}))"
            ),
            [],
        )
        .map_err(es)?;
    }
    conn.execute(&format!("UPDATE serie SET activa = 0 WHERE activa = 1 AND {SERIE_LOCAL}"), []).map_err(es)?;
    Ok(())
}

/// Chamada ao importar a chave verdadeira, ANTES de tirar a marca «local»: tudo o que está na fila
/// foi assinado com a chave local e não pode seguir para a AGT.
pub fn abandonar_chave_local(conn: &Connection) -> Result<(), String> {
    if !chave_e_local(conn)? {
        return Ok(());
    }
    conn.execute("DELETE FROM envio WHERE estado IN ('pendente', 'rejeitado')", []).map_err(es)?;
    limpar_marca_local(conn)?;
    limpar_series_locais(conn)
}

/// Cria a chave local e, só enquanto a chave for a local, as séries que faltam.
pub fn garantir(conn: &Connection, utilizador_id: Option<i64>) -> Result<Preparado, String> {
    garantir_com(conn, utilizador_id, &gerar_chave_pem)
}

/// Igual a `garantir`, com o gerador de chaves à escolha (os testes usam uma chave já gerada).
pub fn garantir_com(
    conn: &Connection,
    utilizador_id: Option<i64>,
    gerar: &dyn Fn() -> Result<String, String>,
) -> Result<Preparado, String> {
    let mut r = Preparado::default();

    let com_chave: i64 = conn
        .query_row("SELECT count(*) FROM chave_contribuinte WHERE activa = 1", [], |x| x.get(0))
        .map_err(es)?;
    if com_chave == 0 {
        let pem = gerar()?;
        let chave = assinatura::ler_chave_privada(&pem)?;
        let publica = RsaPublicKey::from(&chave);
        let impressao = assinatura::impressao_digital(&publica)?;
        let bits = assinatura::bits(&chave) as i64;
        conn.execute(
            "INSERT INTO chave_contribuinte (pem, bits, impressao_digital, importada_por) VALUES (?1, ?2, ?3, ?4)",
            params![pem.trim(), bits, impressao, utilizador_id],
        )
        .map_err(es)?;
        conn.execute(
            "INSERT INTO configuracao (chave, valor) VALUES (?1, '1') ON CONFLICT(chave) DO UPDATE SET valor = '1'",
            params![CHAVE_LOCAL],
        )
        .map_err(es)?;
        r.chave_criada = true;
    }

    // Com a chave verdadeira, as séries são as atribuídas pela AGT: não se criam séries locais.
    if !chave_e_local(conn)? {
        return Ok(r);
    }

    let ano: i64 = conn
        .query_row("SELECT CAST(strftime('%Y', 'now', '+1 hour') AS INTEGER)", [], |x| x.get(0))
        .map_err(es)?;
    let mut st = conn.prepare("SELECT id FROM estabelecimento WHERE activo = 1 ORDER BY id").map_err(es)?;
    let estabelecimentos = st
        .query_map([], |x| x.get::<_, i64>(0))
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    for est in estabelecimentos {
        for tipo in TIPOS {
            let existe: i64 = conn
                .query_row(
                    "SELECT count(*) FROM serie WHERE estabelecimento_id = ?1 AND tipo_documento = ?2 AND ano = ?3 AND activa = 1",
                    params![est, tipo, ano],
                    |x| x.get(0),
                )
                .map_err(es)?;
            if existe > 0 {
                continue;
            }
            let sufixo = if est == 1 { String::new() } else { est.to_string() };
            let codigo = format!("{}{}DH{}", tipo, ano, sufixo);
            let n = conn
                .execute(
                    "INSERT OR IGNORE INTO serie (estabelecimento_id, tipo_documento, codigo, ano) VALUES (?1, ?2, ?3, ?4)",
                    params![est, tipo, codigo, ano],
                )
                .map_err(es)?;
            r.series_criadas += n;
        }
    }
    Ok(r)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::documentos::testes::{base, hoje_t, l, pem};
    use crate::documentos::{anular, emitir};

    fn chave_de_teste() -> Result<String, String> {
        Ok(pem().clone())
    }

    fn ano_actual(c: &Connection) -> i64 {
        hoje_t(c)[..4].parse::<i64>().unwrap()
    }

    #[test]
    fn cria_a_chave_local_e_as_series_que_faltam() {
        let c = base(false); // sem chave
        let ano = ano_actual(&c);
        assert!(!chave_e_local(&c).unwrap());
        let p = garantir_com(&c, None, &chave_de_teste).unwrap();
        assert!(p.chave_criada);
        assert!(chave_e_local(&c).unwrap());
        // há uma chave activa e é utilizável
        let chave = crate::cmds::chave_activa(&c).unwrap();
        assert_eq!(assinatura::bits(&chave), 2048);
        // uma série activa de cada tipo para o ano actual
        for tipo in TIPOS {
            let n: i64 = c
                .query_row(
                    "SELECT count(*) FROM serie WHERE estabelecimento_id = 1 AND tipo_documento = ?1 AND ano = ?2 AND activa = 1",
                    params![tipo, ano],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "{}", tipo);
        }
        // uma segunda vez não cria nada
        let p2 = garantir_com(&c, None, &chave_de_teste).unwrap();
        assert_eq!(p2, Preparado { chave_criada: false, series_criadas: 0 });
    }

    #[test]
    fn nao_mexe_na_chave_nem_nas_series_que_ja_existem() {
        let c = base(true); // com chave e com séries de 2026
        let antes: i64 = c.query_row("SELECT count(*) FROM serie", [], |r| r.get(0)).unwrap();
        let p = garantir_com(&c, None, &|| Err("não devia gerar chave".to_string())).unwrap();
        assert!(!p.chave_criada);
        assert!(!chave_e_local(&c).unwrap());
        let depois: i64 = c.query_row("SELECT count(*) FROM serie", [], |r| r.get(0)).unwrap();
        assert_eq!(depois - antes, p.series_criadas as i64);
    }

    #[test]
    fn cada_estabelecimento_activo_tem_as_suas_series() {
        let c = base(false);
        c.execute("INSERT INTO estabelecimento (nome, morada) VALUES ('Loja 2', 'Rua 2')", []).unwrap();
        garantir_com(&c, None, &chave_de_teste).unwrap();
        let ano = ano_actual(&c);
        let codigo: String = c
            .query_row(
                "SELECT codigo FROM serie WHERE estabelecimento_id = 2 AND tipo_documento = 'FT' AND ano = ?1",
                params![ano],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(codigo, format!("FT{}DH2", ano));
        // um estabelecimento desactivado não ganha séries
        c.execute("INSERT INTO estabelecimento (nome, morada, activo) VALUES ('Fechada', 'Rua 3', 0)", []).unwrap();
        garantir_com(&c, None, &chave_de_teste).unwrap();
        let n: i64 = c.query_row("SELECT count(*) FROM serie WHERE estabelecimento_id = 3", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn depois_de_preparar_ja_se_emite_e_anula() {
        let c = base(false);
        garantir_com(&c, None, &chave_de_teste).unwrap();
        let ano = ano_actual(&c);
        let serie = |tipo: &str| -> i64 {
            c.query_row(
                "SELECT id FROM serie WHERE estabelecimento_id = 1 AND tipo_documento = ?1 AND ano = ?2 AND activa = 1 ORDER BY id DESC LIMIT 1",
                params![tipo, ano],
                |r| r.get(0),
            )
            .unwrap()
        };
        let d = hoje_t(&c);
        let ft = emitir(&c, None, "FT", serie("FT"), &d, Some(1), &[l(1, 1000)]).unwrap();
        let nc = anular(&c, None, ft, serie("NC"), "Teste").unwrap();
        assert!(nc > ft);
        let no: String = c.query_row("SELECT documento_no FROM documento WHERE id = ?1", params![ft], |r| r.get(0)).unwrap();
        assert!(no.starts_with("FT FT"), "{}", no);
        assert!(no.ends_with("/1"), "{}", no);
    }

    #[test]
    fn marca_local_limpa_se_com_a_chave_verdadeira() {
        let c = base(false);
        garantir_com(&c, None, &chave_de_teste).unwrap();
        assert!(chave_e_local(&c).unwrap());
        limpar_marca_local(&c).unwrap();
        assert!(!chave_e_local(&c).unwrap());
    }
}

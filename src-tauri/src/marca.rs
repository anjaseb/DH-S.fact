//! Logótipo da empresa, para o topo das facturas e dos recibos.
//!
//! Guarda-se na tabela `configuracao` como endereço `data:` (PNG ou JPEG, até 400 KB). Sem logótipo, a
//! folha mostra o monograma «DH» (desenhado na interface). O que se aceita é validado aqui: tipo,
//! tamanho e os primeiros bytes do ficheiro, para que só entrem imagens verdadeiras.

use base64::{engine::general_purpose::STANDARD, Engine};
use rusqlite::{params, Connection, OptionalExtension};

fn es(e: rusqlite::Error) -> String {
    e.to_string()
}

const CHAVE_LOGO: &str = "logo_empresa";
const MAX_BYTES: usize = 400_000;

/// Confirma que o texto é um endereço `data:` de uma imagem PNG ou JPEG verdadeira e pequena.
pub fn validar(dados: &str) -> Result<(), String> {
    if dados.len() > MAX_BYTES * 2 {
        return Err(format!("A imagem é demasiado grande (máximo {} KB).", MAX_BYTES / 1000));
    }
    let (png, resto) = if let Some(r) = dados.strip_prefix("data:image/png;base64,") {
        (true, r)
    } else if let Some(r) = dados.strip_prefix("data:image/jpeg;base64,") {
        (false, r)
    } else {
        return Err("O logótipo tem de ser uma imagem PNG ou JPEG.".to_string());
    };
    let bytes = STANDARD.decode(resto.trim()).map_err(|_| "Imagem inválida.".to_string())?;
    if bytes.len() > MAX_BYTES {
        return Err(format!("A imagem é demasiado grande (máximo {} KB).", MAX_BYTES / 1000));
    }
    let verdadeira = if png { bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) } else { bytes.starts_with(&[0xFF, 0xD8, 0xFF]) };
    if !verdadeira {
        return Err("O ficheiro não é uma imagem PNG ou JPEG válida.".to_string());
    }
    Ok(())
}

/// O logótipo guardado, se houver.
pub fn ler(conn: &Connection) -> Result<Option<String>, String> {
    conn.query_row("SELECT valor FROM configuracao WHERE chave = ?1", params![CHAVE_LOGO], |r| r.get(0))
        .optional()
        .map_err(es)
}

/// Guarda o logótipo (já validado) ou apaga-o, se `None`.
pub fn gravar(conn: &Connection, dados: Option<&str>) -> Result<(), String> {
    match dados {
        Some(d) => {
            validar(d)?;
            conn.execute(
                "INSERT INTO configuracao (chave, valor) VALUES (?1, ?2) ON CONFLICT(chave) DO UPDATE SET valor = excluded.valor",
                params![CHAVE_LOGO, d],
            )
            .map_err(es)?;
        }
        None => {
            conn.execute("DELETE FROM configuracao WHERE chave = ?1", params![CHAVE_LOGO]).map_err(es)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::documentos::testes::base;

    fn png(extra: usize) -> String {
        let mut b: Vec<u8> = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A];
        b.extend(std::iter::repeat(0u8).take(extra));
        format!("data:image/png;base64,{}", STANDARD.encode(b))
    }

    fn jpeg() -> String {
        format!("data:image/jpeg;base64,{}", STANDARD.encode([0xFFu8, 0xD8, 0xFF, 0xE0, 0x00, 0x10]))
    }

    #[test]
    fn aceita_png_e_jpeg_verdadeiros() {
        assert!(validar(&png(10)).is_ok());
        assert!(validar(&jpeg()).is_ok());
    }

    #[test]
    fn recusa_o_que_nao_e_imagem_ou_e_grande_demais() {
        assert!(validar("").is_err());
        assert!(validar("data:image/gif;base64,R0lGODlh").is_err());
        assert!(validar("data:image/svg+xml;base64,PHN2Zz48L3N2Zz4=").is_err());
        assert!(validar("https://exemplo.ao/logo.png").is_err());
        assert!(validar("data:image/png;base64,@@@").is_err());
        // diz PNG mas os bytes são de texto
        let falso = format!("data:image/png;base64,{}", STANDARD.encode(b"<html>"));
        assert!(validar(&falso).is_err());
        // diz JPEG mas os bytes são de PNG
        let trocado = png(10).replace("image/png", "image/jpeg");
        assert!(validar(&trocado).is_err());
        // pequeno é aceite, acima de 400 KB não
        assert!(validar(&png(399_000)).is_ok());
        assert!(validar(&png(401_000)).is_err());
    }

    #[test]
    fn guarda_le_e_apaga() {
        let c = base(false);
        assert_eq!(ler(&c).unwrap(), None);
        let p = png(20);
        gravar(&c, Some(&p)).unwrap();
        assert_eq!(ler(&c).unwrap(), Some(p));
        let j = jpeg();
        gravar(&c, Some(&j)).unwrap();
        assert_eq!(ler(&c).unwrap(), Some(j));
        assert!(gravar(&c, Some("data:image/png;base64,AAAA")).is_err());
        assert_eq!(ler(&c).unwrap().unwrap(), jpeg());
        gravar(&c, None).unwrap();
        assert_eq!(ler(&c).unwrap(), None);
    }
}

//! Passo 11: cópias de segurança e restauro.
//!
//! Uma cópia de segurança é a própria base de dados cifrada, voltada a cifrar com uma senha
//! escolhida por quem a faz (SQLCipher, PBKDF2-HMAC-SHA512). Por isso a cópia abre em qualquer
//! computador só com a senha, sem precisar da chave guardada no cofre do Windows, e leva tudo:
//! documentos, recibos, clientes e a chave de assinatura do contribuinte.
//!
//! O restauro faz o caminho inverso: a cópia é voltada a cifrar com a chave deste computador e
//! só depois substitui a base de dados. Os dados que estavam antes nunca são apagados: ficam
//! postos de lado, com a marca da hora.

use crate::db::{self, MIGRACOES};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

pub const EXTENSAO: &str = "fiskora-copia";
pub const SENHA_MIN: usize = 10;
const SENHA_MAX: usize = 200;
const CHAVE_ULTIMA_COPIA: &str = "ultima_copia";
const MSG_SENHA: &str = "Senha incorrecta, ou o ficheiro não é uma cópia do DH s.fact (ou está danificado).";

fn es(e: impl ToString) -> String {
    e.to_string()
}

/// Como uma base de dados está cifrada: com a chave de 256 bits do computador ou com uma senha.
pub enum Cifra<'a> {
    Chave(&'a str),
    Senha(&'a str),
}

impl Cifra<'_> {
    fn aplicar(&self, conn: &Connection) -> Result<(), String> {
        match self {
            Cifra::Chave(c) => db::aplicar_chave(conn, c),
            Cifra::Senha(s) => conn.pragma_update(None, "key", *s).map_err(es),
        }
    }

    fn recifrar(&self, conn: &Connection) -> Result<(), String> {
        match self {
            Cifra::Chave(c) => {
                if c.len() != 64 || !c.chars().all(|x| x.is_ascii_hexdigit()) {
                    return Err("Chave de cifra inválida.".into());
                }
                conn.execute_batch(&format!("PRAGMA rekey = \"x'{c}'\";")).map_err(es)
            }
            Cifra::Senha(s) => conn.pragma_update(None, "rekey", *s).map_err(es),
        }
    }
}

/// O que se sabe de uma cópia depois de aberta e verificada.
#[derive(Serialize, Clone, Debug)]
pub struct InfoCopia {
    pub versao_esquema: i64,
    pub empresa: Option<String>,
    pub nif: Option<String>,
}

pub fn validar_senha(s: &str) -> Result<(), String> {
    let n = s.chars().count();
    if n < SENHA_MIN {
        return Err(format!("A senha da cópia deve ter pelo menos {SENHA_MIN} caracteres."));
    }
    if n > SENHA_MAX {
        return Err(format!("A senha da cópia pode ter no máximo {SENHA_MAX} caracteres."));
    }
    Ok(())
}

fn com_sufixo(p: &Path, s: &str) -> PathBuf {
    let mut o = p.as_os_str().to_owned();
    o.push(s);
    PathBuf::from(o)
}

fn mesmo_ficheiro(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

/// Dia de hoje (UTC), no formato AAAA-MM-DD.
pub fn data_hoje() -> String {
    Connection::open_in_memory()
        .and_then(|c| c.query_row("SELECT date('now')", [], |r| r.get::<_, String>(0)))
        .unwrap_or_else(|_| "copia".into())
}

/// Verifica que a base aberta é uma base do DH s.fact íntegra e que este programa a entende.
fn verificar(conn: &Connection) -> Result<InfoCopia, String> {
    let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(es)?;
    if v < 1 {
        return Err("O ficheiro não é uma cópia do DH s.fact.".into());
    }
    if v > MIGRACOES.len() as i64 {
        return Err("Esta cópia foi feita por uma versão mais recente do DH s.fact. Actualize o programa.".into());
    }
    for t in ["empresa", "utilizador", "documento", "recibo"] {
        let n: i64 = conn
            .query_row("SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1", params![t], |r| r.get(0))
            .map_err(es)?;
        if n != 1 {
            return Err("O ficheiro não é uma cópia do DH s.fact.".into());
        }
    }
    let qc: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0)).map_err(es)?;
    if qc != "ok" {
        return Err("A cópia está danificada (a verificação de integridade falhou).".into());
    }
    let emp: Option<(String, String)> = conn
        .query_row("SELECT nome, nif FROM empresa WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(es)?;
    Ok(InfoCopia {
        versao_esquema: v,
        empresa: emp.as_ref().map(|e| e.0.clone()),
        nif: emp.map(|e| e.1),
    })
}

fn abrir_e_verificar(caminho: &Path, cifra: &Cifra) -> Result<InfoCopia, String> {
    let c = Connection::open(caminho).map_err(es)?;
    cifra.aplicar(&c)?;
    c.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0))
        .map_err(|_| MSG_SENHA.to_string())?;
    verificar(&c)
}

/// Copia o ficheiro `de`, volta a cifrá-lo e grava o resultado em `para`.
/// Trabalha num ficheiro provisório: se algo falhar, `para` não é tocado.
fn copiar_recifrando(de: &Path, cifra_de: &Cifra, para: &Path, cifra_para: &Cifra) -> Result<InfoCopia, String> {
    let tmp = com_sufixo(para, ".parcial");
    let _ = fs::remove_file(&tmp);
    let r = (|| -> Result<InfoCopia, String> {
        fs::copy(de, &tmp).map_err(|e| format!("Não foi possível copiar o ficheiro: {e}"))?;
        {
            let c = Connection::open(&tmp).map_err(es)?;
            cifra_de.aplicar(&c)?;
            c.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0))
                .map_err(|_| MSG_SENHA.to_string())?;
            cifra_para.recifrar(&c)?;
        }
        // Prova de leitura com a nova cifra, antes de dar o ficheiro por bom.
        abrir_e_verificar(&tmp, cifra_para)
    })();
    match r {
        Ok(info) => {
            if let Err(e) = fs::rename(&tmp, para) {
                let _ = fs::remove_file(&tmp);
                return Err(format!("Não foi possível gravar o ficheiro: {e}"));
            }
            Ok(info)
        }
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

// ---------------------------------------------------------------- cópia de segurança

/// Cria a cópia de segurança em `destino`, protegida por `senha`.
/// `db_ficheiro` é a base de dados em uso; `conn` é a ligação aberta a ela (sem transacção a meio).
pub fn criar(db_ficheiro: &Path, conn: &Connection, chave_hex: &str, destino: &Path, senha: &str) -> Result<InfoCopia, String> {
    validar_senha(senha)?;
    if mesmo_ficheiro(destino, db_ficheiro) {
        return Err("Escolha outro local: não se pode gravar a cópia por cima da base de dados em uso.".into());
    }
    // Garante que tudo o que está pendente já está no ficheiro (não faz nada fora do modo WAL).
    let _ = conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
    copiar_recifrando(db_ficheiro, &Cifra::Chave(chave_hex), destino, &Cifra::Senha(senha))
}

/// Lê (sem alterar nada) o que a cópia contém. Serve também para confirmar a senha.
pub fn ler_info(origem: &Path, senha: &str) -> Result<InfoCopia, String> {
    abrir_e_verificar(origem, &Cifra::Senha(senha))
}

/// Regista que acabou de ser feita uma cópia.
pub fn registar_copia(conn: &Connection) -> Result<(), String> {
    conn.execute(
        "INSERT INTO configuracao (chave, valor) VALUES (?1, datetime('now'))
         ON CONFLICT(chave) DO UPDATE SET valor = excluded.valor",
        params![CHAVE_ULTIMA_COPIA],
    )
    .map_err(es)?;
    Ok(())
}

#[derive(Serialize)]
pub struct EstadoCopia {
    pub ultima: Option<String>,
    pub dias: Option<i64>,
}

pub fn estado(conn: &Connection) -> Result<EstadoCopia, String> {
    let l: Option<(String, i64)> = conn
        .query_row(
            "SELECT valor, CAST(julianday('now') - julianday(valor) AS INTEGER) FROM configuracao WHERE chave = ?1",
            params![CHAVE_ULTIMA_COPIA],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(es)?;
    Ok(match l {
        Some((u, d)) => EstadoCopia { ultima: Some(u), dias: Some(d) },
        None => EstadoCopia { ultima: None, dias: None },
    })
}

// ---------------------------------------------------------------- restauro

/// Valida a cópia e prepara, em `temp`, uma versão cifrada com a chave deste computador.
/// Não toca na base de dados em uso.
pub fn preparar_restauro(origem: &Path, senha: &str, temp: &Path, chave_hex: &str) -> Result<InfoCopia, String> {
    copiar_recifrando(origem, &Cifra::Senha(senha), temp, &Cifra::Chave(chave_hex))
}

/// Põe de lado a base de dados actual (e os ficheiros auxiliares) e coloca `novo` no seu lugar.
/// Devolve onde ficou a base anterior. Se falhar, desfaz tudo.
/// A ligação à base actual tem de estar fechada.
pub fn substituir_base(db_ficheiro: &Path, novo: &Path, marca: u64) -> Result<Option<PathBuf>, String> {
    let sufixo = format!(".antes-do-restauro-{marca}");
    let mut movidos: Vec<(PathBuf, PathBuf)> = Vec::new();
    let mut principal: Option<PathBuf> = None;
    let desfazer = |m: &Vec<(PathBuf, PathBuf)>| {
        for (de, para) in m.iter().rev() {
            let _ = fs::rename(para, de);
        }
    };
    for aux in ["", "-journal", "-wal", "-shm"] {
        let de = com_sufixo(db_ficheiro, aux);
        if de.exists() {
            let para = com_sufixo(&de, &sufixo);
            if let Err(e) = fs::rename(&de, &para) {
                desfazer(&movidos);
                return Err(format!("Não foi possível pôr de lado a base de dados actual: {e}"));
            }
            if aux.is_empty() {
                principal = Some(para.clone());
            }
            movidos.push((de, para));
        }
    }
    if let Err(e) = fs::rename(novo, db_ficheiro) {
        desfazer(&movidos);
        return Err(format!("Não foi possível colocar a cópia no lugar da base de dados: {e}"));
    }
    Ok(principal)
}

// ---------------------------------------------------------------- cópia automática local

/// Uma vez por dia, antes de abrir a base (e de lhe aplicar migrações), guarda uma cópia do
/// ficheiro na pasta `pasta` e mantém só as `manter` mais recentes. Estas cópias usam a chave
/// deste computador: protegem de um erro do programa ou de uma actualização falhada, não de
/// perder o computador. Para isso serve a cópia de segurança com senha.
pub fn copia_automatica(db_ficheiro: &Path, pasta: &Path, hoje: &str, manter: usize) -> Result<(), String> {
    if !db_ficheiro.is_file() {
        return Ok(());
    }
    fs::create_dir_all(pasta).map_err(es)?;
    let alvo = pasta.join(format!("fiskora-{hoje}.db"));
    if !alvo.exists() {
        let tmp = com_sufixo(&alvo, ".parcial");
        fs::copy(db_ficheiro, &tmp).map_err(es)?;
        fs::rename(&tmp, &alvo).map_err(es)?;
    }
    let mut nomes: Vec<String> = fs::read_dir(pasta)
        .map_err(es)?
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with("fiskora-") && n.ends_with(".db"))
        .collect();
    nomes.sort();
    nomes.reverse();
    for velho in nomes.into_iter().skip(manter) {
        let _ = fs::remove_file(pasta.join(velho));
    }
    Ok(())
}

pub fn mesmo(a: &Path, b: &Path) -> bool {
    mesmo_ficheiro(a, b)
}

#[cfg(test)]
mod testes {
    use super::*;

    const CHAVE_A: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
    const CHAVE_B: &str = "ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100";
    const SENHA: &str = "senha-da-copia-123";

    fn pasta(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("fiskora-copias-{}-{}", std::process::id(), nome));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    /// Base de dados real (todas as migrações), cifrada com a chave A, com dados de teste.
    fn base_de_teste(dir: &Path) -> (PathBuf, Connection) {
        let caminho = dir.join("fiskora.db");
        let mut c = Connection::open(&caminho).unwrap();
        db::aplicar_chave(&c, CHAVE_A).unwrap();
        db::migrar(&mut c).unwrap();
        c.execute(
            "INSERT INTO empresa (id, nome, nif, morada) VALUES (1, 'Empresa Segredo Lda', '5417000000', 'Rua X')",
            [],
        )
        .unwrap();
        c.execute("INSERT INTO estabelecimento (nome, morada) VALUES ('Sede', 'Rua X')", []).unwrap();
        c.execute(
            "INSERT INTO utilizador (nome, utilizador, senha_hash, papel) VALUES ('Admin', 'admin', 'hash', 'admin')",
            [],
        )
        .unwrap();
        (caminho, c)
    }

    #[test]
    fn copia_so_abre_com_a_senha_e_nao_expoe_texto() {
        let dir = pasta("senha");
        let (db, c) = base_de_teste(&dir);
        let destino = dir.join("copia.fiskora-copia");
        let info = criar(&db, &c, CHAVE_A, &destino, SENHA).unwrap();
        assert_eq!(info.versao_esquema, MIGRACOES.len() as i64);
        assert_eq!(info.empresa.as_deref(), Some("Empresa Segredo Lda"));
        assert_eq!(info.nif.as_deref(), Some("5417000000"));
        assert!(!com_sufixo(&destino, ".parcial").exists(), "ficheiro provisório ficou para trás");

        // senha certa abre
        assert!(ler_info(&destino, SENHA).is_ok());
        // senha errada não abre
        assert!(ler_info(&destino, "outra-senha-errada").is_err());
        // a chave do computador não abre a cópia
        let c2 = Connection::open(&destino).unwrap();
        db::aplicar_chave(&c2, CHAVE_A).unwrap();
        assert!(c2.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0)).is_err());
        // o conteúdo não está legível no ficheiro
        let bytes = fs::read(&destino).unwrap();
        assert!(!bytes.windows(7).any(|w| w == b"Segredo"));
        // a base original continua a abrir com a chave original
        assert_eq!(c.query_row("SELECT count(*) FROM empresa", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn senha_curta_e_recusada_e_nada_e_criado() {
        let dir = pasta("curta");
        let (db, c) = base_de_teste(&dir);
        let destino = dir.join("copia.fiskora-copia");
        assert!(criar(&db, &c, CHAVE_A, &destino, "curta").is_err());
        assert!(!destino.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn nao_grava_a_copia_por_cima_da_base_em_uso() {
        let dir = pasta("mesma");
        let (db, c) = base_de_teste(&dir);
        assert!(criar(&db, &c, CHAVE_A, &db, SENHA).is_err());
        assert_eq!(c.query_row("SELECT count(*) FROM empresa", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ficheiros_que_nao_sao_copias_sao_recusados() {
        let dir = pasta("lixo");
        let lixo = dir.join("lixo.fiskora-copia");
        fs::write(&lixo, vec![7u8; 5000]).unwrap();
        assert!(ler_info(&lixo, SENHA).is_err());
        // base SQLite normal, sem cifra e sem as tabelas do DH s.fact
        let simples = dir.join("simples.fiskora-copia");
        Connection::open(&simples).unwrap().execute_batch("CREATE TABLE t (x INTEGER);").unwrap();
        assert!(ler_info(&simples, SENHA).is_err());
        // cifrada com a senha, mas sem ser do DH s.fact
        let alheia = dir.join("alheia.fiskora-copia");
        {
            let c = Connection::open(&alheia).unwrap();
            c.pragma_update(None, "key", SENHA).unwrap();
            c.execute_batch("CREATE TABLE t (x INTEGER);").unwrap();
        }
        assert!(ler_info(&alheia, SENHA).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn restauro_volta_a_cifrar_com_a_chave_do_computador() {
        let dir = pasta("restauro");
        let (db, c) = base_de_teste(&dir);
        let copia = dir.join("copia.fiskora-copia");
        criar(&db, &c, CHAVE_A, &copia, SENHA).unwrap();
        drop(c);

        // outro computador: chave diferente
        let temp = dir.join("fiskora.db.restauro");
        assert!(preparar_restauro(&copia, "senha-errada-123", &temp, CHAVE_B).is_err());
        assert!(!temp.exists());
        let info = preparar_restauro(&copia, SENHA, &temp, CHAVE_B).unwrap();
        assert_eq!(info.empresa.as_deref(), Some("Empresa Segredo Lda"));

        let nova = dir.join("nova.db");
        fs::rename(&temp, &nova).unwrap();
        let mut c2 = Connection::open(&nova).unwrap();
        db::aplicar_chave(&c2, CHAVE_B).unwrap();
        assert_eq!(c2.query_row("SELECT nome FROM empresa", [], |r| r.get::<_, String>(0)).unwrap(), "Empresa Segredo Lda");
        assert_eq!(c2.query_row("SELECT count(*) FROM utilizador", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
        db::migrar(&mut c2).unwrap(); // já está na versão actual: não faz nada
        // com a chave antiga já não abre
        let c3 = Connection::open(&nova).unwrap();
        db::aplicar_chave(&c3, CHAVE_A).unwrap();
        assert!(c3.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0)).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn copia_antiga_e_actualizada_ao_abrir() {
        // cópia feita por uma versão mais antiga (menos migrações): abre e migra
        let dir = pasta("antiga");
        let caminho = dir.join("antiga.db");
        {
            let c = Connection::open(&caminho).unwrap();
            c.pragma_update(None, "key", SENHA).unwrap();
            for (i, sql) in MIGRACOES.iter().take(MIGRACOES.len() - 1).enumerate() {
                c.execute_batch(sql).unwrap();
                c.pragma_update(None, "user_version", (i + 1) as i64).unwrap();
            }
        }
        let info = ler_info(&caminho, SENHA).unwrap();
        assert_eq!(info.versao_esquema, MIGRACOES.len() as i64 - 1);
        let temp = dir.join("temp.db");
        preparar_restauro(&caminho, SENHA, &temp, CHAVE_B).unwrap();
        let mut c = Connection::open(&temp).unwrap();
        db::aplicar_chave(&c, CHAVE_B).unwrap();
        db::migrar(&mut c).unwrap();
        assert_eq!(c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), MIGRACOES.len() as i64);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn copia_de_versao_mais_recente_e_recusada() {
        let dir = pasta("futura");
        let caminho = dir.join("futura.db");
        {
            let mut c = Connection::open(&caminho).unwrap();
            c.pragma_update(None, "key", SENHA).unwrap();
            db::migrar(&mut c).unwrap();
            c.pragma_update(None, "user_version", MIGRACOES.len() as i64 + 1).unwrap();
        }
        let e = ler_info(&caminho, SENHA).unwrap_err();
        assert!(e.contains("mais recente"), "{e}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn substituir_poe_de_lado_e_nunca_apaga() {
        let dir = pasta("trocar");
        let db = dir.join("fiskora.db");
        fs::write(&db, b"antigo").unwrap();
        fs::write(com_sufixo(&db, "-journal"), b"j").unwrap();
        let novo = dir.join("novo.db");
        fs::write(&novo, b"novo").unwrap();
        let antes = substituir_base(&db, &novo, 42).unwrap().unwrap();
        assert_eq!(fs::read(&db).unwrap(), b"novo");
        assert_eq!(fs::read(&antes).unwrap(), b"antigo");
        assert!(!com_sufixo(&db, "-journal").exists());
        assert!(com_sufixo(&com_sufixo(&db, "-journal"), ".antes-do-restauro-42").exists());
        assert!(!novo.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn substituir_desfaz_se_o_novo_nao_existe() {
        let dir = pasta("desfaz");
        let db = dir.join("fiskora.db");
        fs::write(&db, b"antigo").unwrap();
        let r = substituir_base(&db, &dir.join("nao-existe.db"), 7);
        assert!(r.is_err());
        assert_eq!(fs::read(&db).unwrap(), b"antigo");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn substituir_sem_base_anterior() {
        let dir = pasta("sembase");
        let db = dir.join("fiskora.db");
        let novo = dir.join("novo.db");
        fs::write(&novo, b"novo").unwrap();
        assert_eq!(substituir_base(&db, &novo, 1).unwrap(), None);
        assert_eq!(fs::read(&db).unwrap(), b"novo");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn copia_automatica_uma_por_dia_e_mantem_so_as_mais_recentes() {
        let dir = pasta("auto");
        let db = dir.join("fiskora.db");
        fs::write(&db, b"dados").unwrap();
        let p = dir.join("copias-automaticas");
        for d in ["2026-12-01", "2026-12-02", "2026-12-03", "2026-12-04"] {
            copia_automatica(&db, &p, d, 3).unwrap();
        }
        let mut n: Vec<String> = fs::read_dir(&p).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        n.sort();
        assert_eq!(n, vec!["fiskora-2026-12-02.db", "fiskora-2026-12-03.db", "fiskora-2026-12-04.db"]);
        // no mesmo dia não volta a copiar (não sobrepõe a primeira do dia)
        fs::write(&db, b"outros").unwrap();
        copia_automatica(&db, &p, "2026-12-04", 3).unwrap();
        assert_eq!(fs::read(p.join("fiskora-2026-12-04.db")).unwrap(), b"dados");
        // sem base de dados: não faz nada
        copia_automatica(&dir.join("nao-existe.db"), &dir.join("outra"), "2026-12-05", 3).unwrap();
        assert!(!dir.join("outra").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn estado_da_ultima_copia() {
        let mut c = Connection::open_in_memory().unwrap();
        db::migrar(&mut c).unwrap();
        let e = estado(&c).unwrap();
        assert!(e.ultima.is_none() && e.dias.is_none());
        registar_copia(&c).unwrap();
        registar_copia(&c).unwrap();
        let e = estado(&c).unwrap();
        assert!(e.ultima.is_some());
        assert_eq!(e.dias, Some(0));
        c.execute("UPDATE configuracao SET valor = datetime('now', '-10 days') WHERE chave = 'ultima_copia'", []).unwrap();
        assert_eq!(estado(&c).unwrap().dias, Some(10));
    }
}

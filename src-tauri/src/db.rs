//! Base de dados local cifrada (SQLCipher) e migrações do esquema.
//!
//! A chave de cifra (256 bits, aleatória) é gerada na primeira execução e guardada
//! no cofre de credenciais do Windows, nunca num ficheiro nem no repositório.

use rusqlite::Connection;
use std::path::Path;
use std::sync::Mutex;

const SERVICO_CHAVE: &str = "ao.fiskora.desktop";
const NOME_CHAVE: &str = "chave-base-de-dados";

/// Utilizador com sessão iniciada.
#[derive(Clone, serde::Serialize)]
pub struct Sessao {
    pub id: i64,
    pub nome: String,
    pub utilizador: String,
    pub papel: String,
}

/// Estado partilhado da aplicação.
pub struct Estado {
    pub conn: Option<Connection>,
    pub erro: Option<String>,
    pub cifra: Option<String>,
    pub sessao: Option<Sessao>,
}

pub type Guarda = Mutex<Estado>;

impl Estado {
    pub fn com_bd(conn: Connection, cifra: String) -> Self {
        Estado { conn: Some(conn), erro: None, cifra: Some(cifra), sessao: None }
    }
    pub fn com_erro(erro: String) -> Self {
        Estado { conn: None, erro: Some(erro), cifra: None, sessao: None }
    }
}

// ---------------------------------------------------------------- chave de cifra

pub fn gerar_chave_hex() -> String {
    use argon2::password_hash::rand_core::{OsRng, RngCore};
    let mut b = [0u8; 32];
    OsRng.fill_bytes(&mut b);
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

#[cfg(any(windows, target_os = "macos"))]
fn entrada() -> Result<keyring::Entry, String> {
    keyring::Entry::new(SERVICO_CHAVE, NOME_CHAVE).map_err(|e| e.to_string())
}

#[cfg(any(windows, target_os = "macos"))]
pub fn ler_chave() -> Result<Option<String>, String> {
    match entrada()?.get_password() {
        Ok(p) => Ok(Some(p)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("Cofre de chaves do sistema: {e}")),
    }
}

#[cfg(any(windows, target_os = "macos"))]
pub fn guardar_chave(c: &str) -> Result<(), String> {
    entrada()?
        .set_password(c)
        .map_err(|e| format!("Cofre de chaves do sistema: {e}"))
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn ler_chave() -> Result<Option<String>, String> {
    Err("Este sistema operativo não tem cofre de chaves suportado pelo DH s.fact.".into())
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn guardar_chave(_c: &str) -> Result<(), String> {
    Err("Este sistema operativo não tem cofre de chaves suportado pelo DH s.fact.".into())
}

// ---------------------------------------------------------------- abertura

/// Aplica a chave (64 caracteres hexadecimais) à ligação.
pub fn aplicar_chave(conn: &Connection, chave_hex: &str) -> Result<(), String> {
    if chave_hex.len() != 64 || !chave_hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("Chave de cifra inválida.".into());
    }
    conn.execute_batch(&format!("PRAGMA key = \"x'{}'\";", chave_hex))
        .map_err(|e| e.to_string())
}

/// Abre (ou cria) a base de dados cifrada e aplica as migrações.
/// Devolve a ligação e a versão do SQLCipher.
pub fn abrir(caminho: &Path) -> Result<(Connection, String), String> {
    let existe = caminho.exists();
    let chave = match (ler_chave()?, existe) {
        (Some(c), _) => c,
        (None, false) => {
            let c = gerar_chave_hex();
            guardar_chave(&c)?;
            c
        }
        (None, true) => {
            return Err("A base de dados existe, mas a chave de cifra não foi encontrada neste utilizador do sistema. Nada foi alterado.".into());
        }
    };

    let mut conn = Connection::open(caminho).map_err(|e| e.to_string())?;
    aplicar_chave(&conn, &chave)?;

    // Nunca trabalhar sem cifra: se o SQLCipher não estiver activo, recusar.
    let cifra: String = conn
        .query_row("PRAGMA cipher_version", [], |r| r.get(0))
        .unwrap_or_default();
    if cifra.is_empty() {
        return Err("A cifra da base de dados (SQLCipher) não está activa. O programa recusou-se a continuar.".into());
    }

    // Força a leitura: falha se a chave estiver errada ou o ficheiro danificado.
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0))
        .map_err(|_| "Não foi possível abrir a base de dados (chave incorrecta ou ficheiro danificado).".to_string())?;

    conn.pragma_update(None, "foreign_keys", true).map_err(|e| e.to_string())?;
    conn.pragma_update(None, "secure_delete", true).map_err(|e| e.to_string())?;

    migrar(&mut conn)?;
    Ok((conn, cifra))
}

// ---------------------------------------------------------------- esquema

// Passo 2: empresa, estabelecimentos, séries e utilizadores.
const M1: &str = "
CREATE TABLE empresa (
    id        INTEGER PRIMARY KEY CHECK (id = 1),
    nome      TEXT NOT NULL,
    nif       TEXT NOT NULL,
    morada    TEXT NOT NULL,
    telefone  TEXT,
    email     TEXT,
    criado_em TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE estabelecimento (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    nome      TEXT NOT NULL UNIQUE COLLATE NOCASE,
    morada    TEXT NOT NULL,
    activo    INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0, 1)),
    criado_em TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE serie (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    estabelecimento_id INTEGER NOT NULL REFERENCES estabelecimento(id),
    tipo_documento     TEXT NOT NULL,
    codigo             TEXT NOT NULL,
    ano                INTEGER NOT NULL,
    activa             INTEGER NOT NULL DEFAULT 1 CHECK (activa IN (0, 1)),
    criado_em          TEXT NOT NULL DEFAULT (datetime('now')),
    UNIQUE (estabelecimento_id, tipo_documento, codigo, ano)
);
CREATE TABLE utilizador (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    nome       TEXT NOT NULL,
    utilizador TEXT NOT NULL UNIQUE COLLATE NOCASE,
    senha_hash TEXT NOT NULL,
    papel      TEXT NOT NULL CHECK (papel IN ('admin', 'operador')),
    activo     INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0, 1)),
    criado_em  TEXT NOT NULL DEFAULT (datetime('now'))
);
";

// Passo 3: clientes e artigos (produtos e serviços). Valores em cêntimos (inteiros).
const M2: &str = "
CREATE TABLE cliente (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    nome          TEXT NOT NULL,
    nif           TEXT NOT NULL UNIQUE,
    morada        TEXT,
    cidade        TEXT,
    pais          TEXT NOT NULL DEFAULT 'AO',
    telefone      TEXT,
    email         TEXT,
    activo        INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0, 1)),
    criado_em     TEXT NOT NULL DEFAULT (datetime('now')),
    actualizado_em TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE artigo (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    codigo         TEXT NOT NULL UNIQUE COLLATE NOCASE,
    descricao      TEXT NOT NULL,
    tipo           TEXT NOT NULL CHECK (tipo IN ('servico', 'produto')),
    unidade        TEXT NOT NULL DEFAULT 'un',
    preco_centimos INTEGER NOT NULL CHECK (preco_centimos >= 0),
    taxa_iva_bp    INTEGER NOT NULL CHECK (taxa_iva_bp >= 0 AND taxa_iva_bp <= 10000),
    motivo_isencao TEXT,
    activo         INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0, 1)),
    criado_em      TEXT NOT NULL DEFAULT (datetime('now')),
    actualizado_em TEXT NOT NULL DEFAULT (datetime('now'))
);
";

// Passo 5: chave de assinatura do contribuinte (emitida pela AGT). Só uma activa de cada vez;
// ao substituir, a chave antiga é apagada (o PEM fica a NULL) e só se guarda o registo.
const M3: &str = "
CREATE TABLE chave_contribuinte (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    pem               TEXT,
    bits              INTEGER NOT NULL,
    impressao_digital TEXT NOT NULL,
    activa            INTEGER NOT NULL DEFAULT 1 CHECK (activa IN (0, 1)),
    importada_em      TEXT NOT NULL DEFAULT (datetime('now')),
    importada_por     INTEGER REFERENCES utilizador(id),
    substituida_em    TEXT,
    CHECK (activa = 0 OR pem IS NOT NULL)
);
CREATE UNIQUE INDEX ux_chave_activa ON chave_contribuinte (activa) WHERE activa = 1;
";

// Passo 4: códigos fiscais nos artigos, documentos e linhas. Tudo o que muda a um documento
// emitido é proibido por gatilhos: um documento emitido só se corrige com outro documento.
const M4: &str = "
ALTER TABLE artigo ADD COLUMN codigo_iva TEXT NOT NULL DEFAULT 'NOR';
ALTER TABLE artigo ADD COLUMN codigo_isencao TEXT;
ALTER TABLE artigo ADD COLUMN tipo_operacao TEXT NOT NULL DEFAULT 'SG';
UPDATE artigo SET codigo_iva = 'ISE' WHERE taxa_iva_bp = 0;
UPDATE artigo SET tipo_operacao = 'TB' WHERE tipo = 'produto';

CREATE TABLE documento (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    serie_id           INTEGER NOT NULL REFERENCES serie(id),
    estabelecimento_id INTEGER NOT NULL REFERENCES estabelecimento(id),
    tipo               TEXT NOT NULL CHECK (tipo IN ('FT', 'FR', 'FA', 'NC')),
    numero             INTEGER NOT NULL CHECK (numero >= 1),
    documento_no       TEXT NOT NULL UNIQUE,
    data_documento     TEXT NOT NULL,
    data_registo       TEXT NOT NULL,
    cliente_id         INTEGER REFERENCES cliente(id),
    cliente_nome       TEXT NOT NULL,
    cliente_nif        TEXT NOT NULL,
    cliente_pais       TEXT NOT NULL,
    empresa_nome       TEXT NOT NULL,
    empresa_nif        TEXT NOT NULL,
    total_sem_iva_cent INTEGER NOT NULL,
    total_iva_cent     INTEGER NOT NULL,
    total_cent         INTEGER NOT NULL,
    referencia_id      INTEGER REFERENCES documento(id),
    motivo             TEXT,
    jws                TEXT NOT NULL,
    criado_por         INTEGER REFERENCES utilizador(id),
    UNIQUE (serie_id, numero),
    CHECK (total_cent = total_sem_iva_cent + total_iva_cent),
    CHECK ((tipo = 'NC') = (referencia_id IS NOT NULL))
);
CREATE TABLE documento_linha (
    id                   INTEGER PRIMARY KEY AUTOINCREMENT,
    documento_id         INTEGER NOT NULL REFERENCES documento(id),
    numero_linha         INTEGER NOT NULL CHECK (numero_linha >= 1),
    artigo_id            INTEGER REFERENCES artigo(id),
    codigo               TEXT NOT NULL,
    descricao            TEXT NOT NULL,
    unidade              TEXT NOT NULL,
    tipo_operacao        TEXT NOT NULL,
    quantidade_milesimos INTEGER NOT NULL CHECK (quantidade_milesimos > 0),
    preco_unit_cent      INTEGER NOT NULL CHECK (preco_unit_cent >= 0),
    valor_linha_cent     INTEGER NOT NULL CHECK (valor_linha_cent >= 0),
    taxa_iva_bp          INTEGER NOT NULL CHECK (taxa_iva_bp >= 0),
    iva_linha_cent       INTEGER NOT NULL CHECK (iva_linha_cent >= 0),
    codigo_iva           TEXT NOT NULL,
    codigo_isencao       TEXT,
    motivo_isencao       TEXT,
    UNIQUE (documento_id, numero_linha)
);
CREATE TRIGGER documento_imutavel_upd BEFORE UPDATE ON documento
BEGIN SELECT RAISE(ABORT, 'Um documento emitido não pode ser alterado.'); END;
CREATE TRIGGER documento_imutavel_del BEFORE DELETE ON documento
BEGIN SELECT RAISE(ABORT, 'Um documento emitido não pode ser apagado.'); END;
CREATE TRIGGER documento_linha_imutavel_upd BEFORE UPDATE ON documento_linha
BEGIN SELECT RAISE(ABORT, 'Um documento emitido não pode ser alterado.'); END;
CREATE TRIGGER documento_linha_imutavel_del BEFORE DELETE ON documento_linha
BEGIN SELECT RAISE(ABORT, 'Um documento emitido não pode ser apagado.'); END;
";

// Passo 6: recibos (RG) que regularizam facturas. Imutáveis, tal como os documentos.
const M5: &str = "
CREATE TABLE recibo (
    id                   INTEGER PRIMARY KEY AUTOINCREMENT,
    serie_id             INTEGER NOT NULL REFERENCES serie(id),
    estabelecimento_id   INTEGER NOT NULL REFERENCES estabelecimento(id),
    numero               INTEGER NOT NULL CHECK (numero >= 1),
    documento_no         TEXT NOT NULL UNIQUE,
    data_documento       TEXT NOT NULL,
    data_registo         TEXT NOT NULL,
    cliente_id           INTEGER REFERENCES cliente(id),
    cliente_nome         TEXT NOT NULL,
    cliente_nif          TEXT NOT NULL,
    cliente_pais         TEXT NOT NULL,
    empresa_nome         TEXT NOT NULL,
    empresa_nif          TEXT NOT NULL,
    total_cent           INTEGER NOT NULL CHECK (total_cent > 0),
    forma_pagamento      TEXT NOT NULL,
    referencia_pagamento TEXT,
    jws                  TEXT NOT NULL,
    criado_por           INTEGER REFERENCES utilizador(id),
    UNIQUE (serie_id, numero)
);
CREATE TABLE recibo_item (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    recibo_id    INTEGER NOT NULL REFERENCES recibo(id),
    documento_id INTEGER NOT NULL REFERENCES documento(id),
    documento_no TEXT NOT NULL,
    valor_cent   INTEGER NOT NULL CHECK (valor_cent > 0),
    UNIQUE (recibo_id, documento_id)
);
CREATE TRIGGER recibo_imutavel_upd BEFORE UPDATE ON recibo
BEGIN SELECT RAISE(ABORT, 'Um recibo emitido não pode ser alterado.'); END;
CREATE TRIGGER recibo_imutavel_del BEFORE DELETE ON recibo
BEGIN SELECT RAISE(ABORT, 'Um recibo emitido não pode ser apagado.'); END;
CREATE TRIGGER recibo_item_imutavel_upd BEFORE UPDATE ON recibo_item
BEGIN SELECT RAISE(ABORT, 'Um recibo emitido não pode ser alterado.'); END;
CREATE TRIGGER recibo_item_imutavel_del BEFORE DELETE ON recibo_item
BEGIN SELECT RAISE(ABORT, 'Um recibo emitido não pode ser apagado.'); END;
";

// Passo 7: contratos e facturação recorrente. Cada factura de contrato fica ligada ao contrato e ao
// período que factura; o índice único impede facturar duas vezes o mesmo período.
const M6: &str = "
CREATE TABLE contrato (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    descricao          TEXT NOT NULL,
    cliente_id         INTEGER NOT NULL REFERENCES cliente(id),
    estabelecimento_id INTEGER NOT NULL REFERENCES estabelecimento(id),
    meses              INTEGER NOT NULL CHECK (meses IN (1, 2, 3, 6, 12)),
    data_inicio        TEXT NOT NULL,
    data_fim           TEXT,
    facturar_desde     TEXT NOT NULL,
    estado             TEXT NOT NULL DEFAULT 'activo' CHECK (estado IN ('activo', 'suspenso', 'terminado')),
    observacoes        TEXT,
    criado_em          TEXT NOT NULL DEFAULT (datetime('now')),
    actualizado_em     TEXT NOT NULL DEFAULT (datetime('now'))
);
CREATE TABLE contrato_linha (
    id                   INTEGER PRIMARY KEY AUTOINCREMENT,
    contrato_id          INTEGER NOT NULL REFERENCES contrato(id),
    artigo_id            INTEGER NOT NULL REFERENCES artigo(id),
    quantidade_milesimos INTEGER NOT NULL CHECK (quantidade_milesimos > 0),
    UNIQUE (contrato_id, artigo_id)
);
ALTER TABLE documento ADD COLUMN contrato_id INTEGER REFERENCES contrato(id);
ALTER TABLE documento ADD COLUMN contrato_periodo TEXT;
CREATE UNIQUE INDEX ux_documento_contrato_periodo ON documento (contrato_id, contrato_periodo)
    WHERE contrato_id IS NOT NULL;
";

// Passo 8: moradas copiadas para os documentos (o que se imprime tem de ser o que foi emitido) e
// configuração do programa (número de certificação atribuído pela AGT).
const M7: &str = "
ALTER TABLE documento ADD COLUMN cliente_morada TEXT;
ALTER TABLE documento ADD COLUMN empresa_morada TEXT;
ALTER TABLE recibo ADD COLUMN cliente_morada TEXT;
ALTER TABLE recibo ADD COLUMN empresa_morada TEXT;
CREATE TABLE configuracao (
    chave TEXT PRIMARY KEY,
    valor TEXT NOT NULL
);
";

// Passo 9: fila de envio à AGT. Uma linha por documento e por recibo, criada por gatilhos na emissão
// (o código de emissão não muda). Os documentos são imutáveis, por isso o estado do envio vive aqui.
// estado: pendente (por enviar ou a repetir), enviado (aceite para processamento), validado, rejeitado.
const M8: &str = "
CREATE TABLE envio (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    tipo TEXT NOT NULL CHECK (tipo IN ('documento', 'recibo')),
    documento_id INTEGER UNIQUE REFERENCES documento(id),
    recibo_id INTEGER UNIQUE REFERENCES recibo(id),
    documento_no TEXT NOT NULL,
    estado TEXT NOT NULL DEFAULT 'pendente' CHECK (estado IN ('pendente', 'enviado', 'validado', 'rejeitado')),
    tentativas INTEGER NOT NULL DEFAULT 0,
    submissao TEXT,
    mensagem TEXT,
    criado_em TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    actualizado_em TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
    CHECK ((tipo = 'documento' AND documento_id IS NOT NULL AND recibo_id IS NULL)
        OR (tipo = 'recibo' AND recibo_id IS NOT NULL AND documento_id IS NULL))
);
CREATE INDEX envio_estado ON envio (estado, id);
INSERT INTO envio (tipo, documento_id, documento_no) SELECT 'documento', id, documento_no FROM documento ORDER BY id;
INSERT INTO envio (tipo, recibo_id, documento_no) SELECT 'recibo', id, documento_no FROM recibo ORDER BY id;
CREATE TRIGGER envio_novo_documento AFTER INSERT ON documento
BEGIN
    INSERT INTO envio (tipo, documento_id, documento_no) VALUES ('documento', NEW.id, NEW.documento_no);
END;
CREATE TRIGGER envio_novo_recibo AFTER INSERT ON recibo
BEGIN
    INSERT INTO envio (tipo, recibo_id, documento_no) VALUES ('recibo', NEW.id, NEW.documento_no);
END;
";

// Passo 4 da fase DH s.fact: fornecedores.
const M9: &str = "
CREATE TABLE fornecedor (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    nome     TEXT NOT NULL,
    nif      TEXT NOT NULL UNIQUE COLLATE NOCASE,
    morada   TEXT NOT NULL DEFAULT '',
    telefone TEXT NOT NULL DEFAULT '',
    activo   INTEGER NOT NULL DEFAULT 1 CHECK (activo IN (0, 1))
);
";

// Passo 4 da fase DH s.fact: preço de custo do artigo (0 = por indicar).
const M10: &str = "
ALTER TABLE artigo ADD COLUMN custo_centimos INTEGER NOT NULL DEFAULT 0 CHECK (custo_centimos >= 0);
";

// Passo 4 da fase DH s.fact: stock e stock mínimo (milésimos; mínimo 0 = sem alerta).
const M11: &str = "
ALTER TABLE artigo ADD COLUMN stock_milesimos INTEGER NOT NULL DEFAULT 0 CHECK (stock_milesimos >= 0);
ALTER TABLE artigo ADD COLUMN stock_minimo_milesimos INTEGER NOT NULL DEFAULT 0 CHECK (stock_minimo_milesimos >= 0);
";

// Passo 4 da fase DH s.fact: as vendas (FT, FR) baixam o stock e a nota de crédito repõe.
// O stock pode ficar negativo, para nunca impedir uma venda.
const M12: &str = "
ALTER TABLE artigo RENAME COLUMN stock_milesimos TO stock_antigo;
ALTER TABLE artigo ADD COLUMN stock_milesimos INTEGER NOT NULL DEFAULT 0;
UPDATE artigo SET stock_milesimos = stock_antigo;
ALTER TABLE artigo DROP COLUMN stock_antigo;

-- Documentos anteriores a esta versão não baixaram stock: anulá-los não repõe nada.
CREATE TABLE stock_inicio (documento_id INTEGER NOT NULL);
INSERT INTO stock_inicio SELECT IFNULL(MAX(id), 0) FROM documento;

CREATE TRIGGER stock_venda AFTER INSERT ON documento_linha
WHEN (SELECT tipo FROM documento WHERE id = NEW.documento_id) IN ('FT', 'FR')
BEGIN
    UPDATE artigo SET stock_milesimos = stock_milesimos - NEW.quantidade_milesimos
    WHERE id = NEW.artigo_id AND tipo = 'produto';
END;

CREATE TRIGGER stock_anulacao AFTER INSERT ON documento_linha
WHEN EXISTS (SELECT 1 FROM documento n JOIN documento o ON o.id = n.referencia_id
             WHERE n.id = NEW.documento_id AND n.tipo = 'NC' AND o.tipo IN ('FT', 'FR')
               AND o.id > (SELECT documento_id FROM stock_inicio))
BEGIN
    UPDATE artigo SET stock_milesimos = stock_milesimos + NEW.quantidade_milesimos
    WHERE id = NEW.artigo_id AND tipo = 'produto';
END;
";

// Passo 4 da fase DH s.fact: compras (um produto por registo). Somam ao stock e actualizam o custo.
const M13: &str = "
CREATE TABLE compra (
    id                   INTEGER PRIMARY KEY AUTOINCREMENT,
    data                 TEXT NOT NULL DEFAULT (date('now', 'localtime')),
    fornecedor_id        INTEGER NOT NULL REFERENCES fornecedor(id),
    artigo_id            INTEGER NOT NULL REFERENCES artigo(id),
    factura              TEXT NOT NULL DEFAULT '',
    quantidade_milesimos INTEGER NOT NULL CHECK (quantidade_milesimos > 0),
    custo_unit_cent      INTEGER NOT NULL CHECK (custo_unit_cent >= 0)
);
CREATE TRIGGER compra_entrada AFTER INSERT ON compra
BEGIN
    UPDATE artigo SET stock_milesimos = stock_milesimos + NEW.quantidade_milesimos,
                      custo_centimos = NEW.custo_unit_cent
    WHERE id = NEW.artigo_id;
END;
";

// Passo 5 da fase DH s.fact: entradas e saídas de caixa.
const M14: &str = "
CREATE TABLE movimento_caixa (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    momento       TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
    utilizador_id INTEGER NOT NULL REFERENCES utilizador(id),
    descricao     TEXT NOT NULL,
    valor_cent    INTEGER NOT NULL CHECK (valor_cent <> 0)
);
";

// Passo 5 da fase DH s.fact: forma de pagamento da factura-recibo (para o caixa; não altera o documento).
const M15: &str = "
CREATE TABLE venda_forma (
    documento_id INTEGER PRIMARY KEY REFERENCES documento(id),
    forma        TEXT NOT NULL
);
";

// Passo 5 da fase DH s.fact: fecho de caixa (um registo por contagem).
const M16: &str = "
CREATE TABLE fecho_caixa (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    momento       TEXT NOT NULL DEFAULT (datetime('now', 'localtime')),
    utilizador_id INTEGER NOT NULL REFERENCES utilizador(id),
    esperado_cent INTEGER NOT NULL,
    contado_cent  INTEGER NOT NULL CHECK (contado_cent >= 0)
);
";

// Passo 5 da fase DH s.fact: contas a pagar.
const M17: &str = "
CREATE TABLE conta_pagar (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    fornecedor_id INTEGER NOT NULL REFERENCES fornecedor(id),
    descricao     TEXT NOT NULL,
    valor_cent    INTEGER NOT NULL CHECK (valor_cent > 0),
    vence         TEXT NOT NULL,
    pago_em       TEXT
);
";

// Passo 7 da fase DH s.fact: custo de cada linha vendida, fixado no momento da venda.
const M18: &str = "
CREATE TABLE linha_custo (
    linha_id        INTEGER PRIMARY KEY REFERENCES documento_linha(id),
    custo_unit_cent INTEGER NOT NULL
);
CREATE TRIGGER custo_venda AFTER INSERT ON documento_linha
WHEN (SELECT tipo FROM documento WHERE id = NEW.documento_id) IN ('FT', 'FR')
BEGIN
    INSERT INTO linha_custo
    SELECT NEW.id, custo_centimos FROM artigo WHERE id = NEW.artigo_id AND custo_centimos > 0;
END;
CREATE TRIGGER custo_anulacao AFTER INSERT ON documento_linha
WHEN (SELECT tipo FROM documento WHERE id = NEW.documento_id) = 'NC'
BEGIN
    INSERT INTO linha_custo
    SELECT NEW.id, c.custo_unit_cent
    FROM documento n
    JOIN documento_linha o ON o.documento_id = n.referencia_id AND o.numero_linha = NEW.numero_linha
    JOIN linha_custo c ON c.linha_id = o.id
    WHERE n.id = NEW.documento_id;
END;
";

// Passo 4: anular uma compra retira a quantidade do stock (o custo não volta atrás).
const M19: &str = "
CREATE TRIGGER compra_anulada AFTER DELETE ON compra
BEGIN
    UPDATE artigo SET stock_milesimos = stock_milesimos - OLD.quantidade_milesimos WHERE id = OLD.artigo_id;
END;
";

// Nota de crédito parcial: cada linha da NC guarda a linha de origem.
const M20: &str = "
ALTER TABLE documento_linha ADD COLUMN linha_origem INTEGER;
CREATE VIEW doc_credito AS SELECT o.id AS documento_id,
    (SELECT SUM(n.total_cent) FROM documento n WHERE n.referencia_id = o.id) AS creditado_cent,
    (SELECT SUM(l.quantidade_milesimos) FROM documento_linha l JOIN documento n ON n.id = l.documento_id WHERE n.referencia_id = o.id)
        >= (SELECT SUM(l2.quantidade_milesimos) FROM documento_linha l2 WHERE l2.documento_id = o.id) AS anulado,
    (SELECT n.documento_no FROM documento n WHERE n.referencia_id = o.id ORDER BY n.id DESC LIMIT 1) AS ultima_nc
    FROM documento o WHERE EXISTS (SELECT 1 FROM documento n WHERE n.referencia_id = o.id);
DROP TRIGGER custo_anulacao;
CREATE TRIGGER custo_anulacao AFTER INSERT ON documento_linha
WHEN (SELECT tipo FROM documento WHERE id = NEW.documento_id) = 'NC'
BEGIN
    INSERT INTO linha_custo
    SELECT NEW.id, c.custo_unit_cent
    FROM documento n
    JOIN documento_linha o ON o.documento_id = n.referencia_id AND o.numero_linha = COALESCE(NEW.linha_origem, NEW.numero_linha)
    JOIN linha_custo c ON c.linha_id = o.id
    WHERE n.id = NEW.documento_id;
END;
";

// Aparelhos emparelhados com este PC.
const M21: &str = "
CREATE TABLE dispositivo (
    id INTEGER PRIMARY KEY,
    nome TEXT NOT NULL,
    token_resumo TEXT NOT NULL UNIQUE,
    criado_em TEXT NOT NULL,
    bloqueado INTEGER NOT NULL DEFAULT 0
);
";

// Datas de validade por artigo (um artigo pode ter várias).
const M22: &str = "
CREATE TABLE validade (
    id INTEGER PRIMARY KEY,
    artigo_id INTEGER NOT NULL REFERENCES artigo(id) ON DELETE CASCADE,
    data TEXT NOT NULL
);
";

// Desconto por linha: preço antes do desconto e valor total descontado.
const M23: &str = "
ALTER TABLE documento_linha ADD COLUMN preco_base_cent INTEGER;
ALTER TABLE documento_linha ADD COLUMN desconto_cent INTEGER NOT NULL DEFAULT 0;
";

// Estorno de recibos: o recibo nunca é alterado nem apagado; regista-se o estorno à parte.
const M24: &str = "
CREATE TABLE estorno (
    recibo_id INTEGER PRIMARY KEY REFERENCES recibo(id),
    motivo TEXT NOT NULL,
    registado_em TEXT NOT NULL,
    criado_por INTEGER
);
CREATE TRIGGER estorno_imutavel_upd BEFORE UPDATE ON estorno
BEGIN SELECT RAISE(ABORT, 'Um estorno não pode ser alterado.'); END;
CREATE TRIGGER estorno_imutavel_del BEFORE DELETE ON estorno
BEGIN SELECT RAISE(ABORT, 'Um estorno não pode ser apagado.'); END;
CREATE VIEW recibo_item_activo AS
    SELECT * FROM recibo_item WHERE recibo_id NOT IN (SELECT recibo_id FROM estorno);
";

// Armazéns além da Loja.
const M25: &str = "
CREATE TABLE armazem (id INTEGER PRIMARY KEY, nome TEXT NOT NULL UNIQUE COLLATE NOCASE);
CREATE TABLE stock_armazem (
    armazem_id INTEGER NOT NULL REFERENCES armazem(id),
    artigo_id INTEGER NOT NULL REFERENCES artigo(id) ON DELETE CASCADE,
    quantidade_milesimos INTEGER NOT NULL,
    PRIMARY KEY (armazem_id, artigo_id)
);
CREATE TABLE transferencia (
    id INTEGER PRIMARY KEY,
    momento TEXT NOT NULL,
    artigo_id INTEGER NOT NULL,
    de_id INTEGER NOT NULL,
    para_id INTEGER NOT NULL,
    quantidade_milesimos INTEGER NOT NULL,
    criado_por INTEGER
);
";

// Documentos e recibos emitidos em contingência.
const M26: &str = "
CREATE TABLE contingencia (tipo TEXT NOT NULL, origem_id INTEGER NOT NULL, PRIMARY KEY (tipo, origem_id));
CREATE TRIGGER contingencia_documento AFTER INSERT ON documento
WHEN EXISTS (SELECT 1 FROM configuracao WHERE chave = 'contingencia' AND valor = '1')
BEGIN INSERT INTO contingencia VALUES ('documento', NEW.id); END;
CREATE TRIGGER contingencia_recibo AFTER INSERT ON recibo
WHEN EXISTS (SELECT 1 FROM configuracao WHERE chave = 'contingencia' AND valor = '1')
BEGIN INSERT INTO contingencia VALUES ('recibo', NEW.id); END;
";

// Primeira impressão («original») e reimpressões («2.ª via»). O que já existia conta como impresso.
const M27: &str = "
CREATE TABLE impressao_feita (tipo TEXT NOT NULL, origem_id INTEGER NOT NULL, PRIMARY KEY (tipo, origem_id));
INSERT INTO impressao_feita SELECT 'documento', id FROM documento;
INSERT INTO impressao_feita SELECT 'recibo', id FROM recibo;
";

// Documento novo que corrige um rejeitado pela AGT (documentStatus C). Ainda sem ecrã que o preencha.
const M28: &str = "
CREATE TABLE correccao (documento_id INTEGER PRIMARY KEY REFERENCES documento(id), rejeitado_no TEXT NOT NULL UNIQUE);
";

// Cada série fica presa ao computador que a usa, para não repetir números.
const M29: &str = "
CREATE TABLE serie_pc (serie_id INTEGER PRIMARY KEY REFERENCES serie(id), computador TEXT NOT NULL);
";

// Registo de quem fez as operações sensíveis. Só se acrescenta.
const M30: &str = r#"
CREATE TABLE auditoria (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    momento TEXT NOT NULL DEFAULT (datetime('now', '+1 hour')),
    utilizador TEXT NOT NULL,
    accao TEXT NOT NULL,
    detalhe TEXT NOT NULL
);
CREATE TRIGGER auditoria_imutavel_upd BEFORE UPDATE ON auditoria BEGIN SELECT RAISE(ABORT, 'O registo não se altera.'); END;
CREATE TRIGGER auditoria_imutavel_del BEFORE DELETE ON auditoria BEGIN SELECT RAISE(ABORT, 'O registo não se apaga.'); END;
CREATE TRIGGER aud_nc AFTER INSERT ON documento WHEN NEW.tipo = 'NC'
BEGIN INSERT INTO auditoria (utilizador, accao, detalhe) VALUES (COALESCE((SELECT valor FROM configuracao WHERE chave = 'sessao_utilizador'), ''), 'Nota de crédito', NEW.documento_no); END;
CREATE TRIGGER aud_estorno AFTER INSERT ON estorno
BEGIN INSERT INTO auditoria (utilizador, accao, detalhe) VALUES (COALESCE((SELECT valor FROM configuracao WHERE chave = 'sessao_utilizador'), ''), 'Recibo estornado', COALESCE((SELECT documento_no FROM recibo WHERE id = NEW.recibo_id), '') || ' · ' || NEW.motivo); END;
CREATE TRIGGER aud_preco AFTER UPDATE OF preco_centimos ON artigo WHEN OLD.preco_centimos <> NEW.preco_centimos
BEGIN INSERT INTO auditoria (utilizador, accao, detalhe) VALUES (COALESCE((SELECT valor FROM configuracao WHERE chave = 'sessao_utilizador'), ''), 'Preço alterado', NEW.codigo || ': ' || printf('%.2f', OLD.preco_centimos / 100.0) || ' -> ' || printf('%.2f', NEW.preco_centimos / 100.0)); END;
CREATE TRIGGER aud_artigo_del AFTER DELETE ON artigo
BEGIN INSERT INTO auditoria (utilizador, accao, detalhe) VALUES (COALESCE((SELECT valor FROM configuracao WHERE chave = 'sessao_utilizador'), ''), 'Artigo apagado', OLD.codigo || ' · ' || OLD.descricao); END;
CREATE TRIGGER aud_compra_del AFTER DELETE ON compra
BEGIN INSERT INTO auditoria (utilizador, accao, detalhe) VALUES (COALESCE((SELECT valor FROM configuracao WHERE chave = 'sessao_utilizador'), ''), 'Compra anulada', 'Compra n.º ' || OLD.id || ' de ' || OLD.data); END;
CREATE TRIGGER aud_user_ins AFTER INSERT ON utilizador
BEGIN INSERT INTO auditoria (utilizador, accao, detalhe) VALUES (COALESCE((SELECT valor FROM configuracao WHERE chave = 'sessao_utilizador'), ''), 'Utilizador criado', NEW.utilizador || ' (' || NEW.papel || ')'); END;
CREATE TRIGGER aud_user_senha AFTER UPDATE OF senha_hash ON utilizador
BEGIN INSERT INTO auditoria (utilizador, accao, detalhe) VALUES (COALESCE((SELECT valor FROM configuracao WHERE chave = 'sessao_utilizador'), ''), 'Senha mudada', NEW.utilizador); END;
CREATE TRIGGER aud_user_estado AFTER UPDATE OF activo, papel ON utilizador WHEN OLD.activo <> NEW.activo OR OLD.papel <> NEW.papel
BEGIN INSERT INTO auditoria (utilizador, accao, detalhe) VALUES (COALESCE((SELECT valor FROM configuracao WHERE chave = 'sessao_utilizador'), ''), 'Utilizador alterado', NEW.utilizador || CASE NEW.activo WHEN 1 THEN ' activo, ' ELSE ' desactivado, ' END || NEW.papel); END;
CREATE TRIGGER aud_bloqueio AFTER INSERT ON configuracao WHEN NEW.chave = 'login_ate'
BEGIN INSERT INTO auditoria (utilizador, accao, detalhe) VALUES (COALESCE((SELECT valor FROM configuracao WHERE chave = 'sessao_utilizador'), ''), 'Entrada bloqueada', '5 senhas erradas'); END;
"#;

// Data, hora e local em que os bens foram entregues ou os serviços prestados (art. 10.º do DP 71/25).
const M31: &str = "
ALTER TABLE documento ADD COLUMN operacao_em TEXT;
ALTER TABLE documento ADD COLUMN operacao_local TEXT;
";

// O bloqueio de senha passa a ser por utilizador.
const M32: &str = "
DROP TRIGGER aud_bloqueio;
DELETE FROM configuracao WHERE chave IN ('login_falhas', 'login_ate');
CREATE TRIGGER aud_bloqueio AFTER INSERT ON configuracao WHEN NEW.chave LIKE 'login_ate:%'
BEGIN INSERT INTO auditoria (utilizador, accao, detalhe) VALUES (substr(NEW.chave, 11), 'Entrada bloqueada', '5 senhas erradas'); END;
";

// Resumo do que o servidor já recebeu, para o envio automático mandar só as alterações.
const M33: &str = "
CREATE TABLE envio_online (chave TEXT PRIMARY KEY, resumo TEXT NOT NULL);
";

// Um período de contrato cuja factura foi anulada por completo pode voltar a ser facturado.
const M34: &str = "
DROP INDEX ux_documento_contrato_periodo;
CREATE INDEX ix_documento_contrato_periodo ON documento (contrato_id, contrato_periodo)
    WHERE contrato_id IS NOT NULL;
CREATE TRIGGER contrato_periodo_unico BEFORE INSERT ON documento
WHEN NEW.contrato_id IS NOT NULL AND EXISTS (
    SELECT 1 FROM documento d WHERE d.contrato_id = NEW.contrato_id AND d.contrato_periodo = NEW.contrato_periodo
        AND d.id NOT IN (SELECT documento_id FROM doc_credito WHERE anulado))
BEGIN SELECT RAISE(ABORT, 'Este período já foi facturado.'); END;
";

// Menção «Repasse de Despesas», gravada com o documento e também imutável.
const M35: &str = "
CREATE TABLE repasse (documento_id INTEGER PRIMARY KEY REFERENCES documento(id));
CREATE TRIGGER repasse_imutavel_upd BEFORE UPDATE ON repasse BEGIN SELECT RAISE(ABORT, 'Um documento emitido não se altera.'); END;
CREATE TRIGGER repasse_imutavel_del BEFORE DELETE ON repasse BEGIN SELECT RAISE(ABORT, 'Um documento emitido não se altera.'); END;
";

// Retenção na fonte e IVA cativo de um recibo: parte liquidada que não foi recebida em dinheiro.
const M36: &str = "
CREATE TABLE recibo_retencao (
    recibo_id INTEGER PRIMARY KEY REFERENCES recibo(id),
    retido_cent INTEGER NOT NULL CHECK (retido_cent >= 0),
    cativo_cent INTEGER NOT NULL CHECK (cativo_cent >= 0)
);
CREATE TRIGGER recibo_retencao_imutavel_upd BEFORE UPDATE ON recibo_retencao BEGIN SELECT RAISE(ABORT, 'Um recibo não se altera.'); END;
CREATE TRIGGER recibo_retencao_imutavel_del BEFORE DELETE ON recibo_retencao BEGIN SELECT RAISE(ABORT, 'Um recibo não se altera.'); END;
";

// Prova de que o cliente tomou conhecimento da nota de crédito. Regista-se uma vez.
const M37: &str = "
CREATE TABLE nc_conhecimento (
    documento_id INTEGER PRIMARY KEY REFERENCES documento(id),
    data TEXT NOT NULL,
    recebido_por TEXT NOT NULL,
    forma TEXT NOT NULL,
    registado_em TEXT NOT NULL DEFAULT (datetime('now', '+1 hour'))
);
CREATE TRIGGER nc_conhecimento_imutavel_upd BEFORE UPDATE ON nc_conhecimento BEGIN SELECT RAISE(ABORT, 'O registo não se altera.'); END;
CREATE TRIGGER nc_conhecimento_imutavel_del BEFORE DELETE ON nc_conhecimento BEGIN SELECT RAISE(ABORT, 'O registo não se apaga.'); END;
";

// Rejeitados pela AGT que já têm documento correctivo (e as notas de crédito deles): não contam nas vendas nem na dívida.
const M38: &str = "
CREATE VIEW documento_substituido AS
    SELECT d.id AS id FROM documento d JOIN correccao c ON c.rejeitado_no = d.documento_no
    UNION SELECT n.id FROM documento n JOIN documento d ON d.id = n.referencia_id
        JOIN correccao c ON c.rejeitado_no = d.documento_no;
";

// A mercadoria de um rejeitado corrigido saiu uma só vez: repõe o stock do original (menos o já creditado).
const M39: &str = "
CREATE TRIGGER stock_correccao AFTER INSERT ON correccao
BEGIN
    UPDATE artigo SET stock_milesimos = stock_milesimos + COALESCE((
        SELECT SUM(CASE WHEN d.tipo = 'NC' THEN -l.quantidade_milesimos ELSE l.quantidade_milesimos END)
        FROM documento o
        JOIN documento d ON d.id = o.id OR d.referencia_id = o.id
        JOIN documento_linha l ON l.documento_id = d.id
        WHERE o.documento_no = NEW.rejeitado_no AND o.tipo IN ('FT', 'FR') AND o.id > (SELECT documento_id FROM stock_inicio)
          AND l.artigo_id = artigo.id), 0)
    WHERE tipo = 'produto';
END;
-- Correcções feitas antes desta versão.
UPDATE artigo SET stock_milesimos = stock_milesimos + COALESCE((
        SELECT SUM(CASE WHEN d.tipo = 'NC' THEN -l.quantidade_milesimos ELSE l.quantidade_milesimos END)
        FROM correccao c JOIN documento o ON o.documento_no = c.rejeitado_no
        JOIN documento d ON d.id = o.id OR d.referencia_id = o.id
        JOIN documento_linha l ON l.documento_id = d.id
        WHERE o.tipo IN ('FT', 'FR') AND o.id > (SELECT documento_id FROM stock_inicio)
          AND l.artigo_id = artigo.id), 0)
    WHERE tipo = 'produto';
";

// Séries de contingência e retenção na fonte nas facturas (imutável, como o documento).
const M40: &str = "
ALTER TABLE serie ADD COLUMN contingencia INTEGER NOT NULL DEFAULT 0 CHECK (contingencia IN (0, 1));
CREATE TABLE documento_retencao (
    documento_id INTEGER PRIMARY KEY REFERENCES documento(id),
    tipo TEXT NOT NULL CHECK (tipo IN ('II', 'IRT')),
    taxa_bp INTEGER NOT NULL CHECK (taxa_bp > 0 AND taxa_bp < 10000),
    base_cent INTEGER NOT NULL CHECK (base_cent > 0),
    valor_cent INTEGER NOT NULL CHECK (valor_cent > 0 AND valor_cent <= base_cent)
);
CREATE TRIGGER documento_retencao_imutavel_upd BEFORE UPDATE ON documento_retencao BEGIN SELECT RAISE(ABORT, 'Um documento emitido não se altera.'); END;
CREATE TRIGGER documento_retencao_imutavel_del BEFORE DELETE ON documento_retencao BEGIN SELECT RAISE(ABORT, 'Um documento emitido não se altera.'); END;
";

pub const MIGRACOES: &[&str] = &[M1, M2, M3, M4, M5, M6, M7, M8, M9, M10, M11, M12, M13, M14, M15, M16, M17, M18, M19, M20, M21, M22, M23, M24, M25, M26, M27, M28, M29, M30, M31, M32, M33, M34, M35, M36, M37, M38, M39, M40];

pub fn migrar(conn: &mut Connection) -> Result<(), String> {
    let actual: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if actual > MIGRACOES.len() as i64 {
        return Err("Esta base de dados foi criada por uma versão mais recente do DH s.fact. Actualize o programa.".into());
    }
    for (i, sql) in MIGRACOES.iter().enumerate() {
        let n = (i + 1) as i64;
        if n > actual {
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            tx.execute_batch(sql).map_err(|e| format!("Migração {n}: {e}"))?;
            tx.pragma_update(None, "user_version", n).map_err(|e| e.to_string())?;
            tx.commit().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;
    use rusqlite::params;

    const CHAVE_A: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
    const CHAVE_B: &str = "ffeeddccbbaa99887766554433221100ffeeddccbbaa99887766554433221100";

    #[test]
    fn migracoes_criam_todas_as_tabelas() {
        let mut c = Connection::open_in_memory().unwrap();
        migrar(&mut c).unwrap();
        for t in ["empresa", "estabelecimento", "serie", "utilizador", "cliente", "artigo", "chave_contribuinte", "documento", "documento_linha", "recibo", "recibo_item", "contrato", "contrato_linha", "configuracao", "envio"] {
            let n: i64 = c
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    params![t],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 1, "falta a tabela {t}");
        }
        let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, MIGRACOES.len() as i64);
    }

    #[test]
    fn auditoria_regista_e_nao_se_apaga() {
        let mut c = Connection::open_in_memory().unwrap();
        migrar(&mut c).unwrap();
        c.execute("INSERT INTO utilizador (nome, utilizador, senha_hash, papel) VALUES ('A', 'ana', 'x', 'admin')", []).unwrap();
        let n: i64 = c.query_row("SELECT count(*) FROM auditoria", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        assert!(c.execute("DELETE FROM auditoria", []).is_err());
    }

    #[test]
    fn migrar_duas_vezes_e_seguro() {
        let mut c = Connection::open_in_memory().unwrap();
        migrar(&mut c).unwrap();
        migrar(&mut c).unwrap();
    }

    #[test]
    fn sqlcipher_esta_activo() {
        let c = Connection::open_in_memory().unwrap();
        let v: String = c.query_row("PRAGMA cipher_version", [], |r| r.get(0)).unwrap();
        assert!(!v.is_empty());
    }

    #[test]
    fn ficheiro_cifrado_nao_abre_com_chave_errada() {
        let caminho = std::env::temp_dir().join(format!("fiskora-teste-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&caminho);
        {
            let c = Connection::open(&caminho).unwrap();
            aplicar_chave(&c, CHAVE_A).unwrap();
            c.execute_batch("CREATE TABLE t (x TEXT); INSERT INTO t VALUES ('segredo');").unwrap();
        }
        {
            let c = Connection::open(&caminho).unwrap();
            aplicar_chave(&c, CHAVE_A).unwrap();
            let x: String = c.query_row("SELECT x FROM t", [], |r| r.get(0)).unwrap();
            assert_eq!(x, "segredo");
        }
        {
            let c = Connection::open(&caminho).unwrap();
            aplicar_chave(&c, CHAVE_B).unwrap();
            assert!(c.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0)).is_err());
        }
        let bytes = std::fs::read(&caminho).unwrap();
        assert!(!bytes.windows(7).any(|w| w == b"segredo"), "o conteúdo está legível no ficheiro");
        let _ = std::fs::remove_file(&caminho);
    }

    #[test]
    fn chave_do_contribuinte_so_uma_activa_e_antiga_perde_o_pem() {
        let mut c = Connection::open_in_memory().unwrap();
        migrar(&mut c).unwrap();
        c.execute("INSERT INTO chave_contribuinte (pem, bits, impressao_digital) VALUES ('a', 2048, 'x')", []).unwrap();
        // segunda chave activa: recusada
        assert!(c.execute("INSERT INTO chave_contribuinte (pem, bits, impressao_digital) VALUES ('b', 2048, 'y')", []).is_err());
        // chave activa sem PEM: recusada
        assert!(c.execute("INSERT INTO chave_contribuinte (pem, bits, impressao_digital) VALUES (NULL, 2048, 'z')", []).is_err());
        // substituição
        c.execute("UPDATE chave_contribuinte SET pem = NULL, activa = 0 WHERE activa = 1", []).unwrap();
        c.execute("INSERT INTO chave_contribuinte (pem, bits, impressao_digital) VALUES ('b', 2048, 'y')", []).unwrap();
        let n: i64 = c.query_row("SELECT count(*) FROM chave_contribuinte WHERE pem IS NOT NULL", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn chave_invalida_e_recusada() {
        let c = Connection::open_in_memory().unwrap();
        assert!(aplicar_chave(&c, "curta").is_err());
        assert!(aplicar_chave(&c, &"z".repeat(64)).is_err());
    }
}

//! Passo 10: ficheiro SAF-T (AO) de facturação.
//!
//! O ficheiro leva, para o período pedido (todo no mesmo ano): cabeçalho, clientes, artigos, tabela
//! de impostos, documentos (FT, FR, FA e NC, com as linhas) e recibos (RG, com os documentos que
//! regularizam). Tudo vem do que ficou gravado na emissão, nunca de dados actuais.
//!
//! A estrutura segue o SAF-T (AO) versão 1.01_01, derivado do SAF-T português 1.04_01. NÃO foi validada
//! contra o esquema XSD oficial da AGT (não esteve disponível ao escrever): a ordem dos elementos e os
//! formatos estão na tabela "A confirmar" do README. O que depende de resposta da AGT está em constantes
//! e em funções pequenas, para se corrigir num só sítio.
//!
//! O XML escreve-se à mão (sem dependências novas): todo o texto passa por `escapar`.

use rusqlite::{params, Connection, OptionalExtension};
use std::collections::BTreeMap;

fn es(e: rusqlite::Error) -> String {
    e.to_string()
}

pub const VERSAO_SAFT: &str = "1.01_01";
const NAMESPACE: &str = "urn:OECD:StandardAuditFile-Tax:AO_1.01_01";
const CHAVE_PRODUTOR_NOME: &str = "produtor_nome";
const CHAVE_PRODUTOR_NIF: &str = "produtor_nif";

/// PROVISÓRIO: valor de HashControl (versão da chave de assinatura). A confirmar com a AGT.
const HASH_CONTROL: &str = "1";

// ---------------------------------------------------------------- formatos

/// Escapa o texto para XML. Tabulações e mudanças de linha viram espaços; os caracteres de
/// controlo que o XML 1.0 não admite são retirados.
pub fn escapar(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            '\t' | '\n' | '\r' => o.push(' '),
            '\u{FFFE}' | '\u{FFFF}' => {}
            c if (c as u32) < 0x20 => {}
            c => o.push(c),
        }
    }
    o
}

/// Cêntimos para decimal com 2 casas e ponto: 38500050 -> "385000.50".
pub fn dec2(c: i64) -> String {
    let sinal = if c < 0 { "-" } else { "" };
    let a = c.unsigned_abs();
    format!("{}{}.{:02}", sinal, a / 100, a % 100)
}

/// Taxa em pontos base para percentagem: 1400 -> "14.00".
pub fn taxa(bp: i64) -> String {
    let a = bp.unsigned_abs();
    format!("{}{}.{:02}", if bp < 0 { "-" } else { "" }, a / 100, a % 100)
}

/// Quantidade em milésimos para decimal sem zeros à direita: 1500 -> "1.5", 1000 -> "1".
pub fn qtd(m: i64) -> String {
    let sinal = if m < 0 { "-" } else { "" };
    let a = m.unsigned_abs();
    let inteira = a / 1000;
    let frac = a % 1000;
    if frac == 0 {
        format!("{}{}", sinal, inteira)
    } else {
        let f = format!("{:03}", frac);
        format!("{}{}.{}", sinal, inteira, f.trim_end_matches('0'))
    }
}

/// Tipo de artigo no SAF-T: P produtos, S serviços, O outros.
fn tipo_produto(tipo_operacao: &str) -> &'static str {
    match tipo_operacao {
        "TB" => "P",
        "SG" => "S",
        _ => "O",
    }
}

/// Mecanismo de pagamento (códigos do SAF-T). PROVISÓRIO: a confirmar com a tabela da AGT.
pub fn mecanismo(forma: &str) -> &'static str {
    match forma {
        "Numerário" => "NU",
        "Transferência bancária" => "TB",
        "Multicaixa/TPA" => "MB",
        "Cheque" => "CH",
        _ => "OU",
    }
}

fn descricao_iva(codigo: &str) -> &'static str {
    match codigo {
        "NOR" => "Taxa normal",
        "INT" => "Taxa intermédia",
        "RED" => "Taxa reduzida",
        "ISE" => "Isento",
        _ => "Outros",
    }
}

/// PROVISÓRIO: o campo Hash leva a parte da assinatura do JWS do documento (a mesma de onde se tira o
/// extracto de 4 caracteres impresso). Ver "Decisão sobre o hash encadeado" no README.
fn hash_do_jws(jws: &str) -> String {
    match jws.split('.').nth(2) {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => "0".to_string(),
    }
}

/// Mês (1 a 12) de uma data AAAA-MM-DD.
fn mes(data: &str) -> String {
    data.get(5..7)
        .and_then(|m| m.parse::<u32>().ok())
        .unwrap_or(1)
        .to_string()
}

// ---------------------------------------------------------------- escritor de XML

struct Xml {
    s: String,
    n: usize,
}

impl Xml {
    fn novo() -> Xml {
        Xml { s: String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"), n: 0 }
    }

    fn recuo(&mut self) {
        for _ in 0..self.n {
            self.s.push_str("  ");
        }
    }

    fn abrir(&mut self, tag: &str) {
        self.recuo();
        self.s.push('<');
        self.s.push_str(tag);
        self.s.push_str(">\n");
        self.n += 1;
    }

    /// Abre um elemento com atributos já escritos (`atributos` vem só do código, nunca de dados).
    fn abrir_com(&mut self, tag: &str, atributos: &str) {
        self.recuo();
        self.s.push('<');
        self.s.push_str(tag);
        self.s.push(' ');
        self.s.push_str(atributos);
        self.s.push_str(">\n");
        self.n += 1;
    }

    fn fechar(&mut self, tag: &str) {
        self.n = self.n.saturating_sub(1);
        self.recuo();
        self.s.push_str("</");
        self.s.push_str(tag);
        self.s.push_str(">\n");
    }

    /// Elemento com texto (escapado).
    fn el(&mut self, tag: &str, valor: &str) {
        self.recuo();
        self.s.push('<');
        self.s.push_str(tag);
        self.s.push('>');
        self.s.push_str(&escapar(valor));
        self.s.push_str("</");
        self.s.push_str(tag);
        self.s.push_str(">\n");
    }
}

// ---------------------------------------------------------------- produtor do programa

fn config(conn: &Connection, chave: &str) -> Result<Option<String>, String> {
    conn.query_row("SELECT valor FROM configuracao WHERE chave = ?1", params![chave], |r| r.get(0))
        .optional()
        .map_err(es)
}

/// Nome e NIF de quem produz o programa (vão no cabeçalho do SAF-T).
pub fn produtor(conn: &Connection) -> Result<(Option<String>, Option<String>), String> {
    Ok((config(conn, CHAVE_PRODUTOR_NOME)?, config(conn, CHAVE_PRODUTOR_NIF)?))
}

/// Guarda (ou apaga, se `None`) o nome e o NIF do produtor. A validação do conteúdo faz-se em quem chama.
pub fn guardar_produtor(conn: &Connection, nome: Option<&str>, nif: Option<&str>) -> Result<(), String> {
    for (chave, valor) in [(CHAVE_PRODUTOR_NOME, nome), (CHAVE_PRODUTOR_NIF, nif)] {
        match valor {
            None => {
                conn.execute("DELETE FROM configuracao WHERE chave = ?1", params![chave]).map_err(es)?;
            }
            Some(v) => {
                conn.execute(
                    "INSERT INTO configuracao (chave, valor) VALUES (?1, ?2)
                     ON CONFLICT(chave) DO UPDATE SET valor = excluded.valor",
                    params![chave, v],
                )
                .map_err(es)?;
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- dados do período

struct Doc {
    id: i64,
    tipo: String,
    no: String,
    data: String,
    registo: String,
    cliente_id: Option<i64>,
    cliente_nome: String,
    cliente_nif: String,
    cliente_pais: String,
    cliente_morada: Option<String>,
    liquido: i64,
    iva: i64,
    total: i64,
    referencia: Option<String>,
    motivo: Option<String>,
    jws: String,
    utilizador: Option<String>,
    substituido: bool,
    retencao_tipo: Option<String>,
    retencao: i64,
}

struct Lin {
    numero: i64,
    codigo: String,
    descricao: String,
    unidade: String,
    qtd: i64,
    preco: i64,
    valor: i64,
    taxa_bp: i64,
    codigo_iva: String,
    codigo_isencao: Option<String>,
    motivo_isencao: Option<String>,
    desconto: i64,
}

struct Rec {
    id: i64,
    no: String,
    data: String,
    registo: String,
    cliente_id: Option<i64>,
    cliente_nome: String,
    cliente_nif: String,
    cliente_pais: String,
    cliente_morada: Option<String>,
    total: i64,
    forma: String,
    referencia: Option<String>,
    utilizador: Option<String>,
    estornado_em: Option<String>,
    motivo_estorno: Option<String>,
    retido: i64,
    cativo: i64,
}

struct ItemRec {
    documento_no: String,
    data: String,
    valor: i64,
}

struct ClienteSaft {
    nome: String,
    nif: String,
    pais: String,
    morada: Option<String>,
}

// Datas de registo: gravadas em UTC; no ficheiro vão na hora de Angola (UTC+1), sem fuso.
const SQL_DOCS: &str = "SELECT d.id, d.tipo, d.documento_no, d.data_documento,
        strftime('%Y-%m-%dT%H:%M:%S', d.data_registo, '+1 hour'),
        d.cliente_id, d.cliente_nome, d.cliente_nif, d.cliente_pais, d.cliente_morada,
        d.total_sem_iva_cent, d.total_iva_cent, d.total_cent,
        (SELECT r.documento_no FROM documento r WHERE r.id = d.referencia_id),
        d.motivo, d.jws,
        (SELECT u.utilizador FROM utilizador u WHERE u.id = d.criado_por),
        d.id IN (SELECT id FROM documento_substituido),
        (SELECT t.tipo FROM documento_retencao t WHERE t.documento_id = d.id),
        COALESCE((SELECT t.valor_cent FROM documento_retencao t WHERE t.documento_id = d.id), 0)
    FROM documento d
    WHERE d.data_documento >= ?1 AND d.data_documento <= ?2
    ORDER BY d.id";

const SQL_LINHAS: &str = "SELECT numero_linha, codigo, descricao, unidade, quantidade_milesimos, preco_unit_cent,
        valor_linha_cent, taxa_iva_bp, codigo_iva, codigo_isencao, motivo_isencao, desconto_cent
    FROM documento_linha WHERE documento_id = ?1 ORDER BY numero_linha";

const SQL_RECIBOS: &str = "SELECT r.id, r.documento_no, r.data_documento,
        strftime('%Y-%m-%dT%H:%M:%S', r.data_registo, '+1 hour'),
        r.cliente_id, r.cliente_nome, r.cliente_nif, r.cliente_pais, r.cliente_morada,
        r.total_cent, r.forma_pagamento, r.referencia_pagamento,
        (SELECT u.utilizador FROM utilizador u WHERE u.id = r.criado_por),
        (SELECT strftime('%Y-%m-%dT%H:%M:%S', e.registado_em, '+1 hour') FROM estorno e WHERE e.recibo_id = r.id),
        (SELECT e.motivo FROM estorno e WHERE e.recibo_id = r.id),
        COALESCE((SELECT t.retido_cent FROM recibo_retencao t WHERE t.recibo_id = r.id), 0),
        COALESCE((SELECT t.cativo_cent FROM recibo_retencao t WHERE t.recibo_id = r.id), 0)
    FROM recibo r
    WHERE r.data_documento >= ?1 AND r.data_documento <= ?2
    ORDER BY r.id";

const SQL_ITENS: &str = "SELECT i.documento_no, d.data_documento, i.valor_cent
    FROM recibo_item i JOIN documento d ON d.id = i.documento_id
    WHERE i.recibo_id = ?1 ORDER BY i.id";

const SQL_PRODUTOS: &str = "SELECT l.codigo, COALESCE(MAX(a.descricao), MIN(l.descricao)), MIN(l.tipo_operacao)
    FROM documento_linha l
    JOIN documento d ON d.id = l.documento_id
    LEFT JOIN artigo a ON a.id = l.artigo_id
    WHERE d.data_documento >= ?1 AND d.data_documento <= ?2
    GROUP BY l.codigo
    ORDER BY l.codigo";

const SQL_IMPOSTOS: &str = "SELECT DISTINCT l.codigo_iva, l.taxa_iva_bp
    FROM documento_linha l JOIN documento d ON d.id = l.documento_id
    WHERE d.data_documento >= ?1 AND d.data_documento <= ?2
    ORDER BY l.codigo_iva, l.taxa_iva_bp";

fn carregar_docs(conn: &Connection, inicio: &str, fim: &str) -> Result<Vec<Doc>, String> {
    let mut st = conn.prepare(SQL_DOCS).map_err(es)?;
    let v = st
        .query_map(params![inicio, fim], |r| {
            Ok(Doc {
                id: r.get(0)?,
                tipo: r.get(1)?,
                no: r.get(2)?,
                data: r.get(3)?,
                registo: r.get(4)?,
                cliente_id: r.get(5)?,
                cliente_nome: r.get(6)?,
                cliente_nif: r.get(7)?,
                cliente_pais: r.get(8)?,
                cliente_morada: r.get(9)?,
                liquido: r.get(10)?,
                iva: r.get(11)?,
                total: r.get(12)?,
                referencia: r.get(13)?,
                motivo: r.get(14)?,
                jws: r.get(15)?,
                utilizador: r.get(16)?,
                substituido: r.get(17)?,
                retencao_tipo: r.get(18)?,
                retencao: r.get(19)?,
            })
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    Ok(v)
}

fn carregar_recibos(conn: &Connection, inicio: &str, fim: &str) -> Result<Vec<Rec>, String> {
    let mut st = conn.prepare(SQL_RECIBOS).map_err(es)?;
    let v = st
        .query_map(params![inicio, fim], |r| {
            Ok(Rec {
                id: r.get(0)?,
                no: r.get(1)?,
                data: r.get(2)?,
                registo: r.get(3)?,
                cliente_id: r.get(4)?,
                cliente_nome: r.get(5)?,
                cliente_nif: r.get(6)?,
                cliente_pais: r.get(7)?,
                cliente_morada: r.get(8)?,
                total: r.get(9)?,
                forma: r.get(10)?,
                estornado_em: r.get(13)?,
                motivo_estorno: r.get(14)?,
                retido: r.get(15)?,
                cativo: r.get(16)?,
                referencia: r.get(11)?,
                utilizador: r.get(12)?,
            })
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    Ok(v)
}

fn carregar_produtos(conn: &Connection, inicio: &str, fim: &str) -> Result<Vec<(String, String, String)>, String> {
    let mut st = conn.prepare(SQL_PRODUTOS).map_err(es)?;
    let v = st
        .query_map(params![inicio, fim], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    Ok(v)
}

fn carregar_impostos(conn: &Connection, inicio: &str, fim: &str) -> Result<Vec<(String, i64)>, String> {
    let mut st = conn.prepare(SQL_IMPOSTOS).map_err(es)?;
    let v = st
        .query_map(params![inicio, fim], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    Ok(v)
}

// ---------------------------------------------------------------- escrita

fn escrever_cliente(x: &mut Xml, id: &str, c: &ClienteSaft) {
    x.abrir("Customer");
    x.el("CustomerID", id);
    x.el("AccountID", "Desconhecido");
    x.el("CustomerTaxID", &c.nif);
    x.el("CompanyName", &c.nome);
    x.abrir("BillingAddress");
    x.el("AddressDetail", c.morada.as_deref().unwrap_or("Desconhecido"));
    x.el("City", "Desconhecido");
    x.el("Country", &c.pais);
    x.fechar("BillingAddress");
    x.el("SelfBillingIndicator", "0");
    x.fechar("Customer");
}

fn id_cliente(cliente_id: Option<i64>) -> String {
    match cliente_id {
        Some(i) => i.to_string(),
        None => "CF".to_string(),
    }
}

fn escrever_factura(x: &mut Xml, d: &Doc, linhas: &[Lin]) {
    let nc = d.tipo == "NC";
    let utilizador = d.utilizador.as_deref().unwrap_or("Desconhecido");
    x.abrir("Invoice");
    x.el("InvoiceNo", &d.no);
    x.abrir("DocumentStatus");
    // Rejeitado pela AGT e substituído: fica no ficheiro como anulado e fora dos totais.
    x.el("InvoiceStatus", if d.substituido { "A" } else { "N" });
    x.el("InvoiceStatusDate", &d.registo);
    if d.substituido {
        x.el("Reason", "Rejeitado pela AGT e substituido");
    }
    x.el("SourceID", utilizador);
    x.el("SourceBilling", "P");
    x.fechar("DocumentStatus");
    x.el("Hash", &hash_do_jws(&d.jws));
    x.el("HashControl", HASH_CONTROL);
    x.el("Period", &mes(&d.data));
    x.el("InvoiceDate", &d.data);
    x.el("InvoiceType", &d.tipo);
    x.abrir("SpecialRegimes");
    x.el("SelfBillingIndicator", "0");
    x.el("CashVATSchemeIndicator", "0");
    x.el("ThirdPartiesBillingIndicator", "0");
    x.fechar("SpecialRegimes");
    x.el("SourceID", utilizador);
    x.el("SystemEntryDate", &d.registo);
    x.el("CustomerID", &id_cliente(d.cliente_id));
    for l in linhas {
        x.abrir("Line");
        x.el("LineNumber", &l.numero.to_string());
        x.el("ProductCode", &l.codigo);
        x.el("ProductDescription", &l.descricao);
        x.el("Quantity", &qtd(l.qtd));
        x.el("UnitOfMeasure", &l.unidade);
        x.el("UnitPrice", &dec2(l.preco));
        x.el("TaxPointDate", &d.data);
        if nc {
            if let Some(r) = &d.referencia {
                x.abrir("References");
                x.el("Reference", r);
                if let Some(m) = &d.motivo {
                    x.el("Reason", m);
                }
                x.fechar("References");
            }
        }
        x.el("Description", &l.descricao);
        // Nas facturas o valor da linha é um crédito; na nota de crédito, um débito.
        x.el(if nc { "DebitAmount" } else { "CreditAmount" }, &dec2(l.valor));
        x.abrir("Tax");
        x.el("TaxType", "IVA");
        x.el("TaxCountryRegion", "AO");
        x.el("TaxCode", &l.codigo_iva);
        x.el("TaxPercentage", &taxa(l.taxa_bp));
        x.fechar("Tax");
        if l.taxa_bp == 0 {
            if let Some(m) = &l.motivo_isencao {
                x.el("TaxExemptionReason", m);
            }
            if let Some(c) = &l.codigo_isencao {
                x.el("TaxExemptionCode", c);
            }
        }
        if l.desconto > 0 {
            x.el("SettlementAmount", &dec2(l.desconto));
        }
        x.fechar("Line");
    }
    x.abrir("DocumentTotals");
    x.el("TaxPayable", &dec2(d.iva));
    x.el("NetTotal", &dec2(d.liquido));
    x.el("GrossTotal", &dec2(d.total));
    x.fechar("DocumentTotals");
    if let Some(t) = &d.retencao_tipo {
        x.abrir("WithholdingTax");
        x.el("WithholdingTaxType", t);
        x.el("WithholdingTaxDescription", crate::retencao::descricao(t));
        x.el("WithholdingTaxAmount", &dec2(d.retencao));
        x.fechar("WithholdingTax");
    }
    x.fechar("Invoice");
}

fn escrever_recibo(x: &mut Xml, r: &Rec, itens: &[ItemRec]) {
    let utilizador = r.utilizador.as_deref().unwrap_or("Desconhecido");
    x.abrir("Payment");
    x.el("PaymentRefNo", &r.no);
    x.el("Period", &mes(&r.data));
    x.el("TransactionDate", &r.data);
    x.el("PaymentType", "RG");
    if let Some(ref_pag) = &r.referencia {
        x.el("Description", ref_pag);
    }
    x.abrir("DocumentStatus");
    x.el("PaymentStatus", if r.estornado_em.is_some() { "A" } else { "N" });
    x.el("PaymentStatusDate", r.estornado_em.as_deref().unwrap_or(&r.registo));
    if let Some(m) = &r.motivo_estorno {
        x.el("Reason", m);
    }
    x.el("SourceID", utilizador);
    x.el("SourcePayment", "P");
    x.fechar("DocumentStatus");
    x.abrir("PaymentMethod");
    x.el("PaymentMechanism", mecanismo(&r.forma));
    x.el("PaymentAmount", &dec2(r.total));
    x.el("PaymentDate", &r.data);
    x.fechar("PaymentMethod");
    x.el("SourceID", utilizador);
    x.el("SystemEntryDate", &r.registo);
    x.el("CustomerID", &id_cliente(r.cliente_id));
    for (i, it) in itens.iter().enumerate() {
        x.abrir("Line");
        x.el("LineNumber", &(i + 1).to_string());
        x.abrir("SourceDocumentID");
        x.el("OriginatingON", &it.documento_no);
        x.el("InvoiceDate", &it.data);
        x.fechar("SourceDocumentID");
        x.el("CreditAmount", &dec2(it.valor));
        x.fechar("Line");
    }
    // Recibo: imposto 0 e o valor recebido como total (a confirmar na homologação, ver README).
    x.abrir("DocumentTotals");
    x.el("TaxPayable", "0.00");
    x.el("NetTotal", &dec2(r.total));
    x.el("GrossTotal", &dec2(r.total));
    x.fechar("DocumentTotals");
    // O programa não pergunta o tipo da retenção: assume-se Imposto Industrial (II). O IVA cativo é "IVA".
    for (tipo, descricao, valor) in [("II", "Retenção na fonte", r.retido), ("IVA", "IVA cativo", r.cativo)] {
        if valor > 0 {
            x.abrir("WithholdingTax");
            x.el("WithholdingTaxType", tipo);
            x.el("WithholdingTaxDescription", descricao);
            x.el("WithholdingTaxAmount", &dec2(valor));
            x.fechar("WithholdingTax");
        }
    }
    x.fechar("Payment");
}

// ---------------------------------------------------------------- geração

pub struct Gerado {
    pub xml: String,
    pub documentos: usize,
    pub recibos: usize,
    pub clientes: usize,
    pub produtos: usize,
    pub avisos: Vec<String>,
}

/// Gera o SAF-T (AO) do período `inicio` a `fim` (AAAA-MM-DD, do mesmo ano).
pub fn gerar(conn: &Connection, inicio: &str, fim: &str, versao_programa: &str) -> Result<Gerado, String> {
    crate::relatorios::validar_periodo(conn, inicio, fim)?;
    if inicio.get(0..4) != fim.get(0..4) {
        return Err("O SAF-T é de um só ano: escolha datas do mesmo ano.".into());
    }
    let ano = inicio.get(0..4).unwrap_or("0000");

    let (e_nome, e_nif, e_morada, e_tel, e_mail): (String, String, String, Option<String>, Option<String>) = conn
        .query_row("SELECT nome, nif, morada, telefone, email FROM empresa WHERE id = 1", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .map_err(|_| "A empresa ainda não está configurada.".to_string())?;
    let certificado = crate::impressao::certificado(conn)?;
    let (p_nome, p_nif) = produtor(conn)?;
    let hoje = crate::documentos::hoje(conn)?;

    let docs = carregar_docs(conn, inicio, fim)?;
    let recs = carregar_recibos(conn, inicio, fim)?;
    let produtos = carregar_produtos(conn, inicio, fim)?;
    let impostos = carregar_impostos(conn, inicio, fim)?;

    // Um cliente por identificador; vale o último registo copiado para um documento do período.
    let mut clientes: BTreeMap<i64, ClienteSaft> = BTreeMap::new();
    for d in &docs {
        clientes.insert(
            d.cliente_id.unwrap_or(0),
            ClienteSaft {
                nome: d.cliente_nome.clone(),
                nif: d.cliente_nif.clone(),
                pais: d.cliente_pais.clone(),
                morada: d.cliente_morada.clone(),
            },
        );
    }
    for r in &recs {
        clientes.insert(
            r.cliente_id.unwrap_or(0),
            ClienteSaft {
                nome: r.cliente_nome.clone(),
                nif: r.cliente_nif.clone(),
                pais: r.cliente_pais.clone(),
                morada: r.cliente_morada.clone(),
            },
        );
    }

    let mut x = Xml::novo();
    x.abrir_com("AuditFile", &format!("xmlns=\"{}\"", NAMESPACE));

    // ---- cabeçalho
    x.abrir("Header");
    x.el("AuditFileVersion", VERSAO_SAFT);
    x.el("CompanyID", &e_nif);
    x.el("TaxRegistrationNumber", &e_nif);
    x.el("TaxAccountingBasis", "F");
    x.el("CompanyName", &e_nome);
    x.abrir("CompanyAddress");
    x.el("AddressDetail", &e_morada);
    x.el("City", "Desconhecido");
    x.el("Country", "AO");
    x.fechar("CompanyAddress");
    x.el("FiscalYear", ano);
    x.el("StartDate", inicio);
    x.el("EndDate", fim);
    x.el("CurrencyCode", "AOA");
    x.el("DateCreated", &hoje);
    x.el("TaxEntity", "Global");
    x.el("ProductCompanyTaxID", p_nif.as_deref().unwrap_or("0"));
    x.el("SoftwareValidationNumber", certificado.as_deref().unwrap_or("0"));
    let product_id = match &p_nome {
        Some(n) => format!("DH s.fact/{}", n),
        None => "DH s.fact".to_string(),
    };
    x.el("ProductID", &product_id);
    x.el("ProductVersion", versao_programa);
    if let Some(t) = &e_tel {
        x.el("Telephone", t);
    }
    if let Some(m) = &e_mail {
        x.el("Email", m);
    }
    x.fechar("Header");

    // ---- ficheiros mestre
    x.abrir("MasterFiles");
    for (id, c) in &clientes {
        let ident = if *id == 0 { "CF".to_string() } else { id.to_string() };
        escrever_cliente(&mut x, &ident, c);
    }
    for (codigo, descricao, tipo_operacao) in &produtos {
        x.abrir("Product");
        x.el("ProductType", tipo_produto(tipo_operacao));
        x.el("ProductCode", codigo);
        x.el("ProductDescription", descricao);
        x.el("ProductNumberCode", codigo);
        x.fechar("Product");
    }
    if !impostos.is_empty() {
        x.abrir("TaxTable");
        for (codigo, bp) in &impostos {
            x.abrir("TaxTableEntry");
            x.el("TaxType", "IVA");
            x.el("TaxCountryRegion", "AO");
            x.el("TaxCode", codigo);
            x.el("Description", descricao_iva(codigo));
            x.el("TaxPercentage", &taxa(*bp));
            x.fechar("TaxTableEntry");
        }
        x.fechar("TaxTable");
    }
    x.fechar("MasterFiles");

    // ---- documentos de origem
    x.abrir("SourceDocuments");

    let total_credito: i64 = docs.iter().filter(|d| d.tipo != "NC" && !d.substituido).map(|d| d.liquido).sum();
    let total_debito: i64 = docs.iter().filter(|d| d.tipo == "NC" && !d.substituido).map(|d| d.liquido).sum();
    x.abrir("SalesInvoices");
    x.el("NumberOfEntries", &docs.len().to_string());
    x.el("TotalDebit", &dec2(total_debito));
    x.el("TotalCredit", &dec2(total_credito));
    let mut st_lin = conn.prepare(SQL_LINHAS).map_err(es)?;
    for d in &docs {
        let linhas: Vec<Lin> = st_lin
            .query_map(params![d.id], |r| {
                Ok(Lin {
                    numero: r.get(0)?,
                    codigo: r.get(1)?,
                    descricao: r.get(2)?,
                    unidade: r.get(3)?,
                    qtd: r.get(4)?,
                    preco: r.get(5)?,
                    valor: r.get(6)?,
                    taxa_bp: r.get(7)?,
                    codigo_iva: r.get(8)?,
                    codigo_isencao: r.get(9)?,
                    motivo_isencao: r.get(10)?,
                    desconto: r.get(11)?,
                })
            })
            .map_err(es)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(es)?;
        escrever_factura(&mut x, d, &linhas);
    }
    x.fechar("SalesInvoices");

    if !recs.is_empty() {
        let total_recibos: i64 = recs.iter().filter(|r| r.estornado_em.is_none()).map(|r| r.total).sum();
        x.abrir("Payments");
        x.el("NumberOfEntries", &recs.len().to_string());
        x.el("TotalDebit", "0.00");
        x.el("TotalCredit", &dec2(total_recibos));
        let mut st_it = conn.prepare(SQL_ITENS).map_err(es)?;
        for r in &recs {
            let itens: Vec<ItemRec> = st_it
                .query_map(params![r.id], |row| {
                    Ok(ItemRec { documento_no: row.get(0)?, data: row.get(1)?, valor: row.get(2)? })
                })
                .map_err(es)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(es)?;
            escrever_recibo(&mut x, r, &itens);
        }
        x.fechar("Payments");
    }
    x.fechar("SourceDocuments");
    x.fechar("AuditFile");

    // ---- avisos para quem exporta
    let mut avisos: Vec<String> = Vec::new();
    if certificado.is_none() {
        avisos.push("O programa ainda não tem número de certificação da AGT (Definições): o ficheiro leva SoftwareValidationNumber 0 e não serve para entregar.".to_string());
    }
    if p_nif.is_none() {
        avisos.push("Falta o NIF do produtor do programa (Definições > Certificação do programa): ProductCompanyTaxID vai com 0.".to_string());
    }
    if docs.is_empty() && recs.is_empty() {
        avisos.push("Não há documentos nem recibos neste período: o ficheiro vai sem movimento.".to_string());
    }
    avisos.push("Este ficheiro ainda não foi validado contra o esquema XSD oficial da AGT, e os campos Hash e HashControl seguem uma convenção provisória do DH s.fact. Valide-o no portal da AGT antes de o entregar.".to_string());

    Ok(Gerado {
        xml: x.s,
        documentos: docs.len(),
        recibos: recs.len(),
        clientes: clientes.len(),
        produtos: produtos.len(),
        avisos,
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::documentos::testes::{base, hoje_t, l};
    use crate::documentos::{anular, emitir};
    use crate::recibos::{emitir as emitir_recibo, ItemIn};

    // ---- verificador mínimo de XML bem formado (etiquetas equilibradas e entidades válidas)

    fn verificar_texto(t: &str) -> Result<(), String> {
        let mut r = t;
        while let Some(i) = r.find('&') {
            let depois = &r[i + 1..];
            if !["amp;", "lt;", "gt;", "quot;", "apos;"].iter().any(|e| depois.starts_with(*e)) {
                return Err(format!("'&' sem entidade perto de: {}", depois.chars().take(20).collect::<String>()));
            }
            r = depois;
        }
        Ok(())
    }

    fn bem_formado(xml: &str) -> Result<(), String> {
        let mut pilha: Vec<String> = Vec::new();
        let mut resto = xml;
        while let Some(i) = resto.find('<') {
            verificar_texto(&resto[..i])?;
            resto = &resto[i..];
            let fim = resto.find('>').ok_or("'<' sem '>'")?;
            let tag = &resto[1..fim];
            if tag.starts_with('?') {
                // declaração XML
            } else if let Some(nome) = tag.strip_prefix('/') {
                match pilha.pop() {
                    Some(abre) if abre == nome => {}
                    outro => return Err(format!("fecho </{}> inesperado (aberto: {:?})", nome, outro)),
                }
            } else {
                let nome = tag.split_whitespace().next().unwrap_or("");
                pilha.push(nome.to_string());
            }
            resto = &resto[fim + 1..];
        }
        verificar_texto(resto)?;
        if !pilha.is_empty() {
            return Err(format!("elementos por fechar: {:?}", pilha));
        }
        Ok(())
    }

    fn ano_inteiro(c: &Connection) -> (String, String) {
        let ano = hoje_t(c)[..4].to_string();
        (format!("{ano}-01-01"), format!("{ano}-12-31"))
    }

    #[test]
    fn formatos() {
        assert_eq!(dec2(38500050), "385000.50");
        assert_eq!(dec2(0), "0.00");
        assert_eq!(dec2(5), "0.05");
        assert_eq!(dec2(-5), "-0.05");
        assert_eq!(dec2(-100), "-1.00");
        assert_eq!(taxa(1400), "14.00");
        assert_eq!(taxa(0), "0.00");
        assert_eq!(taxa(750), "7.50");
        assert_eq!(qtd(1000), "1");
        assert_eq!(qtd(1500), "1.5");
        assert_eq!(qtd(250), "0.25");
        assert_eq!(qtd(1001), "1.001");
        assert_eq!(qtd(12000), "12");
        assert_eq!(mes("2026-03-15"), "3");
        assert_eq!(mes("2026-12-01"), "12");
        assert_eq!(mes("lixo"), "1");
        assert_eq!(mecanismo("Numerário"), "NU");
        assert_eq!(mecanismo("Multicaixa/TPA"), "MB");
        assert_eq!(mecanismo("Outro"), "OU");
        assert_eq!(hash_do_jws("aaa.bbb.ccc"), "ccc");
        assert_eq!(hash_do_jws("sem-pontos"), "0");
    }

    #[test]
    fn escapa_xml() {
        assert_eq!(escapar("A & B <C> \"D\" 'E'"), "A &amp; B &lt;C&gt; &quot;D&quot; &apos;E&apos;");
        assert_eq!(escapar("linha1\nlinha2\tx"), "linha1 linha2 x");
        assert_eq!(escapar("a\u{0}b\u{8}c"), "abc");
        assert_eq!(escapar("Moçâmedes — Ângulo"), "Moçâmedes — Ângulo");
    }

    #[test]
    fn verificador_de_xml_funciona() {
        assert!(bem_formado("<?xml version=\"1.0\"?>\n<a>\n<b>x &amp; y</b>\n</a>\n").is_ok());
        assert!(bem_formado("<a><b></a></b>").is_err());
        assert!(bem_formado("<a>x & y</a>").is_err());
        assert!(bem_formado("<a><b></b>").is_err());
    }

    #[test]
    fn saft_com_documentos_nota_de_credito_e_recibo() {
        let c = base(true);
        let d = hoje_t(&c);
        let f1 = emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 1500), l(2, 1000)]).unwrap();
        let f2 = emitir(&c, None, "FT", 1, &d, None, &[l(1, 1000)]).unwrap();
        anular(&c, None, f2, 2, "Erro & <teste>").unwrap();
        emitir_recibo(&c, None, 4, &d, Some(1), "Transferência bancária", Some("TB1"), &[ItemIn { documento_id: f1, valor_cent: 1000 }]).unwrap();
        crate::impressao::guardar_certificado(&c, Some("FE/123/AGT/2026")).unwrap();
        guardar_produtor(&c, Some("Produtor Lda"), Some("5000000001")).unwrap();

        let (i, f) = ano_inteiro(&c);
        let g = gerar(&c, &i, &f, "9.9.9").unwrap();
        bem_formado(&g.xml).unwrap();
        let xml = &g.xml;

        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
        assert!(xml.contains("<AuditFile xmlns=\"urn:OECD:StandardAuditFile-Tax:AO_1.01_01\">"));
        assert!(xml.contains("<AuditFileVersion>1.01_01</AuditFileVersion>"));
        assert!(xml.contains("<TaxRegistrationNumber>5003085775</TaxRegistrationNumber>"));
        assert!(xml.contains("<CompanyName>Empresa Teste</CompanyName>"));
        assert!(xml.contains(&format!("<StartDate>{}</StartDate>", i)));
        assert!(xml.contains("<ProductCompanyTaxID>5000000001</ProductCompanyTaxID>"));
        assert!(xml.contains("<SoftwareValidationNumber>FE/123/AGT/2026</SoftwareValidationNumber>"));
        assert!(xml.contains("<ProductID>DH s.fact/Produtor Lda</ProductID>"));
        assert!(xml.contains("<ProductVersion>9.9.9</ProductVersion>"));

        // clientes: consumidor final (CF) e o cliente 1
        assert_eq!(g.clientes, 2);
        assert!(xml.contains("<CustomerID>CF</CustomerID>"));
        assert!(xml.contains("<CustomerID>1</CustomerID>"));
        assert!(xml.contains("<CustomerTaxID>999999999</CustomerTaxID>"));
        // artigos e impostos
        assert_eq!(g.produtos, 2);
        assert!(xml.contains("<ProductType>S</ProductType>"));
        assert!(xml.contains("<TaxCode>NOR</TaxCode>"));
        assert!(xml.contains("<TaxCode>ISE</TaxCode>"));

        // documentos: 2 facturas + 1 nota de crédito
        assert_eq!(g.documentos, 3);
        assert!(xml.contains("<NumberOfEntries>3</NumberOfEntries>"));
        assert!(xml.contains("<InvoiceNo>FT FT2026A/1</InvoiceNo>"));
        assert!(xml.contains("<InvoiceNo>NC NC2026A/1</InvoiceNo>"));
        // débito = NC (385000,50); crédito = f1 (578500,75) + f2 (385000,50)
        assert!(xml.contains("<TotalDebit>385000.50</TotalDebit>"));
        assert!(xml.contains("<TotalCredit>963501.25</TotalCredit>"));
        // totais da f1: 578500,75 + IVA 80850,11 = 659350,86
        assert!(xml.contains("<TaxPayable>80850.11</TaxPayable>"));
        assert!(xml.contains("<NetTotal>578500.75</NetTotal>"));
        assert!(xml.contains("<GrossTotal>659350.86</GrossTotal>"));
        // linhas: quantidade, preço, valor e isenção
        assert!(xml.contains("<Quantity>1.5</Quantity>"));
        assert!(xml.contains("<UnitPrice>385000.50</UnitPrice>"));
        assert!(xml.contains("<CreditAmount>577500.75</CreditAmount>"));
        assert!(xml.contains("<TaxPercentage>14.00</TaxPercentage>"));
        assert!(xml.contains("<TaxExemptionCode>M00</TaxExemptionCode>"));
        // nota de crédito: débito na linha, referência e motivo escapado
        assert!(xml.contains("<DebitAmount>385000.50</DebitAmount>"));
        assert!(xml.contains("<Reference>FT FT2026A/2</Reference>"));
        assert!(xml.contains("<Reason>Erro &amp; &lt;teste&gt;</Reason>"));
        assert!(!xml.contains("<teste>"));

        // hash: a parte da assinatura do JWS guardado
        let jws: String = c.query_row("SELECT jws FROM documento WHERE id = ?1", params![f1], |r| r.get(0)).unwrap();
        let assinatura = jws.split('.').nth(2).unwrap();
        assert!(xml.contains(&format!("<Hash>{}</Hash>", assinatura)));
        assert!(xml.contains("<HashControl>1</HashControl>"));

        // recibos
        assert_eq!(g.recibos, 1);
        assert!(xml.contains("<PaymentRefNo>RG RG2026A/1</PaymentRefNo>"));
        assert!(xml.contains("<PaymentType>RG</PaymentType>"));
        assert!(xml.contains("<PaymentMechanism>TB</PaymentMechanism>"));
        assert!(xml.contains("<OriginatingON>FT FT2026A/1</OriginatingON>"));
        assert!(xml.contains("<Description>TB1</Description>"));
        assert!(xml.contains("<PaymentAmount>10.00</PaymentAmount>"));
        assert!(xml.contains("<TotalCredit>10.00</TotalCredit>"));

        // com tudo preenchido, só fica o aviso fixo de validação
        assert_eq!(g.avisos.len(), 1);
    }

    #[test]
    fn saft_avisa_do_que_falta() {
        let c = base(true);
        let (i, f) = ano_inteiro(&c);
        let g = gerar(&c, &i, &f, "0.0.1").unwrap();
        bem_formado(&g.xml).unwrap();
        assert_eq!(g.documentos, 0);
        assert_eq!(g.recibos, 0);
        assert!(g.xml.contains("<SoftwareValidationNumber>0</SoftwareValidationNumber>"));
        assert!(g.xml.contains("<ProductCompanyTaxID>0</ProductCompanyTaxID>"));
        assert!(g.xml.contains("<NumberOfEntries>0</NumberOfEntries>"));
        assert!(!g.xml.contains("<Payments>"));
        // certificação, produtor, sem movimento e validação
        assert_eq!(g.avisos.len(), 4);
    }

    #[test]
    fn saft_so_inclui_o_periodo_pedido() {
        let c = base(true);
        let d = hoje_t(&c);
        emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 1000)]).unwrap();
        // um período antigo: nada
        let g = gerar(&c, "2001-01-01", "2001-12-31", "0.0.1").unwrap();
        assert_eq!(g.documentos, 0);
        // período com a data de hoje: o documento
        let g = gerar(&c, &d, &d, "0.0.1").unwrap();
        assert_eq!(g.documentos, 1);
        bem_formado(&g.xml).unwrap();
    }

    #[test]
    fn saft_recusa_periodos_invalidos() {
        let c = base(true);
        assert!(gerar(&c, "2026-01-01", "2027-12-31", "x").is_err()); // dois anos
        assert!(gerar(&c, "2026-12-31", "2026-01-01", "x").is_err()); // invertido
        assert!(gerar(&c, "2026-13-01", "2026-12-31", "x").is_err()); // data inexistente
        assert!(gerar(&c, "", "", "x").is_err());
    }

    #[test]
    fn produtor_guarda_e_apaga() {
        let c = base(false);
        assert_eq!(produtor(&c).unwrap(), (None, None));
        guardar_produtor(&c, Some("Nome"), Some("5000000001")).unwrap();
        assert_eq!(produtor(&c).unwrap(), (Some("Nome".to_string()), Some("5000000001".to_string())));
        guardar_produtor(&c, Some("Outro"), None).unwrap();
        assert_eq!(produtor(&c).unwrap(), (Some("Outro".to_string()), None));
        guardar_produtor(&c, None, None).unwrap();
        assert_eq!(produtor(&c).unwrap(), (None, None));
    }
}

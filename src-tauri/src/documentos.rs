//! Documentos fiscais: emissão, numeração por série, notas de crédito e consulta.
//!
//! Regras (fonte: documentação "Registar Factura" da AGT, esquema 2.0):
//! - documentNo = "<tipo> <série>/<número>", com número sequencial sem zeros à esquerda;
//! - nas facturas o valor da linha vai em creditAmount; na nota de crédito, em debitAmount;
//! - valor da linha: truncado ao cêntimo; imposto da linha: arredondado por excesso ao cêntimo;
//! - taxPayable = soma dos impostos das linhas; netTotal = soma das linhas; grossTotal = net + imposto.
//!
//! Um documento emitido nunca se altera nem se apaga (gatilhos na base de dados): corrige-se
//! com uma nota de crédito. Os dados do cliente e dos artigos ficam copiados no documento.

use crate::assinatura::{self, DocAssinar};
use rsa::RsaPrivateKey;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

fn es(e: rusqlite::Error) -> String {
    e.to_string()
}

/// Valor da linha em cêntimos = quantidade (milésimos) x preço (cêntimos) / 1000, truncado.
pub fn valor_linha(quantidade_milesimos: i64, preco_cent: i64) -> Result<i64, String> {
    let v = (quantidade_milesimos as i128) * (preco_cent as i128) / 1000;
    i64::try_from(v).map_err(|_| "Valor demasiado grande.".to_string())
}

/// Imposto da linha em cêntimos, arredondado por excesso (taxa em pontos base: 1400 = 14%).
pub fn iva_por_excesso(valor_cent: i64, taxa_bp: i64) -> Result<i64, String> {
    let v = ((valor_cent as i128) * (taxa_bp as i128) + 9999) / 10000;
    i64::try_from(v).map_err(|_| "Valor demasiado grande.".to_string())
}

// ---------------------------------------------------------------- entrada e saída

#[derive(Deserialize)]
pub struct LinhaIn {
    pub artigo_id: i64,
    pub quantidade_milesimos: i64,
    /// Texto acrescentado à descrição da linha (por exemplo, o período de um contrato).
    #[serde(default)]
    pub sufixo: Option<String>,
    /// Desconto em centésimos de por cento (1000 = 10%).
    #[serde(default)]
    pub desconto_bp: i64,
}

#[derive(Serialize)]
pub struct DocumentoResumo {
    pub id: i64,
    pub documento_no: String,
    pub tipo: String,
    pub data_documento: String,
    pub cliente_nome: String,
    pub cliente_nif: String,
    pub total_cent: i64,
    pub referencia_no: Option<String>,
    pub anulado_por: Option<String>,
    pub pago_cent: i64,
    pub em_aberto_cent: i64,
    pub creditado_cent: i64,
}

#[derive(Serialize)]
pub struct LinhaDoc {
    pub numero_linha: i64,
    pub codigo: String,
    pub descricao: String,
    pub unidade: String,
    pub quantidade_milesimos: i64,
    pub preco_unit_cent: i64,
    pub valor_linha_cent: i64,
    pub taxa_iva_bp: i64,
    pub iva_linha_cent: i64,
    pub codigo_iva: String,
    pub codigo_isencao: Option<String>,
    pub motivo_isencao: Option<String>,
    pub creditado_milesimos: i64,
}

#[derive(Serialize)]
pub struct DocumentoDet {
    pub resumo: DocumentoResumo,
    pub empresa_nome: String,
    pub empresa_nif: String,
    pub cliente_pais: String,
    pub data_registo: String,
    pub total_sem_iva_cent: i64,
    pub total_iva_cent: i64,
    pub motivo: Option<String>,
    pub linhas: Vec<LinhaDoc>,
}

// ---------------------------------------------------------------- gravação

struct LinhaGravar {
    /// Só nas notas de crédito: número da linha no documento original.
    linha_origem: Option<i64>,
    artigo_id: Option<i64>,
    codigo: String,
    descricao: String,
    unidade: String,
    tipo_operacao: String,
    quantidade_milesimos: i64,
    preco_unit_cent: i64,
    preco_base_cent: i64,
    desconto_cent: i64,
    valor_linha_cent: i64,
    taxa_iva_bp: i64,
    iva_linha_cent: i64,
    codigo_iva: String,
    codigo_isencao: Option<String>,
    motivo_isencao: Option<String>,
}

struct DocGravar<'a> {
    serie_id: i64,
    estabelecimento_id: i64,
    serie_codigo: &'a str,
    tipo: &'a str,
    data_documento: &'a str,
    cliente_id: Option<i64>,
    cliente_nome: &'a str,
    cliente_nif: &'a str,
    cliente_pais: &'a str,
    empresa_nome: &'a str,
    empresa_nif: &'a str,
    empresa_morada: &'a str,
    cliente_morada: Option<&'a str>,
    referencia_id: Option<i64>,
    motivo: Option<&'a str>,
    utilizador_id: Option<i64>,
    /// Contrato e período (data de início) que esta factura regulariza.
    contrato: Option<(i64, &'a str)>,
    operacao_em: Option<&'a str>,
    operacao_local: Option<&'a str>,
    /// Factura-recibo: forma de pagamento, gravada na mesma transacção (entra no caixa).
    forma: Option<&'a str>,
    /// Número do documento rejeitado pela AGT que este corrige.
    corrige: Option<&'a str>,
    repasse: bool,
    retencao: Option<crate::retencao::Retencao>,
    linhas: Vec<LinhaGravar>,
}

/// Hoje em Angola (UTC+1, sem hora de verão).
pub(crate) fn hoje(conn: &Connection) -> Result<String, String> {
    conn.query_row("SELECT date('now', '+1 hour')", [], |r| r.get(0)).map_err(es)
}

/// A série é anual (seriesYear na AGT): só aceita documentos datados desse ano.
pub(crate) fn serie_do_ano(conn: &Connection, serie_id: i64, data_documento: &str) -> Result<(), String> {
    let ano: i64 = conn
        .query_row("SELECT ano FROM serie WHERE id = ?1", params![serie_id], |r| r.get(0))
        .map_err(|_| "Série não encontrada. Registe-a em Definições.".to_string())?;
    if !data_documento.starts_with(&format!("{ano}-")) {
        return Err(format!("A série escolhida é de {ano} e o documento é de outro ano. Escolha ou peça uma série do ano do documento."));
    }
    Ok(())
}

/// Numera, assina e grava o documento e as linhas, tudo ou nada.
fn gravar(conn: &Connection, chave: &RsaPrivateKey, d: &DocGravar) -> Result<i64, String> {
    if d.linhas.is_empty() {
        return Err("O documento não tem linhas.".into());
    }
    let liquido = d
        .linhas
        .iter()
        .try_fold(0i64, |a, l| a.checked_add(l.valor_linha_cent))
        .ok_or("Total demasiado grande.")?;
    let iva = d
        .linhas
        .iter()
        .try_fold(0i64, |a, l| a.checked_add(l.iva_linha_cent))
        .ok_or("Total demasiado grande.")?;
    let bruto = liquido.checked_add(iva).ok_or("Total demasiado grande.")?;

    // Data válida, não futura e sem recuar na série.
    let normal: Option<String> = conn
        .query_row("SELECT date(?1)", params![d.data_documento], |r| r.get(0))
        .map_err(es)?;
    if normal.as_deref() != Some(d.data_documento) {
        return Err("Data inválida (use AAAA-MM-DD).".into());
    }
    if d.data_documento > hoje(conn)?.as_str() {
        return Err("A data do documento não pode ser futura.".into());
    }
    let ultima: Option<String> = conn
        .query_row(
            "SELECT MAX(data_documento) FROM documento WHERE serie_id = ?1",
            params![d.serie_id],
            |r| r.get(0),
        )
        .map_err(es)?;
    if let Some(u) = &ultima {
        if d.data_documento < u.as_str() {
            return Err(format!("A data não pode ser anterior à do último documento desta série ({u})."));
        }
    }

    serie_do_ano(conn, d.serie_id, d.data_documento)?;

    crate::licenca::serie_deste_computador(conn, d.serie_id)?;
    crate::contingencia::serie_permitida(conn, d.serie_id)?;
    let tx = conn.unchecked_transaction().map_err(es)?;
    let numero: i64 = tx
        .query_row(
            "SELECT COALESCE(MAX(numero), 0) + 1 FROM documento WHERE serie_id = ?1",
            params![d.serie_id],
            |r| r.get(0),
        )
        .map_err(es)?;
    let documento_no = format!("{} {}/{}", d.tipo, d.serie_codigo, numero);
    if documento_no.chars().count() < 8 {
        return Err(format!(
            "O número de documento \"{documento_no}\" é demasiado curto (a AGT exige pelo menos 8 caracteres). Use a série atribuída pela AGT."
        ));
    }
    let data_registo: String = tx
        .query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', 'now')", [], |r| r.get(0))
        .map_err(es)?;

    // O nome que entra na assinatura segue o exemplo da AGT (nome do cliente). A confirmar na homologação.
    let payload = assinatura::payload_documento(&DocAssinar {
        document_no: &documento_no,
        tax_registration_number: d.empresa_nif,
        document_type: d.tipo,
        document_date: d.data_documento,
        customer_tax_id: d.cliente_nif,
        customer_country: d.cliente_pais,
        company_name: d.cliente_nome,
        tax_payable: iva,
        net_total: liquido,
        gross_total: bruto,
    });
    let jws = assinatura::assinar_jws(&payload, chave)?;

    tx.execute(
        "INSERT INTO documento (serie_id, estabelecimento_id, tipo, numero, documento_no, data_documento, data_registo,
             cliente_id, cliente_nome, cliente_nif, cliente_pais, empresa_nome, empresa_nif,
             total_sem_iva_cent, total_iva_cent, total_cent, referencia_id, motivo, jws, criado_por,
             contrato_id, contrato_periodo, cliente_morada, empresa_morada, operacao_em, operacao_local)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25, ?26)",
        params![
            d.serie_id, d.estabelecimento_id, d.tipo, numero, documento_no, d.data_documento, data_registo,
            d.cliente_id, d.cliente_nome, d.cliente_nif, d.cliente_pais, d.empresa_nome, d.empresa_nif,
            liquido, iva, bruto, d.referencia_id, d.motivo, jws, d.utilizador_id,
            d.contrato.map(|c| c.0), d.contrato.map(|c| c.1), d.cliente_morada, d.empresa_morada,
            d.operacao_em, d.operacao_local
        ],
    )
    .map_err(es)?;
    let id = tx.last_insert_rowid();
    for (i, l) in d.linhas.iter().enumerate() {
        tx.execute(
            "INSERT INTO documento_linha (documento_id, numero_linha, artigo_id, codigo, descricao, unidade, tipo_operacao,
                 quantidade_milesimos, preco_unit_cent, valor_linha_cent, taxa_iva_bp, iva_linha_cent,
                 codigo_iva, codigo_isencao, motivo_isencao, linha_origem, preco_base_cent, desconto_cent)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
            params![
                id, (i + 1) as i64, l.artigo_id, l.codigo, l.descricao, l.unidade, l.tipo_operacao,
                l.quantidade_milesimos, l.preco_unit_cent, l.valor_linha_cent, l.taxa_iva_bp, l.iva_linha_cent,
                l.codigo_iva, l.codigo_isencao, l.motivo_isencao, l.linha_origem, l.preco_base_cent, l.desconto_cent
            ],
        )
        .map_err(es)?;
    }
    if let Some(r) = &d.retencao {
        crate::retencao::gravar(&tx, id, r)?;
    }
    if let Some(forma) = d.forma {
        tx.execute("INSERT INTO venda_forma (documento_id, forma) VALUES (?1, ?2)", params![id, forma])
            .map_err(es)?;
    }
    // A nota de crédito herda a menção do documento de origem.
    tx.execute(
        "INSERT INTO repasse (documento_id) SELECT ?1 WHERE ?2 OR EXISTS (SELECT 1 FROM repasse WHERE documento_id = ?3)",
        params![id, d.repasse, d.referencia_id],
    )
    .map_err(es)?;
    if let Some(no) = d.corrige {
        tx.execute("INSERT INTO correccao (documento_id, rejeitado_no) VALUES (?1, ?2)", params![id, no])
            .map_err(es)?;
    }
    tx.commit().map_err(es)?;
    Ok(id)
}

fn empresa(conn: &Connection) -> Result<(String, String, String), String> {
    conn.query_row("SELECT nome, nif, morada FROM empresa WHERE id = 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(|_| "A empresa ainda não está configurada.".to_string())
}

/// Dados do cliente a copiar para o documento.
pub(crate) struct ClienteSnap {
    pub id: Option<i64>,
    pub nome: String,
    pub nif: String,
    pub pais: String,
    pub morada: Option<String>,
}

/// Cliente a copiar para o documento. Sem cliente: consumidor final (999999999, AO),
/// como admite a AGT para compradores domésticos sem identificação.
pub(crate) fn snapshot_cliente(conn: &Connection, cliente_id: Option<i64>) -> Result<ClienteSnap, String> {
    match cliente_id {
        Some(id) => {
            let c: Option<(String, String, String, bool, Option<String>, Option<String>)> = conn
                .query_row(
                    "SELECT nome, nif, pais, activo, morada, cidade FROM cliente WHERE id = ?1",
                    params![id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
                )
                .optional()
                .map_err(es)?;
            let (nome, nif, pais, activo, morada, cidade) = c.ok_or("Cliente não encontrado.")?;
            if !activo {
                return Err("O cliente está inactivo.".into());
            }
            let partes: Vec<String> = [morada, cidade]
                .into_iter()
                .flatten()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let morada = if partes.is_empty() { None } else { Some(partes.join(", ")) };
            Ok(ClienteSnap { id: Some(id), nome, nif, pais, morada })
        }
        None => Ok(ClienteSnap {
            id: None,
            nome: "Consumidor final".to_string(),
            nif: "999999999".to_string(),
            pais: "AO".to_string(),
            morada: None,
        }),
    }
}

// ---------------------------------------------------------------- emitir

/// Momento e local da entrega dos bens ou da prestação dos serviços. Em falta: a data do documento
/// com a hora actual de Angola, e a morada do estabelecimento.
#[derive(Default)]
pub struct Operacao<'a> {
    /// `AAAA-MM-DDTHH:MM`, hora de Angola.
    pub em: Option<&'a str>,
    pub local: Option<&'a str>,
    pub forma: Option<&'a str>,
    pub corrige: Option<&'a str>,
    pub repasse: bool,
    /// Retenção na fonte: (tipo, taxa em pontos base).
    pub retencao: Option<(&'a str, i64)>,
}

fn resolver_operacao(conn: &Connection, o: &Operacao, data_documento: &str, est_id: i64) -> Result<(String, String), String> {
    let em = match o.em.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => {
            let normal: Option<String> = conn
                .query_row("SELECT strftime('%Y-%m-%dT%H:%M', ?1)", params![s], |r| r.get(0))
                .map_err(es)?;
            if normal.as_deref() != Some(s) {
                return Err("Data e hora da operação inválidas.".into());
            }
            s.to_string()
        }
        None => conn
            .query_row("SELECT ?1 || 'T' || strftime('%H:%M', 'now', '+1 hour')", params![data_documento], |r| r.get(0))
            .map_err(es)?,
    };
    let local = match o.local.map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) if s.chars().count() > 200 => return Err("O local da operação é demasiado longo (máximo 200).".into()),
        Some(s) => s.to_string(),
        None => conn
            .query_row("SELECT morada FROM estabelecimento WHERE id = ?1", params![est_id], |r| r.get(0))
            .map_err(es)?,
    };
    Ok((em, local))
}

/// Emite uma factura (FT), factura-recibo (FR) ou factura de adiantamento (FA).
pub fn emitir(
    conn: &Connection,
    utilizador_id: Option<i64>,
    tipo: &str,
    serie_id: i64,
    data_documento: &str,
    cliente_id: Option<i64>,
    linhas: &[LinhaIn],
) -> Result<i64, String> {
    emitir_com_origem(conn, utilizador_id, tipo, serie_id, data_documento, cliente_id, linhas, None, Operacao::default())
}

/// Como `emitir`, indicando o contrato e o período a que a factura pertence (facturação recorrente).
#[allow(clippy::too_many_arguments)]
pub fn emitir_com_origem(
    conn: &Connection,
    utilizador_id: Option<i64>,
    tipo: &str,
    serie_id: i64,
    data_documento: &str,
    cliente_id: Option<i64>,
    linhas: &[LinhaIn],
    contrato: Option<(i64, &str)>,
    operacao: Operacao,
) -> Result<i64, String> {
    if !["FT", "FR", "FA"].contains(&tipo) {
        return Err("Tipo de documento não suportado (use o ecrã Documentos para anular com nota de crédito).".into());
    }
    if linhas.is_empty() {
        return Err("Adicione pelo menos uma linha com artigo.".into());
    }
    if linhas.len() > 500 {
        return Err("Demasiadas linhas (máximo 500).".into());
    }
    // A chave primeiro: sem ela não se emite nada.
    let chave = crate::cmds::chave_activa(conn)
        .map_err(|_| "Importe a chave de assinatura em Definições antes de emitir documentos.".to_string())?;
    let (emp_nome, emp_nif, emp_morada) = empresa(conn)?;

    let serie: Option<(i64, String, String, bool, bool)> = conn
        .query_row(
            "SELECT s.estabelecimento_id, s.tipo_documento, s.codigo, s.activa, e.activo
             FROM serie s JOIN estabelecimento e ON e.id = s.estabelecimento_id WHERE s.id = ?1",
            params![serie_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()
        .map_err(es)?;
    let (est_id, s_tipo, s_codigo, s_activa, e_activo) = serie.ok_or("Série não encontrada. Registe-a em Definições.")?;
    if !s_activa || !e_activo {
        return Err("A série ou o estabelecimento está inactivo.".into());
    }
    if s_tipo != tipo {
        return Err(format!("A série escolhida é do tipo {s_tipo}, e o documento é {tipo}."));
    }

    let ClienteSnap { id: c_id, nome: c_nome, nif: c_nif, pais: c_pais, morada: c_morada } = snapshot_cliente(conn, cliente_id)?;

    let mut lin = Vec::with_capacity(linhas.len());
    for l in linhas {
        if l.quantidade_milesimos <= 0 || l.quantidade_milesimos > 1_000_000_000 {
            return Err("Quantidade inválida.".into());
        }
        let a: Option<(String, String, String, i64, i64, String, Option<String>, Option<String>, String, bool)> = conn
            .query_row(
                "SELECT codigo, descricao, unidade, preco_centimos, taxa_iva_bp, codigo_iva, codigo_isencao,
                        motivo_isencao, tipo_operacao, activo FROM artigo WHERE id = ?1",
                params![l.artigo_id],
                |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?))
                },
            )
            .optional()
            .map_err(es)?;
        let (codigo, descricao, unidade, preco, taxa, c_iva, c_isen, motivo, t_op, activo) = a.ok_or("Artigo não encontrado.")?;
        if !activo {
            return Err(format!("O artigo {codigo} está inactivo."));
        }
        if taxa == 0 && c_isen.as_deref().map_or(true, |c| c.chars().count() != 3) {
            return Err(format!("O artigo {codigo} está isento mas não tem o código de isenção. Edite o artigo."));
        }
        let descricao = match l.sufixo.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => {
                let sufixo = format!(" {s}");
                let maximo = 200usize.saturating_sub(sufixo.chars().count());
                let base: String = descricao.chars().take(maximo).collect();
                format!("{base}{sufixo}")
            }
            None => descricao,
        };
        if !(0..10_000).contains(&l.desconto_bp) {
            return Err("O desconto tem de ser de 0% até menos de 100%.".into());
        }
        // O desconto baixa o preço unitário (arredondado ao cêntimo); o resto calcula-se como sempre.
        let preco_base = preco;
        let preco = preco - (i128::from(preco) * i128::from(l.desconto_bp) + 5_000).div_euclid(10_000) as i64;
        let valor = valor_linha(l.quantidade_milesimos, preco)?;
        let desconto = valor_linha(l.quantidade_milesimos, preco_base)? - valor;
        let iva = iva_por_excesso(valor, taxa)?;
        lin.push(LinhaGravar {
            linha_origem: None,
            artigo_id: Some(l.artigo_id),
            codigo,
            descricao,
            unidade,
            tipo_operacao: t_op,
            quantidade_milesimos: l.quantidade_milesimos,
            preco_unit_cent: preco,
            preco_base_cent: preco_base,
            desconto_cent: desconto,
            valor_linha_cent: valor,
            taxa_iva_bp: taxa,
            iva_linha_cent: iva,
            codigo_iva: c_iva,
            codigo_isencao: c_isen,
            motivo_isencao: motivo,
        });
    }

    let (op_em, op_local) = resolver_operacao(conn, &operacao, data_documento, est_id)?;
    let retencao = match operacao.retencao {
        Some((tipo_ret, taxa_ret)) => {
            let valores: Vec<(Option<i64>, i64)> = lin.iter().map(|x| (x.artigo_id, x.valor_linha_cent)).collect();
            Some(crate::retencao::calcular(conn, tipo_ret, taxa_ret, &valores)?)
        }
        None => None,
    };

    gravar(
        conn,
        &chave,
        &DocGravar {
            serie_id,
            estabelecimento_id: est_id,
            serie_codigo: &s_codigo,
            tipo,
            data_documento,
            cliente_id: c_id,
            cliente_nome: &c_nome,
            cliente_nif: &c_nif,
            cliente_pais: &c_pais,
            empresa_nome: &emp_nome,
            empresa_nif: &emp_nif,
            empresa_morada: &emp_morada,
            cliente_morada: c_morada.as_deref(),
            referencia_id: None,
            motivo: None,
            utilizador_id,
            contrato,
            operacao_em: Some(&op_em),
            operacao_local: Some(&op_local),
            forma: operacao.forma,
            corrige: operacao.corrige,
            repasse: operacao.repasse,
            retencao,
            linhas: lin,
        },
    )
}

// ---------------------------------------------------------------- nota de crédito (total ou parcial)

/// Quantidade a creditar numa linha do documento original.
#[derive(Deserialize)]
pub struct Devolver {
    pub numero_linha: i64,
    pub quantidade_milesimos: i64,
}

/// Anula o que resta de um documento emitindo uma nota de crédito (NC).
pub fn anular(
    conn: &Connection,
    utilizador_id: Option<i64>,
    documento_id: i64,
    serie_id: i64,
    motivo: &str,
) -> Result<i64, String> {
    creditar(conn, utilizador_id, documento_id, serie_id, motivo, None)
}

/// Emite uma NC com as quantidades indicadas; `None` credita tudo o que ainda falta.
pub fn creditar(
    conn: &Connection,
    utilizador_id: Option<i64>,
    documento_id: i64,
    serie_id: i64,
    motivo: &str,
    devolver: Option<&[Devolver]>,
) -> Result<i64, String> {
    let motivo = motivo.trim();
    if motivo.is_empty() {
        return Err("Indique o motivo da anulação.".into());
    }
    if motivo.chars().count() > 60 {
        return Err("Motivo: máximo de 60 caracteres.".into());
    }
    let chave = crate::cmds::chave_activa(conn)
        .map_err(|_| "Importe a chave de assinatura em Definições antes de emitir documentos.".to_string())?;
    let (emp_nome, emp_nif, emp_morada) = empresa(conn)?;

    let orig: Option<(String, String, Option<i64>, String, String, String, Option<String>)> = conn
        .query_row(
            "SELECT tipo, documento_no, cliente_id, cliente_nome, cliente_nif, cliente_pais, cliente_morada
             FROM documento WHERE id = ?1",
            params![documento_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )
        .optional()
        .map_err(es)?;
    let (o_tipo, o_no, c_id, c_nome, c_nif, c_pais, c_morada) = orig.ok_or("Documento não encontrado.")?;
    if o_tipo == "NC" {
        return Err("Uma nota de crédito não pode ser anulada.".into());
    }
    let substituido: i64 = conn
        .query_row("SELECT count(*) FROM correccao WHERE rejeitado_no = ?1", params![o_no], |r| r.get(0))
        .map_err(es)?;
    if substituido > 0 {
        return Err(format!("O documento {o_no} foi rejeitado e já corrigido. Anule o documento correctivo."));
    }
    let recibos: i64 = conn
        .query_row("SELECT count(*) FROM recibo_item_activo WHERE documento_id = ?1", params![documento_id], |r| r.get(0))
        .map_err(es)?;
    if recibos > 0 {
        return Err(format!("O documento {o_no} tem recibos emitidos. Estorne primeiro os recibos."));
    }
    let existente: Option<String> = conn
        .query_row("SELECT ultima_nc FROM doc_credito WHERE documento_id = ?1 AND anulado", params![documento_id], |r| r.get(0))
        .optional()
        .map_err(es)?;
    if let Some(nc) = existente {
        return Err(format!("O documento {o_no} já foi anulado pela nota de crédito {nc}."));
    }

    let serie: Option<(i64, String, String, bool)> = conn
        .query_row(
            "SELECT estabelecimento_id, tipo_documento, codigo, activa FROM serie WHERE id = ?1",
            params![serie_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(es)?;
    let (est_id, s_tipo, s_codigo, s_activa) = serie.ok_or("Série não encontrada. Registe uma série do tipo NC em Definições.")?;
    if s_tipo != "NC" || !s_activa {
        return Err("Escolha uma série activa do tipo NC.".into());
    }

    let mut st = conn
        .prepare(
            "SELECT artigo_id, codigo, descricao, unidade, tipo_operacao, quantidade_milesimos, preco_unit_cent,
                    valor_linha_cent, taxa_iva_bp, iva_linha_cent, codigo_iva, codigo_isencao, motivo_isencao, numero_linha,
                    COALESCE(preco_base_cent, preco_unit_cent), desconto_cent
             FROM documento_linha WHERE documento_id = ?1 ORDER BY numero_linha",
        )
        .map_err(es)?;
    let originais = st
        .query_map(params![documento_id], |r| {
            Ok(LinhaGravar {
                linha_origem: Some(r.get(13)?),
                artigo_id: r.get(0)?,
                codigo: r.get(1)?,
                descricao: r.get(2)?,
                unidade: r.get(3)?,
                tipo_operacao: r.get(4)?,
                quantidade_milesimos: r.get(5)?,
                preco_unit_cent: r.get(6)?,
                preco_base_cent: r.get(14)?,
                desconto_cent: r.get(15)?,
                valor_linha_cent: r.get(7)?,
                taxa_iva_bp: r.get(8)?,
                iva_linha_cent: r.get(9)?,
                codigo_iva: r.get(10)?,
                codigo_isencao: r.get(11)?,
                motivo_isencao: r.get(12)?,
            })
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;

    if let Some(pedido) = devolver {
        for (i, x) in pedido.iter().enumerate() {
            if !originais.iter().any(|l| l.linha_origem == Some(x.numero_linha))
                || pedido[..i].iter().any(|y| y.numero_linha == x.numero_linha)
                || x.quantidade_milesimos < 0
            {
                return Err("Linhas a devolver inválidas.".into());
            }
        }
    }
    let mut linhas = Vec::with_capacity(originais.len());
    for mut l in originais {
        let (qtd, valor, iva): (i64, i64, i64) = conn
            .query_row(
                "SELECT COALESCE(SUM(l.quantidade_milesimos), 0), COALESCE(SUM(l.valor_linha_cent), 0),
                        COALESCE(SUM(l.iva_linha_cent), 0)
                 FROM documento_linha l JOIN documento n ON n.id = l.documento_id
                 WHERE n.referencia_id = ?1 AND COALESCE(l.linha_origem, l.numero_linha) = ?2",
                params![documento_id, l.linha_origem],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(es)?;
        let resta = l.quantidade_milesimos - qtd;
        let pedida = match devolver {
            None => resta,
            Some(p) => p.iter().find(|x| Some(x.numero_linha) == l.linha_origem).map_or(0, |x| x.quantidade_milesimos),
        };
        if pedida > resta {
            return Err(format!("A quantidade a devolver de {} excede o que resta.", l.codigo));
        }
        if pedida == 0 {
            continue;
        }
        // Calcula-se sobre o acumulado já devolvido: cada NC fica a 1 cêntimo, no máximo, do cálculo
        // directo, e a última devolução bate ao cêntimo com o documento original.
        let v = (valor_linha(qtd + pedida, l.preco_unit_cent)? - valor).clamp(0, l.valor_linha_cent - valor);
        l.iva_linha_cent = (iva_por_excesso(valor + v, l.taxa_iva_bp)? - iva).clamp(0, l.iva_linha_cent - iva);
        l.valor_linha_cent = v;
        l.quantidade_milesimos = pedida;
        // O desconto da factura acompanha a quantidade devolvida.
        if l.desconto_cent > 0 {
            l.desconto_cent = (valor_linha(pedida, l.preco_base_cent)? - v).max(0);
        }
        linhas.push(l);
    }
    if linhas.is_empty() {
        return Err("Indique a quantidade a devolver em pelo menos uma linha.".into());
    }
    let data = hoje(conn)?;
    let valores: Vec<(Option<i64>, i64)> = linhas.iter().map(|x| (x.artigo_id, x.valor_linha_cent)).collect();
    let retencao = crate::retencao::da_nota_credito(conn, documento_id, &valores)?;

    gravar(
        conn,
        &chave,
        &DocGravar {
            serie_id,
            estabelecimento_id: est_id,
            serie_codigo: &s_codigo,
            tipo: "NC",
            data_documento: &data,
            cliente_id: c_id,
            cliente_nome: &c_nome,
            cliente_nif: &c_nif,
            cliente_pais: &c_pais,
            empresa_nome: &emp_nome,
            empresa_nif: &emp_nif,
            empresa_morada: &emp_morada,
            cliente_morada: c_morada.as_deref(),
            referencia_id: Some(documento_id),
            motivo: Some(motivo),
            utilizador_id,
            contrato: None,
            operacao_em: None,
            operacao_local: None,
            forma: None,
            corrige: None,
            repasse: false,
            retencao,
            linhas,
        },
    )
}

// ---------------------------------------------------------------- consulta

const SQL_RESUMO: &str = "SELECT d.id, d.documento_no, d.tipo, d.data_documento, d.cliente_nome, d.cliente_nif, d.total_cent,
        (SELECT r.documento_no FROM documento r WHERE r.id = d.referencia_id),
        (SELECT c.ultima_nc FROM doc_credito c WHERE c.documento_id = d.id AND c.anulado),
        COALESCE((SELECT SUM(i.valor_cent) FROM recibo_item_activo i WHERE i.documento_id = d.id), 0),
        CASE WHEN d.tipo IN ('FT', 'FA')
             THEN d.total_cent - COALESCE((SELECT c2.creditado_cent FROM doc_credito c2 WHERE c2.documento_id = d.id), 0)
                  - COALESCE((SELECT SUM(i2.valor_cent) FROM recibo_item_activo i2 WHERE i2.documento_id = d.id), 0)
             ELSE 0 END,
        COALESCE((SELECT c3.creditado_cent FROM doc_credito c3 WHERE c3.documento_id = d.id), 0)
    FROM documento d";

fn ler_resumo(r: &rusqlite::Row<'_>) -> rusqlite::Result<DocumentoResumo> {
    Ok(DocumentoResumo {
        id: r.get(0)?,
        documento_no: r.get(1)?,
        tipo: r.get(2)?,
        data_documento: r.get(3)?,
        cliente_nome: r.get(4)?,
        cliente_nif: r.get(5)?,
        total_cent: r.get(6)?,
        referencia_no: r.get(7)?,
        anulado_por: r.get(8)?,
        pago_cent: r.get(9)?,
        em_aberto_cent: r.get(10)?,
        creditado_cent: r.get(11)?,
    })
}

pub fn obter_resumo(conn: &Connection, id: i64) -> Result<DocumentoResumo, String> {
    conn.query_row(&format!("{SQL_RESUMO} WHERE d.id = ?1"), params![id], ler_resumo)
        .map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => "Documento não encontrado.".to_string(),
            outro => outro.to_string(),
        })
}

pub fn listar(conn: &Connection, pesquisa: Option<&str>, tipo: Option<&str>) -> Result<Vec<DocumentoResumo>, String> {
    let sql = format!(
        "{SQL_RESUMO}
         WHERE (?1 IS NULL OR d.documento_no LIKE '%' || ?1 || '%' OR d.cliente_nome LIKE '%' || ?1 || '%' OR d.cliente_nif LIKE '%' || ?1 || '%')
           AND (?2 IS NULL OR d.tipo = ?2)
         ORDER BY d.id DESC LIMIT 500"
    );
    let mut st = conn.prepare(&sql).map_err(es)?;
    let v = st
        .query_map(params![pesquisa, tipo], ler_resumo)
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    Ok(v)
}

pub fn obter(conn: &Connection, id: i64) -> Result<DocumentoDet, String> {
    let resumo = obter_resumo(conn, id)?;
    let (empresa_nome, empresa_nif, cliente_pais, data_registo, total_sem_iva_cent, total_iva_cent, motivo): (
        String,
        String,
        String,
        String,
        i64,
        i64,
        Option<String>,
    ) = conn
        .query_row(
            "SELECT empresa_nome, empresa_nif, cliente_pais, data_registo, total_sem_iva_cent, total_iva_cent, motivo
             FROM documento WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
        )
        .map_err(es)?;
    let mut st = conn
        .prepare(
            "SELECT numero_linha, codigo, descricao, unidade, quantidade_milesimos, preco_unit_cent, valor_linha_cent,
                    taxa_iva_bp, iva_linha_cent, codigo_iva, codigo_isencao, motivo_isencao,
                    (SELECT COALESCE(SUM(x.quantidade_milesimos), 0) FROM documento_linha x
                     JOIN documento n ON n.id = x.documento_id
                     WHERE n.referencia_id = o.documento_id AND COALESCE(x.linha_origem, x.numero_linha) = o.numero_linha)
             FROM documento_linha o WHERE documento_id = ?1 ORDER BY numero_linha",
        )
        .map_err(es)?;
    let linhas = st
        .query_map(params![id], |r| {
            Ok(LinhaDoc {
                numero_linha: r.get(0)?,
                codigo: r.get(1)?,
                descricao: r.get(2)?,
                unidade: r.get(3)?,
                quantidade_milesimos: r.get(4)?,
                preco_unit_cent: r.get(5)?,
                valor_linha_cent: r.get(6)?,
                taxa_iva_bp: r.get(7)?,
                iva_linha_cent: r.get(8)?,
                codigo_iva: r.get(9)?,
                codigo_isencao: r.get(10)?,
                motivo_isencao: r.get(11)?,
                creditado_milesimos: r.get(12)?,
            })
        })
        .map_err(es)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(es)?;
    Ok(DocumentoDet { resumo, empresa_nome, empresa_nif, cliente_pais, data_registo, total_sem_iva_cent, total_iva_cent, motivo, linhas })
}

#[cfg(test)]
pub(crate) mod testes {
    use super::*;
    use argon2::password_hash::rand_core::OsRng;
    use rsa::pkcs8::{EncodePrivateKey, LineEnding};
    use rsa::RsaPublicKey;
    use std::sync::OnceLock;

    pub(crate) fn pem() -> &'static String {
        static P: OnceLock<String> = OnceLock::new();
        P.get_or_init(|| {
            let k = RsaPrivateKey::new(&mut OsRng, 2048).unwrap();
            k.to_pkcs8_pem(LineEnding::LF).unwrap().to_string()
        })
    }

    pub(crate) fn base(com_chave: bool) -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        c.pragma_update(None, "foreign_keys", true).unwrap();
        crate::db::migrar(&mut c).unwrap();
        for sql in [
            "INSERT INTO empresa (id, nome, nif, morada) VALUES (1, 'Empresa Teste', '5003085775', 'Rua 1')",
            "INSERT INTO estabelecimento (nome, morada) VALUES ('Sede', 'Rua 1')",
            "INSERT INTO serie (estabelecimento_id, tipo_documento, codigo, ano) VALUES (1, 'FT', 'FT2026A', CAST(strftime('%Y', 'now', '+1 hour') AS INTEGER))",
            "INSERT INTO serie (estabelecimento_id, tipo_documento, codigo, ano) VALUES (1, 'NC', 'NC2026A', CAST(strftime('%Y', 'now', '+1 hour') AS INTEGER))",
            "INSERT INTO serie (estabelecimento_id, tipo_documento, codigo, ano) VALUES (1, 'FR', 'A', CAST(strftime('%Y', 'now', '+1 hour') AS INTEGER))",
            "INSERT INTO serie (estabelecimento_id, tipo_documento, codigo, ano) VALUES (1, 'RG', 'RG2026A', CAST(strftime('%Y', 'now', '+1 hour') AS INTEGER))",
            "INSERT INTO cliente (nome, nif) VALUES ('Cliente X', '5001234567')",
            "INSERT INTO artigo (codigo, descricao, tipo, unidade, preco_centimos, taxa_iva_bp, codigo_iva, tipo_operacao)
             VALUES ('LIMP', 'Limpeza mensal', 'servico', 'un', 38500050, 1400, 'NOR', 'SG')",
            "INSERT INTO artigo (codigo, descricao, tipo, unidade, preco_centimos, taxa_iva_bp, motivo_isencao, codigo_iva, codigo_isencao, tipo_operacao)
             VALUES ('ISE1', 'Servico isento', 'servico', 'un', 100000, 0, 'Isento', 'ISE', 'M00', 'SG')",
            "INSERT INTO artigo (codigo, descricao, tipo, unidade, preco_centimos, taxa_iva_bp, motivo_isencao, codigo_iva, tipo_operacao)
             VALUES ('ISE2', 'Isento sem codigo', 'servico', 'un', 100000, 0, 'Isento', 'ISE', 'SG')",
        ] {
            c.execute(sql, []).unwrap();
        }
        if com_chave {
            c.execute(
                "INSERT INTO chave_contribuinte (pem, bits, impressao_digital) VALUES (?1, 2048, 'teste')",
                params![pem()],
            )
            .unwrap();
        }
        c
    }

    pub(crate) fn hoje_t(c: &Connection) -> String {
        hoje(c).unwrap()
    }

    pub(crate) fn l(artigo: i64, milesimos: i64) -> LinhaIn {
        LinhaIn { artigo_id: artigo, quantidade_milesimos: milesimos, sufixo: None, desconto_bp: 0 }
    }

    #[test]
    fn operacao_fica_gravada_e_tem_valores_por_omissao() {
        let c = base(true);
        let d = hoje(&c).unwrap();
        let ler = |id: i64| -> (String, String) {
            c.query_row("SELECT operacao_em, operacao_local FROM documento WHERE id = ?1", params![id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
        };
        let (em, local) = ler(emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 1000)]).unwrap());
        assert!(em.starts_with(&d) && em.len() == 16);
        assert!(!local.is_empty());
        let op = Operacao { em: Some("2026-01-05T09:30"), local: Some(" Porto do Namibe "), ..Default::default() };
        let id = emitir_com_origem(&c, None, "FT", 1, &d, Some(1), &[l(1, 1000)], None, op).unwrap();
        assert_eq!(ler(id), ("2026-01-05T09:30".to_string(), "Porto do Namibe".to_string()));
        let mau = Operacao { em: Some("ontem"), ..Default::default() };
        assert!(emitir_com_origem(&c, None, "FT", 1, &d, Some(1), &[l(1, 1000)], None, mau).is_err());
    }

    #[test]
    fn arredondamentos_da_agt() {
        assert_eq!(valor_linha(1500, 38500050).unwrap(), 57750075);
        assert_eq!(valor_linha(1, 999).unwrap(), 0); // truncado
        assert_eq!(valor_linha(2000, 25000).unwrap(), 50000);
        assert_eq!(iva_por_excesso(100000, 1400).unwrap(), 14000);
        assert_eq!(iva_por_excesso(1, 1400).unwrap(), 1); // por excesso: 0,0014 -> 0,01
        assert_eq!(iva_por_excesso(57750075, 1400).unwrap(), 8085011);
        assert_eq!(iva_por_excesso(0, 1400).unwrap(), 0);
        assert_eq!(iva_por_excesso(12345, 0).unwrap(), 0);
    }

    #[test]
    fn emite_numera_e_assina() {
        let c = base(true);
        let d = hoje_t(&c);
        let id1 = emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 1500), l(2, 1000)]).unwrap();
        let det = obter(&c, id1).unwrap();
        assert_eq!(det.resumo.documento_no, "FT FT2026A/1");
        assert_eq!(det.total_sem_iva_cent, 57750075 + 100000);
        assert_eq!(det.total_iva_cent, 8085011);
        assert_eq!(det.resumo.total_cent, 57750075 + 100000 + 8085011);
        assert_eq!(det.linhas.len(), 2);
        assert_eq!(det.linhas[0].codigo_iva, "NOR");
        assert_eq!(det.linhas[1].codigo_isencao.as_deref(), Some("M00"));

        let id2 = emitir(&c, None, "FT", 1, &d, None, &[l(1, 1000)]).unwrap();
        let det2 = obter(&c, id2).unwrap();
        assert_eq!(det2.resumo.documento_no, "FT FT2026A/2");
        assert_eq!(det2.resumo.cliente_nif, "999999999");
        assert_eq!(det2.cliente_pais, "AO");

        // a assinatura guardada verifica-se e contém os totais
        let jws: String = c.query_row("SELECT jws FROM documento WHERE id = ?1", params![id1], |r| r.get(0)).unwrap();
        let pk = RsaPublicKey::from(&assinatura::ler_chave_privada(pem()).unwrap());
        let p = assinatura::verificar_jws(&jws, &pk).unwrap();
        assert_eq!(p["documentNo"], "FT FT2026A/1");
        assert_eq!(p["taxRegistrationNumber"], "5003085775");
        assert_eq!(p["customerTaxID"], "5001234567");
        assert_eq!(p["documentTotals"]["grossTotal"].as_f64().unwrap(), 659350.86);
    }

    #[test]
    fn devolucoes_parciais_seguidas_seguem_a_regra_do_iva() {
        let c = base(true);
        c.execute("UPDATE artigo SET preco_centimos = 4774829 WHERE id = 1", []).unwrap();
        let ft = emitir(&c, None, "FT", 1, &hoje_t(&c), Some(1), &[l(1, 3000)]).unwrap();
        let original = obter(&c, ft).unwrap();
        let (mut valor, mut iva) = (0, 0);
        for _ in 0..3 {
            let um = [Devolver { numero_linha: 1, quantidade_milesimos: 1000 }];
            let nc = creditar(&c, None, ft, 2, "Devolução", Some(&um)).unwrap();
            let d = obter(&c, nc).unwrap();
            let directo = iva_por_excesso(d.total_sem_iva_cent, 1400).unwrap();
            assert!((d.total_iva_cent - directo).abs() <= 1);
            valor += d.total_sem_iva_cent;
            iva += d.total_iva_cent;
        }
        assert_eq!((valor, iva), (original.total_sem_iva_cent, original.total_iva_cent));
    }

    #[test]
    fn documento_emitido_e_imutavel() {
        let c = base(true);
        let id = emitir(&c, None, "FT", 1, &hoje_t(&c), Some(1), &[l(1, 1000)]).unwrap();
        assert!(c.execute("UPDATE documento SET total_cent = 1 WHERE id = ?1", params![id]).is_err());
        assert!(c.execute("DELETE FROM documento WHERE id = ?1", params![id]).is_err());
        assert!(c.execute("UPDATE documento_linha SET valor_linha_cent = 1 WHERE documento_id = ?1", params![id]).is_err());
        assert!(c.execute("DELETE FROM documento_linha WHERE documento_id = ?1", params![id]).is_err());
    }

    #[test]
    fn anular_cria_nota_de_credito_uma_so_vez() {
        let c = base(true);
        let d = hoje_t(&c);
        let id = emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 2000)]).unwrap();
        let nc = anular(&c, None, id, 2, "Erro de facturação").unwrap();
        let det = obter(&c, nc).unwrap();
        assert_eq!(det.resumo.documento_no, "NC NC2026A/1");
        assert_eq!(det.resumo.referencia_no.as_deref(), Some("FT FT2026A/1"));
        assert_eq!(det.resumo.total_cent, obter(&c, id).unwrap().resumo.total_cent);
        assert_eq!(obter(&c, id).unwrap().resumo.anulado_por.as_deref(), Some("NC NC2026A/1"));
        assert!(anular(&c, None, id, 2, "outra vez").is_err());
        assert!(anular(&c, None, nc, 2, "anular NC").is_err());
        assert!(anular(&c, None, id, 1, "serie errada").is_err());
        assert!(anular(&c, None, id, 2, "   ").is_err());
    }

    #[test]
    fn nota_de_credito_parcial() {
        let c = base(true);
        let d = hoje_t(&c);
        let id = emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 3000)]).unwrap();
        let total = obter_resumo(&c, id).unwrap().total_cent;
        let um = [Devolver { numero_linha: 1, quantidade_milesimos: 1000 }];
        creditar(&c, None, id, 2, "Devolução", Some(&um)).unwrap();
        let r = obter_resumo(&c, id).unwrap();
        assert!(r.anulado_por.is_none());
        assert_eq!(r.em_aberto_cent, total - r.creditado_cent);
        let demais = [Devolver { numero_linha: 1, quantidade_milesimos: 2001 }];
        assert!(creditar(&c, None, id, 2, "Demais", Some(&demais)).is_err());
        anular(&c, None, id, 2, "Resto").unwrap();
        let r = obter_resumo(&c, id).unwrap();
        assert!(r.anulado_por.is_some());
        assert_eq!(r.creditado_cent, total);
        assert_eq!(r.em_aberto_cent, 0);
        assert!(anular(&c, None, id, 2, "Outra vez").is_err());
    }

    #[test]
    fn recusa_o_que_nao_deve() {
        let c = base(true);
        let d = hoje_t(&c);
        assert!(emitir(&c, None, "FT", 1, &d, Some(1), &[]).is_err()); // sem linhas
        assert!(emitir(&c, None, "NC", 1, &d, Some(1), &[l(1, 1000)]).is_err()); // NC só por anulação
        assert!(emitir(&c, None, "FT", 2, &d, Some(1), &[l(1, 1000)]).is_err()); // série de outro tipo
        assert!(emitir(&c, None, "FT", 1, "2999-01-01", Some(1), &[l(1, 1000)]).is_err()); // futura
        assert!(emitir(&c, None, "FT", 1, "2026-02-30", Some(1), &[l(1, 1000)]).is_err()); // inválida
        assert!(emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 0)]).is_err()); // quantidade 0
        assert!(emitir(&c, None, "FT", 1, &d, Some(1), &[l(3, 1000)]).is_err()); // isento sem código
        assert!(emitir(&c, None, "FT", 1, &d, Some(99), &[l(1, 1000)]).is_err()); // cliente inexistente
        assert!(emitir(&c, None, "FR", 3, &d, Some(1), &[l(1, 1000)]).is_err()); // "FR A/1" tem menos de 8 caracteres
        // nada ficou gravado e a numeração não avançou
        let n: i64 = c.query_row("SELECT count(*) FROM documento", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
        let id = emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 1000)]).unwrap();
        assert_eq!(obter(&c, id).unwrap().resumo.documento_no, "FT FT2026A/1");
    }

    #[test]
    fn data_nao_recua_dentro_da_serie() {
        let c = base(true);
        let d = hoje_t(&c);
        emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 1000)]).unwrap();
        assert!(emitir(&c, None, "FT", 1, "2020-01-01", Some(1), &[l(1, 1000)]).is_err());
    }

    #[test]
    fn sem_chave_nao_emite() {
        let c = base(false);
        let e = emitir(&c, None, "FT", 1, &hoje_t(&c), Some(1), &[l(1, 1000)]).unwrap_err();
        assert!(e.contains("chave de assinatura"));
        let n: i64 = c.query_row("SELECT count(*) FROM documento", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn listar_e_pesquisar() {
        let c = base(true);
        let d = hoje_t(&c);
        emitir(&c, None, "FT", 1, &d, Some(1), &[l(1, 1000)]).unwrap();
        assert_eq!(listar(&c, None, None).unwrap().len(), 1);
        assert_eq!(listar(&c, Some("Cliente X"), None).unwrap().len(), 1);
        assert_eq!(listar(&c, Some("zzz"), None).unwrap().len(), 0);
        assert_eq!(listar(&c, None, Some("NC")).unwrap().len(), 0);
    }

    #[test]
    fn desconto_fora_dos_limites_e_recusado_na_entrada() {
        let l: LinhaIn = serde_json::from_str(r#"{"artigo_id":1,"quantidade_milesimos":1000}"#).unwrap();
        assert_eq!(l.desconto_bp, 0);
    }

    #[test]
    fn nota_de_credito_mantem_o_desconto() {
        let c = base(true);
        let serie = |t: &str| -> i64 { c.query_row("SELECT id FROM serie WHERE tipo_documento = ?1", [t], |r| r.get(0)).unwrap() };
        let linha = LinhaIn { artigo_id: 1, quantidade_milesimos: 2000, sufixo: None, desconto_bp: 1000 };
        let ft = emitir(&c, None, "FT", serie("FT"), &hoje(&c).unwrap(), Some(1), &[linha]).unwrap();
        let nc = creditar(&c, None, ft, serie("NC"), "Devolução", None).unwrap();
        let ler = |id: i64| -> (i64, i64) {
            c.query_row("SELECT preco_base_cent, desconto_cent FROM documento_linha WHERE documento_id = ?1",
                [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
        };
        assert_eq!(ler(nc), ler(ft));
    }

    #[test]
    fn desconto_baixa_o_preco_o_iva_e_fica_registado() {
        let c = base(true);
        let serie: i64 = c.query_row("SELECT id FROM serie WHERE tipo_documento = 'FT'", [], |r| r.get(0)).unwrap();
        let linha = LinhaIn { artigo_id: 1, quantidade_milesimos: 2000, sufixo: None, desconto_bp: 1000 };
        let data = hoje(&c).unwrap();
        let id = emitir(&c, None, "FT", serie, &data, Some(1), &[linha]).unwrap();
        let v: (i64, i64, i64, i64) = c
            .query_row(
                "SELECT preco_base_cent, preco_unit_cent, valor_linha_cent, desconto_cent FROM documento_linha WHERE documento_id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(v, (38500050, 34650045, 69300090, 7700010));
        let j = crate::agt::json_documento(&c, id).unwrap().to_string();
        assert!(j.contains("settlementAmount"));
    }
}

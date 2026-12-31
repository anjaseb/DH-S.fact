//! Passo 11.1: envia a cópia só de leitura para o Supabase (função `sincronizar`).
use crate::cmds::{bloquear, exigir};
use crate::db::Guarda;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tauri::{Manager, State};

const LOTE: usize = 500;

const DOCUMENTOS: &str = "SELECT json_object('documento_no', d.documento_no, 'tipo', d.tipo,
    'estabelecimento', e.nome, 'data_documento', d.data_documento, 'cliente_nome', d.cliente_nome,
    'cliente_nif', d.cliente_nif, 'total_sem_iva_cent', CASE WHEN d.id IN (SELECT id FROM documento_substituido) THEN 0 ELSE d.total_sem_iva_cent END,
    'total_iva_cent', CASE WHEN d.id IN (SELECT id FROM documento_substituido) THEN 0 ELSE d.total_iva_cent END, 'total_cent', CASE WHEN d.id IN (SELECT id FROM documento_substituido) THEN 0 ELSE d.total_cent END,
    'em_aberto_cent', CASE WHEN d.tipo IN ('FT','FA') AND NOT (d.id IN (SELECT id FROM documento_substituido)) THEN MAX(0, d.total_cent
        - COALESCE((SELECT c.creditado_cent FROM doc_credito c WHERE c.documento_id = d.id), 0)
        - COALESCE((SELECT SUM(i.valor_cent) FROM recibo_item_activo i WHERE i.documento_id = d.id), 0)) ELSE 0 END,
    'referencia_no', (SELECT o.documento_no FROM documento o WHERE o.id = d.referencia_id))
    FROM documento d JOIN estabelecimento e ON e.id = d.estabelecimento_id ORDER BY d.id";
const RECIBOS: &str = "SELECT json_object('documento_no', documento_no, 'data_documento', data_documento,
    'cliente_nome', cliente_nome, 'total_cent', total_cent, 'forma_pagamento', forma_pagamento)
    FROM recibo ORDER BY id";
const ARTIGOS: &str = "SELECT json_object('codigo', codigo, 'descricao', descricao, 'tipo', tipo,
    'preco_cent', preco_centimos, 'stock_milesimos', stock_milesimos,
    'stock_minimo_milesimos', stock_minimo_milesimos,
    'activo', json(CASE WHEN activo = 1 THEN 'true' ELSE 'false' END))
    FROM artigo ORDER BY id";

fn linhas(c: &Connection, sql: &str) -> Result<Vec<Value>, String> {
    let mut st = c.prepare(sql).map_err(|e| e.to_string())?;
    let textos = st
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    textos.iter().map(|t| serde_json::from_str(t).map_err(|e| e.to_string())).collect()
}

/// Resumos a guardar depois de o servidor aceitar o envio: (chave local, SHA-256).
type Marcas = Vec<(String, String)>;

fn resumo_de(texto: &str) -> String {
    Sha256::digest(texto.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn mudou(c: &Connection, chave: &str, resumo: &str) -> Result<bool, String> {
    let antigo: Option<String> = c
        .query_row("SELECT resumo FROM envio_online WHERE chave = ?1", params![chave], |r| r.get(0))
        .optional()
        .map_err(|e| e.to_string())?;
    Ok(antigo.as_deref() != Some(resumo))
}

/// Deixa só os registos novos ou alterados (ou todos, num envio completo).
fn filtrar(c: &Connection, v: Vec<Value>, prefixo: &str, campo: &str, completo: bool, marcas: &mut Marcas) -> Result<Vec<Value>, String> {
    let mut fora = Vec::new();
    for x in v {
        let chave = format!("{prefixo}:{}", x[campo].as_str().unwrap_or_default());
        let resumo = resumo_de(&x.to_string());
        if completo || mudou(c, &chave, &resumo)? {
            marcas.push((chave, resumo));
            fora.push(x);
        }
    }
    Ok(fora)
}

fn marcar(c: &Connection, marcas: &Marcas) -> Result<(), String> {
    let t = c.unchecked_transaction().map_err(|e| e.to_string())?;
    for (chave, resumo) in marcas {
        t.execute("INSERT OR REPLACE INTO envio_online (chave, resumo) VALUES (?1, ?2)", params![chave, resumo])
            .map_err(|e| e.to_string())?;
    }
    t.commit().map_err(|e| e.to_string())
}

/// Se o endereço ou a chave da empresa mudarem, o servidor novo recebe tudo.
fn conferir_destino(c: &Connection, url: &str, chave: &str) -> Result<(), String> {
    let destino = resumo_de(&format!("{url}\n{chave}"));
    if mudou(c, "destino", &destino)? {
        c.execute("DELETE FROM envio_online", []).map_err(|e| e.to_string())?;
        marcar(c, &vec![("destino".to_string(), destino)])?;
    }
    Ok(())
}

/// Um corpo por lote de 500 registos de cada tipo. Sem alterações vai um corpo vazio,
/// para o servidor saber que os dados continuam actualizados.
fn lotes(c: &Connection, chave: &str, completo: bool, marcas: &mut Marcas) -> Result<Vec<String>, String> {
    let d = filtrar(c, linhas(c, DOCUMENTOS)?, "d", "documento_no", completo, marcas)?;
    let r = filtrar(c, linhas(c, RECIBOS)?, "r", "documento_no", completo, marcas)?;
    let a = filtrar(c, linhas(c, ARTIGOS)?, "a", "codigo", completo, marcas)?;
    let total = d.len().max(r.len()).max(a.len()).div_ceil(LOTE).max(1);
    let parte = |v: &[Value], i: usize| v.chunks(LOTE).nth(i).unwrap_or(&[]).to_vec();
    Ok((0..total)
        .map(|i| {
            json!({"p_chave": chave, "p_dados": {
                "documentos": parte(&d, i), "recibos": parte(&r, i), "artigos": parte(&a, i)}})
            .to_string()
        })
        .collect())
}

// Gestão: caixa e compras dos últimos 12 meses; todas as contas; lucro por mês e artigo.
const COMPRAS: &str = "SELECT json_object('data', c.data, 'fornecedor', f.nome, 'artigo', a.descricao,
    'factura', c.factura, 'quantidade_milesimos', c.quantidade_milesimos, 'custo_unit_cent', c.custo_unit_cent)
    FROM compra c JOIN fornecedor f ON f.id = c.fornecedor_id JOIN artigo a ON a.id = c.artigo_id
    WHERE c.data >= date('now', 'localtime', '-12 months') ORDER BY c.data DESC, c.id DESC";
// As mesmas origens do ecrã de caixa (ver caixa.rs).
const CAIXA: &str = "SELECT json_object('momento', datetime(t.momento), 'utilizador', u.nome,
    'descricao', t.descricao, 'valor_cent', t.valor_cent) FROM (
      SELECT momento, utilizador_id, descricao, valor_cent FROM movimento_caixa
      UNION ALL
      SELECT datetime(d.data_registo, 'localtime'), d.criado_por, 'Venda ' || d.documento_no,
                    d.total_cent - COALESCE((SELECT valor_cent FROM documento_retencao WHERE documento_id = d.id), 0)
      FROM documento d JOIN venda_forma v ON v.documento_id = d.id WHERE v.forma = 'Numerário'
      AND NOT EXISTS (SELECT 1 FROM correccao c JOIN documento o ON o.documento_no = c.rejeitado_no
                    JOIN venda_forma f ON f.documento_id = o.id WHERE c.documento_id = d.id AND f.forma = 'Numerário')
      UNION ALL
      SELECT datetime(n.data_registo, 'localtime'), COALESCE(n.criado_por, d.criado_por), 'Devolução ' || n.documento_no,
                    -(n.total_cent - COALESCE((SELECT valor_cent FROM documento_retencao WHERE documento_id = n.id), 0))
      FROM documento n JOIN documento d ON d.id = n.referencia_id JOIN venda_forma v ON v.documento_id = d.id
      WHERE n.tipo = 'NC' AND v.forma = 'Numerário'
      UNION ALL
      SELECT datetime(data_registo, 'localtime'), criado_por, 'Recibo ' || documento_no, total_cent - COALESCE((SELECT retido_cent + cativo_cent FROM recibo_retencao WHERE recibo_id = recibo.id), 0)
      FROM recibo WHERE forma_pagamento = 'Numerário'
UNION ALL
      SELECT datetime(e.registado_em, 'localtime'), r.criado_por, 'Estorno ' || r.documento_no, -(r.total_cent - COALESCE((SELECT retido_cent + cativo_cent FROM recibo_retencao WHERE recibo_id = r.id), 0))
      FROM estorno e JOIN recibo r ON r.id = e.recibo_id WHERE r.forma_pagamento = 'Numerário'
    ) t JOIN utilizador u ON u.id = t.utilizador_id
    WHERE date(t.momento) >= date('now', 'localtime', '-12 months') ORDER BY t.momento DESC";
const FECHOS: &str = "SELECT json_object('momento', f.momento, 'utilizador', u.nome,
    'esperado_cent', f.esperado_cent, 'contado_cent', f.contado_cent)
    FROM fecho_caixa f JOIN utilizador u ON u.id = f.utilizador_id ORDER BY f.id DESC";
const CONTAS: &str = "SELECT json_object('fornecedor', f.nome, 'descricao', c.descricao,
    'valor_cent', c.valor_cent, 'vence', c.vence, 'pago_em', c.pago_em)
    FROM conta_pagar c JOIN fornecedor f ON f.id = c.fornecedor_id ORDER BY c.pago_em IS NOT NULL, c.vence";
const ESTORNOS: &str = "SELECT json_object('data', date(e.registado_em, '+1 hour'), 'recibo', r.documento_no,
    'cliente', r.cliente_nome, 'valor_cent', r.total_cent, 'motivo', e.motivo)
    FROM estorno e JOIN recibo r ON r.id = e.recibo_id ORDER BY e.registado_em DESC";
const LUCRO: &str = "SELECT json_object('mes', substr(d.data_documento, 1, 7), 'artigo', l.codigo || ' · ' || l.descricao,
    'vendas_cent', SUM(CASE d.tipo WHEN 'NC' THEN -l.valor_linha_cent ELSE l.valor_linha_cent END),
    'custo_cent', SUM(CASE d.tipo WHEN 'NC' THEN -1 ELSE 1 END
        * CAST(ROUND(l.quantidade_milesimos * c.custo_unit_cent / 1000.0) AS INTEGER)))
    FROM documento_linha l JOIN documento d ON d.id = l.documento_id JOIN linha_custo c ON c.linha_id = l.id
    WHERE d.id NOT IN (SELECT id FROM documento_substituido)
    GROUP BY substr(d.data_documento, 1, 7), l.codigo, l.descricao ORDER BY substr(d.data_documento, 1, 7) DESC";

fn gestao(c: &Connection, chave: &str) -> Result<String, String> {
    Ok(json!({"p_chave": chave, "p_dados": {
        "compras": linhas(c, COMPRAS)?, "caixa": linhas(c, CAIXA)?, "fechos": linhas(c, FECHOS)?,
        "contas": linhas(c, CONTAS)?, "estornos": linhas(c, ESTORNOS)?, "lucro": linhas(c, LUCRO)?}})
    .to_string())
}

fn ler(c: &Connection, chave: &str) -> Result<String, String> {
    c.query_row("SELECT valor FROM configuracao WHERE chave = ?1", params![chave], |r| r.get(0))
        .optional()
        .map(|v| v.unwrap_or_default())
        .map_err(|e| e.to_string())
}

fn gravar(c: &Connection, chave: &str, valor: &str) -> Result<(), String> {
    c.execute(
        "INSERT INTO configuracao (chave, valor) VALUES (?1, ?2)
         ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor",
        params![chave, valor],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

#[derive(Serialize)]
pub struct EstadoOnline {
    url: String,
    publica: String,
    tem_chave: bool,
    ultimo: String,
    auto: bool,
    erro: String,
}

#[tauri::command]
pub fn estado_online(estado: State<'_, Guarda>) -> Result<EstadoOnline, String> {
    let g = bloquear(&estado)?;
    let c = exigir(&g, true)?;
    Ok(EstadoOnline {
        url: ler(c, "online_url")?,
        publica: ler(c, "online_publica")?,
        tem_chave: !ler(c, "online_chave")?.is_empty(),
        ultimo: ler(c, "online_ultimo")?,
        auto: ler(c, "online_auto")? != "0",
        erro: ler(c, "online_erro")?,
    })
}

#[tauri::command]
pub fn guardar_online(estado: State<'_, Guarda>, url: String, publica: String, chave: String, auto: bool) -> Result<(), String> {
    crate::modo::so_no_real()?;
    let url = url.trim().trim_end_matches('/');
    if !url.starts_with("https://") {
        return Err("O endereço tem de começar por https://".into());
    }
    let g = bloquear(&estado)?;
    let c = exigir(&g, true)?;
    gravar(c, "online_url", url)?;
    gravar(c, "online_auto", if auto { "1" } else { "0" })?;
    gravar(c, "online_publica", publica.trim())?;
    // Campo vazio: mantém a chave já guardada.
    if !chave.trim().is_empty() {
        gravar(c, "online_chave", chave.trim())?;
    }
    Ok(())
}

// Numa linha à parte: o cliente "blocking" não pode correr dentro do executor assíncrono.
fn enviar(url: String, publica: String, corpos: Vec<String>, gestao: Option<String>) -> Result<(), String> {
    std::thread::spawn(move || -> Result<(), String> {
        let cliente = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .map_err(|e| e.to_string())?;
        let pedidos = corpos.into_iter().map(|c| ("sincronizar", c)).chain(gestao.map(|g| ("sincronizar_gestao", g)));
        for (funcao, corpo) in pedidos {
            let r = cliente
                .post(format!("{url}/rest/v1/rpc/{funcao}"))
                .header("apikey", &publica)
                .header("Content-Type", "application/json")
                .body(corpo)
                .send()
                .map_err(|e| format!("Sem ligação ao servidor: {e}"))?;
            if !r.status().is_success() {
                let estado = r.status().as_u16();
                let texto: String = r.text().unwrap_or_default().chars().take(300).collect();
                return Err(format!("O servidor recusou o envio ({estado}): {texto}"));
            }
        }
        Ok(())
    })
    .join()
    .map_err(|_| "Erro interno no envio.".to_string())?
}

// Um envio de cada vez, para um envio antigo nunca passar por cima de um mais recente.
static ENVIO: std::sync::Mutex<()> = std::sync::Mutex::new(());
const INTERVALO: std::time::Duration = std::time::Duration::from_secs(10 * 60);

/// Envia os dados. No automático não é preciso sessão e não se envia se estiver desligado.
fn executar(estado: &Guarda, automatico: bool) -> Result<(), String> {
    crate::modo::so_no_real()?;
    let _vez = ENVIO.lock().map_err(|_| "Erro interno no envio.".to_string())?;
    // A base fica livre enquanto se envia.
    let (url, publica, corpos, resumo, marcas, quando) = {
        let g = bloquear(estado)?;
        let c = if automatico {
            g.conn.as_ref().ok_or("Base de dados indisponível.")?
        } else {
            exigir(&g, true)?
        };
        let (url, publica, chave) = (ler(c, "online_url")?, ler(c, "online_publica")?, ler(c, "online_chave")?);
        let configurado = !url.is_empty() && !publica.is_empty() && !chave.is_empty();
        if automatico && (!configurado || ler(c, "online_auto")? == "0") {
            return Ok(());
        }
        if !configurado {
            return Err("Preencha e guarde o endereço e as duas chaves.".into());
        }
        let quando: String = c
            .query_row("SELECT datetime('now', '+1 hour')", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        conferir_destino(c, &url, &chave)?;
        // "Enviar agora" manda tudo; o automático só o que mudou.
        let mut marcas = Marcas::new();
        let corpos = lotes(c, &chave, !automatico, &mut marcas)?;
        // O resumo de gestão é substituído por inteiro no servidor: vai todo ou não vai.
        let corpo = gestao(c, &chave)?;
        let resumo = resumo_de(&corpo);
        let vai = !automatico || mudou(c, "gestao", &resumo)?;
        if vai {
            marcas.push(("gestao".to_string(), resumo));
        }
        (url, publica, corpos, vai.then_some(corpo), marcas, quando)
    };
    let resultado = enviar(url, publica, corpos, resumo);
    let g = bloquear(estado)?;
    let c = g.conn.as_ref().ok_or("Base de dados indisponível.")?;
    match &resultado {
        Ok(()) => {
            marcar(c, &marcas)?;
            gravar(c, "online_ultimo", &quando)?;
            gravar(c, "online_erro", "")?;
        }
        Err(e) => gravar(c, "online_erro", e)?,
    }
    resultado
}

#[tauri::command(async)]
pub fn sincronizar_online(estado: State<'_, Guarda>) -> Result<(), String> {
    executar(&estado, false)
}

/// Envia um minuto depois de abrir e depois de 10 em 10 minutos, com o programa aberto.
pub fn iniciar_envio_automatico(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(60));
        loop {
            // A falha fica registada em "online_erro" e tenta-se de novo no próximo intervalo.
            let _ = executar(&app.state::<Guarda>(), true);
            std::thread::sleep(INTERVALO);
        }
    });
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn so_envia_o_que_mudou() {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::migrar(&mut c).unwrap();
        let v = vec![json!({"codigo": "A1", "preco_cent": 100})];
        let mut m = Marcas::new();
        assert_eq!(filtrar(&c, v.clone(), "a", "codigo", false, &mut m).unwrap().len(), 1);
        marcar(&c, &m).unwrap();
        assert!(filtrar(&c, v.clone(), "a", "codigo", false, &mut m).unwrap().is_empty());
        assert_eq!(filtrar(&c, v, "a", "codigo", true, &mut m).unwrap().len(), 1);
    }

    #[test]
    fn consultas_validas_numa_base_nova() {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::migrar(&mut c).unwrap();
        let mut m = Marcas::new();
        assert_eq!(lotes(&c, "x", false, &mut m).unwrap().len(), 1);
        gestao(&c, "x").unwrap();
    }
}

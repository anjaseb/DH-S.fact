//! Serviços `consultarFactura` e `validarDocumento` da AGT.
//!
//! A CONFIRMAR na homologação (a documentação não é coerente):
//! - consultarFactura: o exemplo do pedido usa `invoiceNo`; a tabela e o payload assinado usam
//!   `documentNo`. Segue-se `documentNo`;
//! - validarDocumento: a tabela assina taxRegistrationNumber e documentNo; o bloco "Payload
//!   assinatura" inclui também a acção e a dedução. Segue-se o bloco.

use crate::agt::{self, Transporte};
use crate::assinatura;
use crate::cmds::{bloquear, exigir};
use crate::db::Guarda;
use serde_json::{json, Map, Value};
use tauri::State;

fn numero(documento_no: &str) -> Result<String, String> {
    let n = documento_no.trim();
    if n.is_empty() || n.chars().count() > 60 || n.chars().any(|c| c.is_control()) {
        return Err("Indique o número do documento (até 60 caracteres).".into());
    }
    Ok(n.to_string())
}

/// Percentagem (0 a 100) ou valor, com ponto decimal e no máximo duas casas.
fn decimal(texto: &str) -> Result<String, String> {
    let t = texto.trim().replace(',', ".");
    let (inteiro, casas) = t.split_once('.').unwrap_or((t.as_str(), "0"));
    let algarismos = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    if t.len() > 18 || !algarismos(inteiro) || !algarismos(casas) || casas.len() > 2 {
        return Err("Valor inválido (ex.: 72,5).".into());
    }
    Ok(t)
}

/// Junta ao pedido os campos comuns e devolve (endereço, corpo, transporte).
fn preparar(
    estado: &State<'_, Guarda>,
    servico: &str,
    campos: Map<String, Value>,
) -> Result<(String, String, agt::Http), String> {
    let g = bloquear(estado)?;
    let conn = exigir(&g, true)?;
    let (base, nif, software, agora, chave) = agt::contexto_dados(conn, env!("CARGO_PKG_VERSION"))?;
    let mut assinado = Map::new();
    assinado.insert("taxRegistrationNumber".into(), Value::from(nif.clone()));
    assinado.extend(campos.clone());
    let jws = assinatura::assinar_jws(&Value::Object(assinado), &chave)?;
    let mut pedido = json!({
        "schemaVersion": agt::ESQUEMA,
        "submissionUUID": agt::uuid_v4(),
        "taxRegistrationNumber": nif,
        "submissionTimeStamp": agora,
        "softwareInfo": software,
        "jwsSignature": jws
    });
    for (chave_campo, valor) in campos {
        pedido[chave_campo.as_str()] = valor;
    }
    let (utilizador, senha) = agt::credenciais(conn)?;
    Ok((format!("{base}/{servico}"), pedido.to_string(), agt::Http::novo(utilizador, senha)))
}

/// Devolve a resposta da AGT formatada; um código HTTP de erro vira mensagem de erro.
fn enviar((url, corpo, http): (String, String, agt::Http)) -> Result<String, String> {
    let r = http.post(&url, &corpo)?;
    let texto = serde_json::from_str::<Value>(&r.corpo)
        .ok()
        .and_then(|v| serde_json::to_string_pretty(&v).ok())
        .unwrap_or_else(|| r.corpo.clone());
    let texto: String = texto.chars().take(20_000).collect();
    if (200..=299).contains(&r.estado) {
        Ok(texto)
    } else {
        Err(format!("A AGT respondeu {}. {}", r.estado, texto.chars().take(400).collect::<String>()))
    }
}

#[tauri::command(async)]
pub fn consultar_factura_agt(estado: State<'_, Guarda>, documento_no: String) -> Result<String, String> {
    crate::modo::so_no_real()?;
    let _livre = agt::EmCurso::tentar()?;
    let mut campos = Map::new();
    campos.insert("documentNo".into(), Value::from(numero(&documento_no)?));
    enviar(preparar(&estado, "consultarFactura", campos)?)
}

/// Confirma ("C") ou rejeita ("R") uma factura em que a empresa é o adquirente.
#[tauri::command(async)]
pub fn validar_documento_agt(
    estado: State<'_, Guarda>,
    documento_no: String,
    accao: String,
    percentagem: Option<String>,
    nao_dedutivel: Option<String>,
) -> Result<String, String> {
    crate::modo::so_no_real()?;
    let _livre = agt::EmCurso::tentar()?;
    if accao != "C" && accao != "R" {
        return Err("Escolha confirmar ou rejeitar.".into());
    }
    let percentagem = percentagem.filter(|s| !s.trim().is_empty());
    let nao_dedutivel = nao_dedutivel.filter(|s| !s.trim().is_empty());
    if percentagem.is_some() && nao_dedutivel.is_some() {
        return Err("Preencha só a percentagem dedutível ou o valor não dedutível.".into());
    }
    let mut campos = Map::new();
    campos.insert("documentNo".into(), Value::from(numero(&documento_no)?));
    campos.insert("action".into(), Value::from(accao.clone()));
    if accao == "C" {
        if let Some(p) = percentagem {
            let p = decimal(&p)?;
            if p.parse::<f64>().map_or(true, |v| v > 100.0) {
                return Err("A percentagem não pode passar de 100.".into());
            }
            campos.insert("deductibleVATPercentage".into(), Value::from(p));
        }
        if let Some(v) = nao_dedutivel {
            campos.insert("nonDeductibleAmount".into(), Value::from(decimal(&v)?));
        }
    }
    enviar(preparar(&estado, "validarDocumento", campos)?)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn valida_numeros() {
        assert_eq!(decimal(" 72,5 ").unwrap(), "72.5");
        assert!(decimal("-1").is_err());
        assert!(decimal("1.234").is_err());
        assert!(numero("  ").is_err());
    }
}

//! Assinaturas digitais JWS (RS256) da facturação electrónica da AGT.
//!
//! Fonte: documentação oficial da AGT, "Estrutura das Assinaturas Digitais (JWS)" e
//! "Registar Factura". Resumo do que implementa:
//! - algoritmo RS256 (RSA PKCS#1 v1.5 + SHA-256), chave de pelo menos 2048 bits;
//! - JWS compacto: base64url(cabeçalho) "." base64url(payload) "." base64url(assinatura),
//!   Base64URL sem padding "=";
//! - o payload é o objecto JSON completo, compacto (sem espaços nem quebras de linha);
//! - jwsDocumentSignature: documentNo, taxRegistrationNumber, documentType, documentDate,
//!   customerTaxID, customerCountry, companyName e documentTotals.
//!
//! PONTOS A CONFIRMAR NA HOMOLOGAÇÃO (a documentação não é totalmente coerente):
//! - o cabeçalho: os exemplos oficiais da AGT (jwsSoftwareSignature e jwsDocumentSignature) mostram
//!   {"typ":"JOSE","alg":"RS256"}, e é o que se usa. Está num único sítio (CABECALHO);
//! - o exemplo de jwsDocumentSignature não inclui documentTotals, mas o texto manda incluir.

use base64::{
    engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD},
    Engine,
};
use rsa::{
    pkcs1::DecodeRsaPrivateKey,
    pkcs1v15::{Signature, SigningKey, VerifyingKey},
    pkcs8::{DecodePrivateKey, EncodePublicKey, LineEnding},
    signature::{SignatureEncoding, Signer, Verifier},
    traits::PublicKeyParts,
    RsaPrivateKey, RsaPublicKey,
};
use serde_json::{Map, Number, Value};
use sha2::{Digest, Sha256};

/// Cabeçalho JWS, exactamente como é codificado.
pub const CABECALHO: &str = r#"{"typ":"JOSE","alg":"RS256"}"#;
pub const BITS_MINIMOS: usize = 2048;

// ---------------------------------------------------------------- chaves

/// Lê uma chave privada RSA em PEM (PKCS#8 "BEGIN PRIVATE KEY" ou PKCS#1 "BEGIN RSA PRIVATE KEY"),
/// ou só o texto Base64 da chave (PKCS#8 ou PKCS#1), sem as linhas BEGIN e END.
pub fn ler_chave_privada(pem: &str) -> Result<RsaPrivateKey, String> {
    let pem = pem.trim();
    if pem.contains("ENCRYPTED") {
        return Err("Chaves protegidas por senha ainda não são suportadas.".into());
    }
    let chave = if pem.contains("BEGIN RSA PRIVATE KEY") {
        RsaPrivateKey::from_pkcs1_pem(pem).map_err(|_| "Chave PEM inválida (PKCS#1).".to_string())?
    } else if pem.contains("BEGIN PRIVATE KEY") {
        RsaPrivateKey::from_pkcs8_pem(pem).map_err(|_| "Chave PEM inválida (PKCS#8). Confirme que é uma chave RSA.".to_string())?
    } else {
        ler_base64(pem)?
    };
    let n_bits = bits(&chave);
    if n_bits < BITS_MINIMOS {
        return Err(format!("A chave tem {n_bits} bits; o mínimo exigido é {BITS_MINIMOS}."));
    }
    Ok(chave)
}

/// Chave colada sem cabeçalho: Base64 do DER, com ou sem quebras de linha.
fn ler_base64(texto: &str) -> Result<RsaPrivateKey, String> {
    const ERRO: &str = "Formato não reconhecido. Cole a chave privada tal como está no Portal do Contribuinte (com ou sem a linha -----BEGIN PRIVATE KEY-----).";
    let limpo: String = texto.chars().filter(|c| !c.is_whitespace()).collect();
    let der = STANDARD_NO_PAD.decode(limpo.trim_end_matches('=')).map_err(|_| ERRO.to_string())?;
    RsaPrivateKey::from_pkcs8_der(&der)
        .ok()
        .or_else(|| RsaPrivateKey::from_pkcs1_der(&der).ok())
        .ok_or_else(|| ERRO.to_string())
}

pub fn bits(chave: &RsaPrivateKey) -> usize {
    chave.size() * 8
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

/// SHA-256 da chave pública (DER), em hexadecimal: serve para confirmar qual é a chave.
pub fn impressao_digital(publica: &RsaPublicKey) -> Result<String, String> {
    let der = publica.to_public_key_der().map_err(|e| e.to_string())?;
    Ok(hex(&Sha256::digest(der.as_bytes())))
}

pub fn chave_publica_pem(publica: &RsaPublicKey) -> Result<String, String> {
    publica.to_public_key_pem(LineEnding::LF).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- JSON canónico e JWS

/// JSON compacto: sem espaços, sem quebras de linha, aspas duplas. A ordem dos campos é a de inserção.
pub fn canonico(valor: &Value) -> Result<String, String> {
    serde_json::to_string(valor).map_err(|e| e.to_string())
}

/// Assina o objecto completo e devolve o JWS compacto.
pub fn assinar_jws(payload: &Value, chave: &RsaPrivateKey) -> Result<String, String> {
    let corpo = canonico(payload)?;
    let entrada = format!("{}.{}", URL_SAFE_NO_PAD.encode(CABECALHO), URL_SAFE_NO_PAD.encode(corpo));
    let assinatura = SigningKey::<Sha256>::new(chave.clone()).sign(entrada.as_bytes());
    Ok(format!("{}.{}", entrada, URL_SAFE_NO_PAD.encode(assinatura.to_bytes())))
}

/// Verifica a assinatura de um JWS compacto e devolve o payload.
pub fn verificar_jws(jws: &str, publica: &RsaPublicKey) -> Result<Value, String> {
    let partes: Vec<&str> = jws.split('.').collect();
    if partes.len() != 3 {
        return Err("JWS inválido: esperam-se 3 partes.".into());
    }
    let cab = URL_SAFE_NO_PAD.decode(partes[0]).map_err(|_| "Cabeçalho inválido.".to_string())?;
    let cab: Value = serde_json::from_slice(&cab).map_err(|_| "Cabeçalho inválido.".to_string())?;
    if cab.get("alg").and_then(Value::as_str) != Some("RS256") {
        return Err("Algoritmo não suportado (só RS256).".into());
    }
    let bytes = URL_SAFE_NO_PAD.decode(partes[2]).map_err(|_| "Assinatura inválida.".to_string())?;
    let assinatura = Signature::try_from(bytes.as_slice()).map_err(|_| "Assinatura inválida.".to_string())?;
    VerifyingKey::<Sha256>::new(publica.clone())
        .verify(format!("{}.{}", partes[0], partes[1]).as_bytes(), &assinatura)
        .map_err(|_| "Assinatura inválida.".to_string())?;
    let corpo = URL_SAFE_NO_PAD.decode(partes[1]).map_err(|_| "Payload inválido.".to_string())?;
    serde_json::from_slice(&corpo).map_err(|_| "Payload inválido.".to_string())
}

// ---------------------------------------------------------------- payloads

/// Valor monetário em cêntimos -> número JSON (inteiro se não houver cêntimos).
pub(crate) fn valor(centimos: i64) -> Value {
    if centimos % 100 == 0 {
        Value::from(centimos / 100)
    } else {
        Value::Number(Number::from_f64(centimos as f64 / 100.0).expect("valor finito"))
    }
}

/// Dados do documento que entram na assinatura (jwsDocumentSignature). Totais em cêntimos.
pub struct DocAssinar<'a> {
    pub document_no: &'a str,
    pub tax_registration_number: &'a str,
    pub document_type: &'a str,
    pub document_date: &'a str,
    pub customer_tax_id: &'a str,
    pub customer_country: &'a str,
    pub company_name: &'a str,
    pub tax_payable: i64,
    pub net_total: i64,
    pub gross_total: i64,
}

pub fn payload_documento(d: &DocAssinar) -> Value {
    let mut totais = Map::new();
    totais.insert("taxPayable".into(), valor(d.tax_payable));
    totais.insert("netTotal".into(), valor(d.net_total));
    totais.insert("grossTotal".into(), valor(d.gross_total));
    let mut m = Map::new();
    m.insert("documentNo".into(), d.document_no.into());
    m.insert("taxRegistrationNumber".into(), d.tax_registration_number.into());
    m.insert("documentType".into(), d.document_type.into());
    m.insert("documentDate".into(), d.document_date.into());
    m.insert("customerTaxID".into(), d.customer_tax_id.into());
    m.insert("customerCountry".into(), d.customer_country.into());
    m.insert("companyName".into(), d.company_name.into());
    m.insert("documentTotals".into(), Value::Object(totais));
    Value::Object(m)
}

#[cfg(test)]
mod testes {
    use super::*;
    use argon2::password_hash::rand_core::OsRng;
    use rsa::pkcs1::EncodeRsaPrivateKey;
    use rsa::pkcs8::EncodePrivateKey;
    use std::sync::OnceLock;

    fn chave() -> &'static RsaPrivateKey {
        static K: OnceLock<RsaPrivateKey> = OnceLock::new();
        K.get_or_init(|| RsaPrivateKey::new(&mut OsRng, 2048).unwrap())
    }

    fn exemplo() -> DocAssinar<'static> {
        DocAssinar {
            document_no: "FT FT6325S2C/10006",
            tax_registration_number: "5001636863",
            document_type: "FT",
            document_date: "2025-11-04",
            customer_tax_id: "PT987654321",
            customer_country: "PT",
            company_name: "Cliente Exemplo Lda",
            tax_payable: 7000,
            net_total: 50000,
            gross_total: 57000,
        }
    }

    #[test]
    fn json_canonico_do_exemplo_da_agt() {
        let esperado = r#"{"documentNo":"FT FT6325S2C/10006","taxRegistrationNumber":"5001636863","documentType":"FT","documentDate":"2025-11-04","customerTaxID":"PT987654321","customerCountry":"PT","companyName":"Cliente Exemplo Lda","documentTotals":{"taxPayable":70,"netTotal":500,"grossTotal":570}}"#;
        assert_eq!(canonico(&payload_documento(&exemplo())).unwrap(), esperado);
    }

    #[test]
    fn valores_com_centimos() {
        assert_eq!(valor(38500050).to_string(), "385000.5");
        assert_eq!(valor(7).to_string(), "0.07");
        assert_eq!(valor(100).to_string(), "1");
        assert_eq!(valor(-50).to_string(), "-0.5");
        assert_eq!(valor(0).to_string(), "0");
    }

    #[test]
    fn jws_tem_formato_correcto() {
        let jws = assinar_jws(&payload_documento(&exemplo()), chave()).unwrap();
        let partes: Vec<&str> = jws.split('.').collect();
        assert_eq!(partes.len(), 3);
        assert!(!jws.contains('='), "Base64URL sem padding");
        assert!(!jws.contains('+') && !jws.contains('/'), "Base64URL usa - e _");
        assert_eq!(URL_SAFE_NO_PAD.decode(partes[0]).unwrap(), CABECALHO.as_bytes());
        // RSA 2048 bits -> assinatura de 256 bytes
        assert_eq!(URL_SAFE_NO_PAD.decode(partes[2]).unwrap().len(), 256);
    }

    #[test]
    fn assinatura_verifica_e_devolve_o_payload() {
        let publica = RsaPublicKey::from(chave());
        let payload = payload_documento(&exemplo());
        let jws = assinar_jws(&payload, chave()).unwrap();
        assert_eq!(verificar_jws(&jws, &publica).unwrap(), payload);
    }

    #[test]
    fn alteracao_do_payload_e_detectada() {
        let publica = RsaPublicKey::from(chave());
        let jws = assinar_jws(&payload_documento(&exemplo()), chave()).unwrap();
        let partes: Vec<&str> = jws.split('.').collect();
        let mut outro = payload_documento(&exemplo());
        outro["documentTotals"]["grossTotal"] = Value::from(999);
        let falso = format!("{}.{}.{}", partes[0], URL_SAFE_NO_PAD.encode(canonico(&outro).unwrap()), partes[2]);
        assert!(verificar_jws(&falso, &publica).is_err());
    }

    #[test]
    fn chave_de_outro_par_nao_verifica() {
        let jws = assinar_jws(&payload_documento(&exemplo()), chave()).unwrap();
        let outra = RsaPrivateKey::new(&mut OsRng, 2048).unwrap();
        assert!(verificar_jws(&jws, &RsaPublicKey::from(&outra)).is_err());
    }

    #[test]
    fn pem_pkcs8_e_pkcs1_sao_lidos() {
        let p8 = chave().to_pkcs8_pem(LineEnding::LF).unwrap();
        let p1 = chave().to_pkcs1_pem(LineEnding::LF).unwrap();
        assert_eq!(bits(&ler_chave_privada(&p8).unwrap()), 2048);
        assert_eq!(bits(&ler_chave_privada(&p1).unwrap()), 2048);
    }

    #[test]
    fn chave_sem_cabecalho_e_lida() {
        for pem in [chave().to_pkcs8_pem(LineEnding::LF).unwrap(), chave().to_pkcs1_pem(LineEnding::LF).unwrap()] {
            let linhas: Vec<&str> = pem.lines().filter(|l| !l.starts_with("-----")).collect();
            assert_eq!(bits(&ler_chave_privada(&linhas.join("\n")).unwrap()), 2048);
            assert_eq!(bits(&ler_chave_privada(&linhas.concat()).unwrap()), 2048);
        }
        let publica = chave_publica_pem(&RsaPublicKey::from(chave())).unwrap();
        let corpo: String = publica.lines().filter(|l| !l.starts_with("-----")).collect();
        assert!(ler_chave_privada(&corpo).is_err());
    }

    #[test]
    fn chaves_invalidas_sao_recusadas() {
        assert!(ler_chave_privada("lixo").is_err());
        assert!(ler_chave_privada("-----BEGIN ENCRYPTED PRIVATE KEY-----\nabc\n-----END ENCRYPTED PRIVATE KEY-----").is_err());
        let curta = RsaPrivateKey::new(&mut OsRng, 1024).unwrap();
        let pem = curta.to_pkcs8_pem(LineEnding::LF).unwrap();
        assert!(ler_chave_privada(&pem).unwrap_err().contains("mínimo"));
    }

    #[test]
    fn impressao_digital_e_estavel() {
        let p = RsaPublicKey::from(chave());
        let a = impressao_digital(&p).unwrap();
        assert_eq!(a, impressao_digital(&p).unwrap());
        assert_eq!(a.len(), 64);
        assert!(chave_publica_pem(&p).unwrap().starts_with("-----BEGIN PUBLIC KEY-----"));
    }
}

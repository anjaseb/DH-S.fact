//! Emparelhamento de aparelhos com o PC principal, pela rede local e sempre cifrado (TLS).
//! O servidor só fica à escuta enquanto há um convite (5 minutos, uma única utilização).
//! O QR leva o endereço, o código e a impressão digital do certificado, que o aparelho deve conferir.
//! Pedido (uma linha JSON): {"codigo": "...", "nome": "..."}. Resposta: {"token": "..."} ou {"erro": "..."}.
use crate::cmds::{bloquear, exigir};
use crate::db::Guarda;
use argon2::password_hash::rand_core::{OsRng, RngCore};
use rusqlite::{params, Connection};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, UdpSocket};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{Manager, State};

/// Porta fixa onde o PC recebe os códigos lidos pelos aparelhos emparelhados.
const PORTA_ENVIO: u16 = 47615;
static LIDOS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Aceita um código só de um aparelho emparelhado e não bloqueado.
fn receber(c: &Connection, token: &str, codigo: &str) -> Result<(), String> {
    let ok: bool = c
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM dispositivo WHERE token_resumo = ?1 AND bloqueado = 0)",
            params![hex(&Sha256::digest(token.as_bytes()))],
            |r| r.get(0),
        )
        .map_err(txt)?;
    if !ok {
        return Err("Aparelho não autorizado.".into());
    }
    let codigo = codigo.trim();
    if codigo.is_empty() || codigo.len() > 100 || codigo.chars().any(char::is_control) {
        return Err("Código inválido.".into());
    }
    let mut fila = LIDOS.lock().map_err(txt)?;
    if fila.len() >= 50 {
        return Err("O PC não está a receber. Abra o ecrã de venda.".into());
    }
    fila.push(codigo.to_string());
    Ok(())
}

/// Fica à escuta enquanto o programa está aberto (começa quando a base de dados estiver disponível).
pub fn iniciar_recepcao(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        let tls = loop {
            let par = {
                let estado = app.state::<Guarda>();
                let g = bloquear(&estado);
                g.ok().and_then(|g| g.conn.as_ref().and_then(|c| certificado(c).ok()))
            };
            if let Some((cert, chave)) = par {
                match config_tls(cert, chave) {
                    Ok(t) => break t,
                    Err(_) => return,
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        };
        let Ok(escuta) = TcpListener::bind(("0.0.0.0", PORTA_ENVIO)) else { return };
        for tcp in escuta.incoming().flatten() {
            atender(tcp, tls.clone(), |pedido| {
                let estado = app.state::<Guarda>();
                let g = bloquear(&estado)?;
                let c = g.conn.as_ref().ok_or("Base de dados indisponível.")?;
                if pedido["accao"].as_str() == Some("artigos") {
                    return artigos_para(c, pedido["token"].as_str().unwrap_or(""));
                }
                if pedido["accao"].as_str() == Some("venda") {
                    autorizado(c, pedido["token"].as_str().unwrap_or(""))?;
                    // As caixas em rede fazem parte do plano pago. O principal nunca é bloqueado.
                    if !crate::licenca::paga(c)? {
                        return Err("As caixas em rede fazem parte do plano pago. Renove o plano no PC principal.".into());
                    }
                    drop(g);
                    return crate::cmds::venda_remota(&estado, pedido);
                }
                if pedido["accao"].as_str() == Some("fecho") {
                    autorizado(c, pedido["token"].as_str().unwrap_or(""))?;
                    drop(g);
                    return crate::cmds::fecho_remoto(&estado, pedido);
                }
                if pedido["accao"].as_str() == Some("devolver") {
                    autorizado(c, pedido["token"].as_str().unwrap_or(""))?;
                    drop(g);
                    return crate::cmds::devolucao_remota(&estado, pedido);
                }
                receber(c, pedido["token"].as_str().unwrap_or(""), pedido["produto"].as_str().unwrap_or(""))?;
                Ok(json!({ "ok": true }))
            });
        }
    });
}

/// O ecrã vai buscar os códigos recebidos (só com sessão iniciada).
#[tauri::command]
pub fn codigos_lidos(estado: State<'_, Guarda>) -> Result<Vec<String>, String> {
    let g = bloquear(&estado)?;
    exigir(&g, false)?;
    Ok(std::mem::take(&mut *LIDOS.lock().map_err(txt)?))
}

/// Uma ligação: lê uma linha JSON e responde com outra. Devolve true se o pedido foi aceite.
fn atender(tcp: std::net::TcpStream, tls: Arc<rustls::ServerConfig>, tratar: impl FnOnce(&Value) -> Result<Value, String>) -> bool {
    let _ = tcp.set_nonblocking(false);
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));
    let Ok(sessao) = rustls::ServerConnection::new(tls) else { return false };
    let mut fluxo = rustls::StreamOwned::new(sessao, tcp);
    let mut linha = String::new();
    if BufReader::new((&mut fluxo).take(64_000)).read_line(&mut linha).is_err() {
        return false;
    }
    let resultado = tratar(&serde_json::from_str(&linha).unwrap_or(Value::Null));
    let feito = resultado.is_ok();
    let _ = writeln!(fluxo, "{}", resultado.unwrap_or_else(|erro| json!({ "erro": erro })));
    fluxo.conn.send_close_notify();
    let _ = fluxo.flush();
    feito
}

const VALIDADE: Duration = Duration::from_secs(300);
/// Cada convite novo (ou cancelamento) invalida o anterior.
static CONVITE: AtomicU64 = AtomicU64::new(0);

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn de_hex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).filter_map(|i| u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()).collect()
}
fn aleatorio(n: usize) -> String {
    let mut b = vec![0u8; n];
    OsRng.fill_bytes(&mut b);
    hex(&b)
}
fn txt<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

/// Certificado do PC principal: criado uma vez e guardado na base cifrada, para não mudar.
fn certificado(c: &Connection) -> Result<(Vec<u8>, Vec<u8>), String> {
    let ler = |chave: &str| -> Result<String, String> {
        c.query_row("SELECT COALESCE((SELECT valor FROM configuracao WHERE chave = ?1), '')", params![chave], |r| r.get(0))
            .map_err(txt)
    };
    let (cert, chave) = (ler("lan_cert")?, ler("lan_chave")?);
    if !cert.is_empty() && !chave.is_empty() {
        return Ok((de_hex(&cert), de_hex(&chave)));
    }
    let novo = rcgen::generate_simple_self_signed(vec!["dh-sfact.local".to_string()]).map_err(txt)?;
    let (cert, chave) = (novo.cert.der().to_vec(), novo.key_pair.serialize_der());
    for (k, v) in [("lan_cert", &cert), ("lan_chave", &chave)] {
        c.execute(
            "INSERT INTO configuracao (chave, valor) VALUES (?1, ?2) ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor",
            params![k, hex(v)],
        )
        .map_err(txt)?;
    }
    Ok((cert, chave))
}

fn config_tls(cert: Vec<u8>, chave: Vec<u8>) -> Result<Arc<rustls::ServerConfig>, String> {
    let fornecedor = Arc::new(rustls::crypto::ring::default_provider());
    rustls::ServerConfig::builder_with_provider(fornecedor)
        .with_safe_default_protocol_versions()
        .map_err(txt)?
        .with_no_client_auth()
        .with_single_cert(vec![CertificateDer::from(cert)], PrivateKeyDer::from(PrivatePkcs8KeyDer::from(chave)))
        .map(Arc::new)
        .map_err(txt)
}

/// Regista o aparelho e devolve o seu segredo. Na base fica apenas o resumo do segredo.
fn registar(c: &Connection, nome: &str) -> Result<String, String> {
    let nome: String = nome.trim().chars().filter(|x| !x.is_control()).take(40).collect();
    if nome.is_empty() {
        return Err("O aparelho precisa de um nome.".into());
    }
    let token = aleatorio(32);
    c.execute(
        "INSERT INTO dispositivo (nome, token_resumo, criado_em) VALUES (?1, ?2, datetime('now', 'localtime'))",
        params![nome, hex(&Sha256::digest(token.as_bytes()))],
    )
    .map_err(txt)?;
    Ok(token)
}

/// Atende ligações até um aparelho apresentar o código certo, o prazo acabar ou o convite mudar.
fn servir(
    escuta: TcpListener,
    tls: Arc<rustls::ServerConfig>,
    codigo: String,
    prazo: Instant,
    valido: impl Fn() -> bool,
    mut aceitar: impl FnMut(&str) -> Result<String, String>,
) {
    if escuta.set_nonblocking(true).is_err() {
        return;
    }
    while Instant::now() < prazo && valido() {
        let Ok((tcp, _)) = escuta.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let feito = atender(tcp, tls.clone(), |pedido| {
            // O convite pode ter sido cancelado enquanto o pedido chegava.
            if !valido() || pedido["codigo"].as_str() != Some(codigo.as_str()) {
                return Err("Código inválido.".into());
            }
            aceitar(pedido["nome"].as_str().unwrap_or("")).map(|token| json!({ "token": token }))
        });
        if feito {
            break;
        }
    }
}

/// Endereço deste PC na rede local (não envia nada: só pergunta ao sistema que interface usaria).
fn endereco_local() -> Result<String, String> {
    let s = UdpSocket::bind("0.0.0.0:0").map_err(txt)?;
    s.connect("192.168.255.255:9").or_else(|_| s.connect("10.255.255.255:9")).map_err(|_| "Este PC não está ligado a uma rede local.".to_string())?;
    Ok(s.local_addr().map_err(txt)?.ip().to_string())
}

#[tauri::command]
pub fn criar_convite(app: tauri::AppHandle, estado: State<'_, Guarda>) -> Result<crate::impressao::Qr, String> {
    let (cert, chave) = {
        let g = bloquear(&estado)?;
        certificado(exigir(&g, true)?)?
    };
    let ip = endereco_local()?;
    let escuta = TcpListener::bind("0.0.0.0:0").map_err(txt)?;
    let porta = escuta.local_addr().map_err(txt)?.port();
    let codigo = aleatorio(16);
    let texto = json!({ "v": 1, "ip": ip, "porta": porta, "envio": PORTA_ENVIO, "codigo": codigo, "cert": hex(&Sha256::digest(&cert)) }).to_string();
    let qr = crate::impressao::gerar_qr(&texto)?;
    *TEXTO.lock().map_err(txt)? = format!("{ip}:{porta}:{codigo}:{}", &hex(&Sha256::digest(&cert))[..16]);
    let tls = config_tls(cert, chave)?;
    let numero = CONVITE.fetch_add(1, Ordering::SeqCst) + 1;
    std::thread::spawn(move || {
        servir(escuta, tls, codigo, Instant::now() + VALIDADE, || CONVITE.load(Ordering::SeqCst) == numero, |nome| {
            let estado = app.state::<Guarda>();
            let g = bloquear(&estado)?;
            registar(g.conn.as_ref().ok_or("Base de dados indisponível.")?, nome)
        })
    });
    Ok(qr)
}

/// Um pedido cifrado ao PC principal: envia uma linha JSON e lê a resposta.
fn falar(ip: &str, porta: &str, cert: &str, pedido: Value) -> Result<Value, String> {
    let endereco: std::net::SocketAddr = format!("{ip}:{porta}").parse().map_err(|_| "Endereço inválido no convite.".to_string())?;
    let fornecedor = rustls::crypto::ring::default_provider();
    let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(fornecedor.clone()))
        .with_safe_default_protocol_versions()
        .map_err(txt)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Impressao(cert.to_lowercase(), fornecedor)))
        .with_no_client_auth();
    let servidor = rustls::pki_types::ServerName::try_from("dh-sfact.local").map_err(txt)?;
    let tcp = std::net::TcpStream::connect_timeout(&endereco, Duration::from_secs(5))
        .map_err(|_| "Não foi possível chegar ao PC principal. Veja a rede e a firewall.".to_string())?;
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = tcp.set_write_timeout(Some(Duration::from_secs(5)));
    let mut f = rustls::StreamOwned::new(rustls::ClientConnection::new(Arc::new(cfg), servidor).map_err(txt)?, tcp);
    writeln!(f, "{}", pedido).map_err(txt)?;
    let mut linha = String::new();
    BufReader::new(f.take(4_000_000)).read_line(&mut linha).map_err(txt)?;
    let resposta: Value = serde_json::from_str(&linha).map_err(|_| "Resposta inválida do PC principal.".to_string())?;
    Ok(resposta)
}

fn autorizado(c: &Connection, token: &str) -> Result<(), String> {
    let ok: bool = c
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM dispositivo WHERE token_resumo = ?1 AND bloqueado = 0)",
            params![hex(&Sha256::digest(token.as_bytes()))],
            |r| r.get(0),
        )
        .map_err(txt)?;
    if ok { Ok(()) } else { Err("Aparelho não autorizado.".into()) }
}

/// Se o principal mudou de IP, procura-o na rede. Só aceita quem tiver o certificado guardado.
/// Nada é enviado antes: uma venda nunca segue duas vezes por causa da procura.
fn localizar(estado: &Guarda, ip: String, cert: &str) -> Result<String, String> {
    let abre = |a: std::net::Ipv4Addr, ms: u64| {
        std::net::TcpStream::connect_timeout(&(a, PORTA_ENVIO).into(), Duration::from_millis(ms)).is_ok()
    };
    let guardado: std::net::Ipv4Addr = ip.parse().map_err(|_| "Endereço guardado inválido.".to_string())?;
    if abre(guardado, 1500) {
        return Ok(ip);
    }
    let meu = std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| {
            s.connect("10.255.255.255:1")?;
            s.local_addr()
        })
        .ok()
        .and_then(|a| match a.ip() {
            std::net::IpAddr::V4(v) => Some(v),
            _ => None,
        })
        .unwrap_or(guardado);
    let [a, b, c, _] = meu.octets();
    let (envia, recebe) = std::sync::mpsc::channel();
    for d in 1..=254u8 {
        let envia = envia.clone();
        std::thread::spawn(move || {
            let alvo = std::net::Ipv4Addr::new(a, b, c, d);
            if abre(alvo, 600) {
                let _ = envia.send(alvo);
            }
        });
    }
    drop(envia);
    for alvo in recebe {
        let novo = alvo.to_string();
        if falar(&novo, &PORTA_ENVIO.to_string(), cert, json!({ "accao": "ping" })).is_ok() {
            let g = bloquear(estado)?;
            let con = exigir(&g, false)?;
            con.execute("UPDATE configuracao SET valor = ?1 WHERE chave = 'principal_ip'", params![novo])
                .map_err(txt)?;
            return Ok(novo);
        }
    }
    Err("Não encontrei o PC principal na rede. Confirme que o programa está aberto nele.".into())
}

/// Artigos, preços e stock (sem custos), só para um aparelho autorizado.
fn artigos_para(c: &Connection, token: &str) -> Result<Value, String> {
    autorizado(c, token)?;
    let mut q = c
        .prepare("SELECT codigo, descricao, preco_centimos, stock_milesimos, tipo, taxa_iva_bp FROM artigo WHERE activo = 1 ORDER BY codigo LIMIT 5000")
        .map_err(txt)?;
    let v = q
        .query_map([], |r| {
            Ok(json!({ "codigo": r.get::<_, String>(0)?, "descricao": r.get::<_, String>(1)?, "preco": r.get::<_, i64>(2)?, "stock": r.get::<_, i64>(3)?, "tipo": r.get::<_, String>(4)?, "iva": r.get::<_, i64>(5)? }))
        })
        .map_err(txt)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(txt)?;
    let mut q = c
        .prepare(
            "SELECT id, codigo FROM serie WHERE tipo_documento = 'FR' AND activa = 1 AND contingencia = 0
             AND ano = CAST(strftime('%Y', 'now', '+1 hour') AS INTEGER) ORDER BY id",
        )
        .map_err(txt)?;
    let series = q
        .query_map([], |r| Ok(json!({ "id": r.get::<_, i64>(0)?, "codigo": r.get::<_, String>(1)? })))
        .map_err(txt)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(txt)?;
    Ok(json!({ "artigos": v, "series": series }))
}

/// No segundo PC: lê os artigos do principal, sem gravar nada.
#[tauri::command]
pub async fn artigos_principal(estado: State<'_, Guarda>) -> Result<Value, String> {
    let (ip, cert, token) = {
        let g = bloquear(&estado)?;
        let c = exigir(&g, false)?;
        let ler = |k: &str| -> Result<String, String> {
            c.query_row("SELECT valor FROM configuracao WHERE chave = ?1", params![k], |r| r.get(0))
                .map_err(|_| "Este PC ainda não está ligado a um principal.".to_string())
        };
        (ler("principal_ip")?, ler("principal_cert")?, ler("principal_token")?)
    };
    let ip = localizar(&estado, ip, &cert)?;
    let r = falar(&ip, &PORTA_ENVIO.to_string(), &cert, json!({ "accao": "artigos", "token": token }))?;
    match r["erro"].as_str() {
        Some(e) => Err(e.to_string()),
        None => Ok(r.clone()),
    }
}

/// No segundo PC: pede ao principal que emita a factura-recibo.
#[tauri::command]
pub async fn venda_principal(estado: State<'_, Guarda>, mut venda: Value) -> Result<Value, String> {
    let (ip, cert, token) = {
        let g = bloquear(&estado)?;
        let c = exigir(&g, false)?;
        let ler = |k: &str| -> Result<String, String> {
            c.query_row("SELECT valor FROM configuracao WHERE chave = ?1", params![k], |r| r.get(0))
                .map_err(|_| "Este PC ainda não está ligado a um principal.".to_string())
        };
        (ler("principal_ip")?, ler("principal_cert")?, ler("principal_token")?)
    };
    let ip = localizar(&estado, ip, &cert)?;
    if !venda.is_object() {
        return Err("Venda inválida.".into());
    }
    let accao = match venda["accao"].as_str() {
        Some("fecho") => "fecho",
        Some("devolver") => "devolver",
        _ => "venda",
    };
    venda["accao"] = json!(accao);
    venda["token"] = json!(token);
    let r = falar(&ip, &PORTA_ENVIO.to_string(), &cert, venda)?;
    match r["erro"].as_str() {
        Some(e) => Err(e.to_string()),
        None => Ok(r),
    }
}

/// O mesmo convite do QR, em texto, para um segundo PC (que não lê QR).
static TEXTO: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

#[tauri::command]
pub fn convite_texto(estado: State<'_, Guarda>) -> Result<String, String> {
    let g = bloquear(&estado)?;
    exigir(&g, true)?;
    Ok(TEXTO.lock().map_err(txt)?.clone())
}

/// Aceita só o certificado cuja impressão começa como a do convite.
#[derive(Debug)]
struct Impressao(String, rustls::crypto::CryptoProvider);

impl rustls::client::danger::ServerCertVerifier for Impressao {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        if hex(&Sha256::digest(cert.as_ref())).starts_with(&self.0) {
            Ok(rustls::client::danger::ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General("certificado diferente".into()))
        }
    }
    fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(m, c, d, &self.1.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(m, c, d, &self.1.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.1.signature_verification_algorithms.supported_schemes()
    }
}

/// No segundo PC: apresenta o convite ao principal e guarda o segredo recebido.
#[tauri::command]
pub async fn ligar_principal(estado: State<'_, Guarda>, convite: String, nome: String) -> Result<(), String> {
    {
        let g = bloquear(&estado)?;
        exigir(&g, true)?;
    }
    let p: Vec<&str> = convite.trim().split(':').collect();
    if p.len() != 4 || p[3].len() != 16 {
        return Err("Convite incompleto. Copie o texto todo.".into());
    }
    let resposta = falar(p[0], p[1], p[3], json!({ "codigo": p[2], "nome": nome }))?;
    let token = resposta["token"].as_str().ok_or_else(|| resposta["erro"].as_str().unwrap_or("Ligação recusada.").to_string())?;
    let g = bloquear(&estado)?;
    let c = exigir(&g, true)?;
    for (k, v) in [("principal_ip", p[0]), ("principal_cert", p[3]), ("principal_token", token)] {
        c.execute(
            "INSERT INTO configuracao (chave, valor) VALUES (?1, ?2) ON CONFLICT (chave) DO UPDATE SET valor = excluded.valor",
            params![k, v],
        )
        .map_err(txt)?;
    }
    Ok(())
}

#[tauri::command]
pub fn cancelar_convite(estado: State<'_, Guarda>) -> Result<(), String> {
    let g = bloquear(&estado)?;
    exigir(&g, true)?;
    CONVITE.fetch_add(1, Ordering::SeqCst);
    Ok(())
}

#[derive(serde::Serialize)]
pub struct Aparelho {
    id: i64,
    nome: String,
    criado_em: String,
    bloqueado: bool,
}

#[tauri::command]
pub fn listar_aparelhos(estado: State<'_, Guarda>) -> Result<Vec<Aparelho>, String> {
    let g = bloquear(&estado)?;
    let c = exigir(&g, true)?;
    let mut q = c.prepare("SELECT id, nome, criado_em, bloqueado FROM dispositivo ORDER BY id").map_err(txt)?;
    let r = q
        .query_map([], |r| Ok(Aparelho { id: r.get(0)?, nome: r.get(1)?, criado_em: r.get(2)?, bloqueado: r.get(3)? }))
        .map_err(txt)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(txt);
    r
}

#[tauri::command]
pub fn bloquear_aparelho(estado: State<'_, Guarda>, id: i64, bloqueado: bool) -> Result<(), String> {
    let g = bloquear(&estado)?;
    exigir(&g, true)?
        .execute("UPDATE dispositivo SET bloqueado = ?2 WHERE id = ?1", params![id, bloqueado])
        .map(|_| ())
        .map_err(txt)
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::net::TcpStream;

    fn pedir(porta: u16, cert: &[u8], linha: String) -> Value {
        let mut raizes = rustls::RootCertStore::empty();
        raizes.add(CertificateDer::from(cert.to_vec())).unwrap();
        let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(raizes)
            .with_no_client_auth();
        let nome = rustls::pki_types::ServerName::try_from("dh-sfact.local").unwrap();
        let sessao = rustls::ClientConnection::new(Arc::new(cfg), nome).unwrap();
        let mut f = rustls::StreamOwned::new(sessao, TcpStream::connect(("127.0.0.1", porta)).unwrap());
        writeln!(f, "{linha}").unwrap();
        let mut r = String::new();
        BufReader::new(f).read_line(&mut r).unwrap();
        serde_json::from_str(&r).unwrap()
    }

    #[test]
    fn so_recebe_de_aparelho_autorizado() {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::migrar(&mut c).unwrap();
        let token = registar(&c, "Telemóvel").unwrap();
        assert!(receber(&c, "outro", "123").is_err());
        receber(&c, &token, " 5601234 ").unwrap();
        assert_eq!(LIDOS.lock().unwrap().pop().as_deref(), Some("5601234"));
        c.execute("UPDATE dispositivo SET bloqueado = 1", []).unwrap();
        assert!(receber(&c, &token, "123").is_err());
    }

    #[test]
    fn so_o_codigo_certo_emparelha_e_uma_so_vez() {
        let mut c = Connection::open_in_memory().unwrap();
        crate::db::migrar(&mut c).unwrap();
        let (cert, chave) = certificado(&c).unwrap();
        assert_eq!(certificado(&c).unwrap().0, cert);
        let escuta = TcpListener::bind("127.0.0.1:0").unwrap();
        let porta = escuta.local_addr().unwrap().port();
        let tls = config_tls(cert.clone(), chave).unwrap();
        let servidor = std::thread::spawn(move || {
            servir(escuta, tls, "certo".into(), Instant::now() + Duration::from_secs(20), || true, |n| registar(&c, n));
            c
        });
        assert!(pedir(porta, &cert, r#"{"codigo":"errado","nome":"X"}"#.into())["erro"].is_string());
        let ok = pedir(porta, &cert, r#"{"codigo":"certo","nome":"Balcão 2"}"#.into());
        assert_eq!(ok["token"].as_str().unwrap().len(), 64);
        let c = servidor.join().unwrap();
        let (n, resumo): (String, String) = c
            .query_row("SELECT nome, token_resumo FROM dispositivo", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!(n, "Balcão 2");
        assert_ne!(resumo, ok["token"].as_str().unwrap());
        assert!(TcpStream::connect(("127.0.0.1", porta)).is_err());
    }
}

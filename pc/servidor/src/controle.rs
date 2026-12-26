//! Canal de controle: TCP com TLS 1.3 (veja `protocol/README.md`, secao 3).

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::{Value, json};

use crate::descoberta::origem_permitida;
use crate::identidade::Identidade;

pub const TAMANHO_MAXIMO: usize = 65_536;
/// Sem sinal de vida por este tempo, a conexao e encerrada.
const SILENCIO_MAXIMO: Duration = Duration::from_secs(3);
/// Quem ainda nao se autenticou nao pode ocupar o servidor alem deste prazo.
/// O pareamento ainda nao existe, entao hoje vale para todas as conexoes.
const PRAZO_SEM_AUTENTICACAO: Duration = Duration::from_secs(10);
const CONEXOES_MAXIMAS: usize = 8;

pub fn configurar(identidade: &Identidade) -> io::Result<Arc<ServerConfig>> {
    let provedor = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let certificado = CertificateDer::from(identidade.certificado.clone());
    let chave = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(identidade.chave.clone()));
    let configuracao = ServerConfig::builder_with_provider(provedor)
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(io::Error::other)?
        .with_no_client_auth()
        .with_single_cert(vec![certificado], chave)
        .map_err(io::Error::other)?;
    Ok(Arc::new(configuracao))
}

/// Envia uma mensagem: 4 bytes com o tamanho e depois o JSON.
pub fn enviar(destino: &mut impl Write, mensagem: &Value) -> io::Result<()> {
    let corpo = mensagem.to_string().into_bytes();
    if corpo.len() > TAMANHO_MAXIMO {
        return Err(io::Error::other("mensagem grande demais"));
    }
    let mut pacote = (corpo.len() as u32).to_be_bytes().to_vec();
    pacote.extend_from_slice(&corpo);
    destino.write_all(&pacote)?;
    destino.flush()
}

/// Recebe uma mensagem. O tamanho e conferido ANTES de reservar memoria.
pub fn receber(origem: &mut impl Read) -> io::Result<Value> {
    let mut cabecalho = [0u8; 4];
    origem.read_exact(&mut cabecalho)?;
    let tamanho = u32::from_be_bytes(cabecalho) as usize;
    if tamanho == 0 || tamanho > TAMANHO_MAXIMO {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "tamanho invalido",
        ));
    }
    let mut corpo = vec![0u8; tamanho];
    origem.read_exact(&mut corpo)?;
    serde_json::from_slice(&corpo)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "JSON invalido"))
}

/// Conexao TCP que respeita o limite de silencio e o prazo total.
struct ComPrazo {
    tcp: TcpStream,
    fim: Instant,
}

impl ComPrazo {
    fn restante(&self) -> io::Result<Duration> {
        let restante = self.fim.saturating_duration_since(Instant::now());
        if restante.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        Ok(restante.min(SILENCIO_MAXIMO))
    }
}

impl Read for ComPrazo {
    fn read(&mut self, destino: &mut [u8]) -> io::Result<usize> {
        self.tcp.set_read_timeout(Some(self.restante()?))?;
        self.tcp.read(destino)
    }
}

impl Write for ComPrazo {
    fn write(&mut self, dados: &[u8]) -> io::Result<usize> {
        self.tcp.set_write_timeout(Some(self.restante()?))?;
        self.tcp.write(dados)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.tcp.flush()
    }
}

/// Conversa com um aparelho. Qualquer coisa fora do protocolo encerra.
fn atender(tcp: TcpStream, configuracao: Arc<ServerConfig>) -> io::Result<()> {
    let conexao = ServerConnection::new(configuracao).map_err(io::Error::other)?;
    let tcp = ComPrazo {
        tcp,
        fim: Instant::now() + PRAZO_SEM_AUTENTICACAO,
    };
    let mut canal = StreamOwned::new(conexao, tcp);
    let mut apresentado = false;

    loop {
        let mensagem = receber(&mut canal)?;
        let resposta = match mensagem["type"].as_str() {
            Some("hello") if !apresentado && mensagem["v"] == 1 => {
                apresentado = true;
                json!({"type": "hello", "v": 1})
            }
            Some("ping") if apresentado => json!({"type": "pong"}),
            _ => {
                enviar(&mut canal, &json!({"type": "error", "code": "protocolo"}))?;
                canal.conn.send_close_notify();
                return canal.flush();
            }
        };
        enviar(&mut canal, &resposta)?;
    }
}

/// Aceita conexoes. Um cliente com problema nunca derruba o servidor.
pub fn servir(porta: &TcpListener, configuracao: Arc<ServerConfig>) {
    let ativas = Arc::new(AtomicUsize::new(0));
    for tcp in porta.incoming() {
        let Ok(tcp) = tcp else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        let Ok(origem) = tcp.peer_addr() else {
            continue;
        };
        if !origem_permitida(origem.ip()) {
            continue;
        }
        if ativas.fetch_add(1, Ordering::SeqCst) >= CONEXOES_MAXIMAS {
            ativas.fetch_sub(1, Ordering::SeqCst);
            continue;
        }
        let vaga = Vaga(ativas.clone());
        let configuracao = configuracao.clone();
        std::thread::spawn(move || {
            let _vaga = vaga;
            println!("Conexao de {}", origem.ip());
            let _ = atender(tcp, configuracao);
            println!("Conexao encerrada. Aguardando conexao.");
        });
    }
}

/// Devolve a vaga quando a conexao termina, mesmo em caso de falha.
struct Vaga(Arc<AtomicUsize>);

impl Drop for Vaga {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

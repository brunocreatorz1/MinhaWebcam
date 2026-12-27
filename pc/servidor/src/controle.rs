//! Canal de controle: TCP com TLS 1.3 (veja `protocol/README.md`, secao 3).

use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use pareamento::{Lado, Porteiro, Troca, de_hex, para_hex};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::{Value, json};

use crate::aparelhos::Aparelhos;
use crate::convite::Convite;
use crate::descoberta::origem_permitida;
use crate::identidade::{Identidade, impressao_digital};
use crate::video;

pub const TAMANHO_MAXIMO: usize = 65_536;
/// Sem sinal de vida por este tempo, a conexao e encerrada.
const SILENCIO_MAXIMO: Duration = Duration::from_secs(3);
/// Quem ainda nao se autenticou nao pode ocupar o servidor alem deste prazo.
const PRAZO_SEM_AUTENTICACAO: Duration = Duration::from_secs(10);
const CONEXOES_MAXIMAS: usize = 8;
/// Depois de autenticado, so o limite de silencio continua valendo.
const SEM_PRAZO: Duration = Duration::from_secs(365 * 24 * 60 * 60);

type Canal = StreamOwned<ServerConnection, ComPrazo>;

/// Dados que todas as conexoes usam.
pub struct Contexto {
    pub configuracao: Arc<ServerConfig>,
    pub impressao: String,
    pub porteiro: Mutex<Porteiro>,
    pub aparelhos: Aparelhos,
    pub convite: Convite,
    /// Avisa a tela para gerar e mostrar um QR Code novo.
    aviso: Mutex<Option<Sender<()>>>,
    /// Quantos aparelhos autenticados estao conectados agora.
    autenticados: AtomicUsize,
}

impl Contexto {
    pub fn novo(identidade: &Identidade, pasta: &Path) -> io::Result<Arc<Self>> {
        Ok(Arc::new(Self {
            configuracao: configurar(identidade)?,
            impressao: impressao_digital(&identidade.certificado),
            porteiro: Mutex::new(Porteiro::novo()),
            aparelhos: Aparelhos::em(pasta),
            convite: Convite::default(),
            aviso: Mutex::new(None),
            autenticados: AtomicUsize::new(0),
        }))
    }

    pub fn porteiro(&self) -> MutexGuard<'_, Porteiro> {
        self.porteiro.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Liga o aviso que pede um QR Code novo na tela.
    pub fn definir_aviso(&self, aviso: Sender<()>) {
        *self.aviso.lock().unwrap_or_else(|e| e.into_inner()) = Some(aviso);
    }

    /// Pede um QR Code novo (o anterior ja nao vale).
    pub fn pedir_novo_convite(&self) {
        if let Some(aviso) = &*self.aviso.lock().unwrap_or_else(|e| e.into_inner()) {
            let _ = aviso.send(());
        }
    }

    pub fn autenticados(&self) -> usize {
        self.autenticados.load(Ordering::SeqCst)
    }
}

fn configurar(identidade: &Identidade) -> io::Result<Arc<ServerConfig>> {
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

/// Envia um erro e fecha a conexao com educacao.
fn recusar(canal: &mut Canal, erro: Value) -> io::Result<()> {
    enviar(canal, &erro)?;
    canal.conn.send_close_notify();
    canal.flush()
}

fn campo_hex(mensagem: &Value, nome: &str) -> Option<Vec<u8>> {
    mensagem[nome].as_str().and_then(de_hex)
}

/// Salva o aparelho e monta a resposta com a credencial dele.
fn entregar_credencial(contexto: &Contexto, pedido: &Value) -> io::Result<Value> {
    let nome = pedido["name"].as_str().unwrap_or_default();
    let credencial = contexto.aparelhos.registrar(nome).inspect_err(|erro| {
        println!("Nao consegui salvar o aparelho: {erro}");
    })?;
    Ok(json!({
        "type": "pair",
        "device": credencial.aparelho,
        "token": para_hex(&credencial.senha),
    }))
}

/// Pareamento pelo QR Code. O celular ja conferiu o certificado pelo QR.
fn parear_qr(canal: &mut Canal, contexto: &Contexto, pedido: &Value) -> io::Result<bool> {
    let valido = campo_hex(pedido, "qr")
        .is_some_and(|codigo| contexto.convite.usar(&codigo, Instant::now()));
    if !valido {
        println!("QR Code vencido, ja usado ou invalido. Gerando um novo.");
        recusar(canal, json!({"type": "error", "code": "qr"}))?;
        contexto.pedir_novo_convite();
        return Ok(false);
    }
    let resposta = entregar_credencial(contexto, pedido)?;
    enviar(canal, &resposta)?;
    // O codigo ja foi consumido em `usar`: o QR da tela expirou na hora.
    // Um novo so aparece quando este aparelho desconectar.
    println!("Aparelho pareado pelo QR Code. O QR usado expirou.");
    Ok(true)
}

/// Pareamento por PIN. `Ok(true)` se o aparelho provou que sabe o PIN.
/// Cada conexao tem direito a uma unica tentativa.
fn parear(canal: &mut Canal, contexto: &Contexto, pedido: &Value) -> io::Result<bool> {
    let erro = |codigo: &str| json!({"type": "error", "code": codigo});
    let Some(do_celular) = campo_hex(pedido, "pake") else {
        recusar(canal, erro("protocolo"))?;
        return Ok(false);
    };
    let tentativa = contexto.porteiro().tentar(Instant::now());
    let pin = match tentativa {
        Ok(pin) => pin,
        Err(falta) => {
            let mut resposta = erro("bloqueado");
            resposta["seconds"] = json!(falta.as_secs() + 1);
            recusar(canal, resposta)?;
            return Ok(false);
        }
    };

    let (troca, do_pc) = Troca::iniciar(Lado::Pc, &pin, &contexto.impressao);
    let Some(chave) = troca.terminar(&do_celular) else {
        recusar(canal, erro("protocolo"))?;
        return Ok(false);
    };
    enviar(canal, &json!({"type": "pair", "pake": para_hex(&do_pc)}))?;

    let confirmacao = receber(canal)?;
    let correto = confirmacao["type"] == "pair"
        && campo_hex(&confirmacao, "proof")
            .is_some_and(|prova| chave.confere(Lado::Celular, &prova));
    if !correto {
        println!("Tentativa de pareamento com PIN errado.");
        recusar(canal, erro("pin"))?;
        return Ok(false);
    }

    contexto.porteiro().sucesso();
    let mut resposta = entregar_credencial(contexto, &confirmacao)?;
    resposta["proof"] = json!(para_hex(&chave.prova(Lado::Pc)));
    enviar(canal, &resposta)?;
    println!("Aparelho pareado. Novo PIN: {}", contexto.porteiro().pin());
    Ok(true)
}

/// Reconexao de um aparelho ja pareado.
fn autenticar(contexto: &Contexto, pedido: &Value) -> io::Result<bool> {
    let (Some(aparelho), Some(senha)) = (pedido["device"].as_str(), campo_hex(pedido, "token"))
    else {
        return Ok(false);
    };
    contexto.aparelhos.confere(aparelho, &senha)
}

/// Conversa com um aparelho. Ao desconectar um aparelho autenticado,
/// pede um QR Code novo para o proximo pareamento.
fn atender(tcp: TcpStream, contexto: &Contexto) -> io::Result<()> {
    let mut autenticado = false;
    let resultado = atender_interno(tcp, contexto, &mut autenticado);
    if autenticado {
        contexto.autenticados.fetch_sub(1, Ordering::SeqCst);
        println!("Aparelho desconectou. Gerando um QR Code novo.");
        contexto.pedir_novo_convite();
    }
    resultado
}

fn atender_interno(
    tcp: TcpStream,
    contexto: &Contexto,
    autenticado: &mut bool,
) -> io::Result<()> {
    let conexao = ServerConnection::new(contexto.configuracao.clone()).map_err(io::Error::other)?;
    let tcp = ComPrazo {
        tcp,
        fim: Instant::now() + PRAZO_SEM_AUTENTICACAO,
    };
    let mut canal = StreamOwned::new(conexao, tcp);
    let mut apresentado = false;
    // Ao sair desta funcao, a recepcao do video para junto.
    let mut recepcao = None;
    // Pedidos de keyframe ja entregues ao celular.
    let mut pedidos_entregues = 0u64;

    loop {
        let mensagem = receber(&mut canal)?;
        let resposta = match mensagem["type"].as_str() {
            Some("hello") if !apresentado && mensagem["v"] == 1 => {
                apresentado = true;
                json!({"type": "hello", "v": 1})
            }
            Some("ping") if apresentado => {
                // Se o video perdeu pacotes, a resposta ao ping e o pedido
                // de keyframe; o celular pede o quadro completo e volta
                // a pingar em seguida.
                let pedidos = recepcao
                    .as_ref()
                    .map_or(0, |r: &video::Recepcao| {
                        r.pedidos_de_keyframe.load(Ordering::SeqCst)
                    });
                if pedidos > pedidos_entregues {
                    pedidos_entregues = pedidos;
                    json!({"type": "request_keyframe"})
                } else {
                    json!({"type": "pong"})
                }
            }
            Some("pair") if apresentado && !*autenticado && !mensagem["qr"].is_null() => {
                if !parear_qr(&mut canal, contexto, &mensagem)? {
                    return Ok(());
                }
                *autenticado = true;
                contexto.autenticados.fetch_add(1, Ordering::SeqCst);
                canal.sock.fim = Instant::now() + SEM_PRAZO;
                continue;
            }
            Some("pair") if apresentado && !*autenticado => {
                let antes = contexto.porteiro().pin().to_string();
                let resultado = parear(&mut canal, contexto, &mensagem);
                // O PIN mudar sem pareamento significa bloqueio, mesmo que o
                // outro lado tenha desconectado no meio.
                let depois = contexto.porteiro().pin().to_string();
                if antes != depois && !matches!(resultado, Ok(true)) {
                    println!("Muitas tentativas: bloqueado por 60 s. Novo PIN: {depois}");
                }
                if !resultado? {
                    return Ok(());
                }
                *autenticado = true;
                contexto.autenticados.fetch_add(1, Ordering::SeqCst);
                canal.sock.fim = Instant::now() + SEM_PRAZO;
                continue;
            }
            Some("auth") if apresentado && !*autenticado => {
                if !autenticar(contexto, &mensagem)? {
                    println!("Aparelho nao reconhecido.");
                    return recusar(&mut canal, json!({"type": "error", "code": "auth"}));
                }
                *autenticado = true;
                contexto.autenticados.fetch_add(1, Ordering::SeqCst);
                canal.sock.fim = Instant::now() + SEM_PRAZO;
                json!({"type": "auth", "ok": true})
            }
            Some("capabilities") if *autenticado && recepcao.is_none() => {
                // O celular anuncia cameras, tamanhos e codecs; o PC
                // escolhe a qualidade e responde no `start_stream`.
                let Some(qualidade) = video::escolher(&mensagem) else {
                    println!("Celular sem H.264: nao da para transmitir.");
                    return recusar(&mut canal, json!({"type": "error", "code": "codec"}));
                };
                println!(
                    "Qualidade negociada: {}x{} a {} fps, {} kbps",
                    qualidade.largura,
                    qualidade.altura,
                    qualidade.fps,
                    qualidade.bitrate / 1000
                );
                let celular = canal.sock.tcp.peer_addr()?.ip();
                let (nova, inicio) = video::iniciar(celular, &qualidade)?;
                recepcao = Some(nova);
                inicio
            }
            _ => return recusar(&mut canal, json!({"type": "error", "code": "protocolo"})),
        };
        enviar(&mut canal, &resposta)?;
    }
}

/// Aceita conexoes. Um cliente com problema nunca derruba o servidor.
pub fn servir(porta: &TcpListener, contexto: Arc<Contexto>) {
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
        let contexto = contexto.clone();
        std::thread::spawn(move || {
            let _vaga = vaga;
            println!("Conexao de {}", origem.ip());
            let _ = atender(tcp, &contexto);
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

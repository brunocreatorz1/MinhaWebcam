//! Servidor do MinhaWebcam: deixa-se encontrar na rede e aceita conexoes seguras.
//!
//! `servidor`            espera o celular
//! `servidor --procurar` procura servidores, como o celular fara
//! `servidor --testar`   conecta ao servidor deste PC e confere a seguranca
//! `servidor --parear N` pareia com o servidor deste PC usando o PIN N

mod cliente;
mod controle;
mod descoberta;
mod identidade;
mod porta;
#[cfg(test)]
mod testes_de_conexao;

use std::collections::BTreeSet;
use std::io;
use std::net::UdpSocket;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use descoberta::{PERGUNTA, PORTA_CONTROLE, PORTA_DESCOBERTA};
use serde_json::json;

fn procurar() -> io::Result<()> {
    let socket = UdpSocket::bind("0.0.0.0:0")?;
    socket.set_broadcast(true)?;
    socket.set_read_timeout(Some(Duration::from_millis(300)))?;
    // Pergunta para a rede inteira e tambem para este computador.
    let rede = socket.send_to(PERGUNTA, ("255.255.255.255", PORTA_DESCOBERTA));
    let local = socket.send_to(PERGUNTA, ("127.0.0.1", PORTA_DESCOBERTA));
    if rede.is_err() && local.is_err() {
        local?;
    }

    let mut achados = BTreeSet::new();
    let fim = Instant::now() + Duration::from_secs(2);
    let mut buffer = [0u8; 512];
    while Instant::now() < fim {
        if let Ok((tamanho, origem)) = socket.recv_from(&mut buffer) {
            let texto = String::from_utf8_lossy(&buffer[..tamanho]).into_owned();
            achados.insert((origem.ip(), texto));
        }
    }

    if achados.is_empty() {
        println!("Nenhum servidor encontrado.");
    }
    for (ip, resposta) in achados {
        println!("Encontrado em {ip}: {resposta}");
    }
    Ok(())
}

fn esperar() -> io::Result<()> {
    let identidade = identidade::carregar_ou_criar(&identidade::pasta_padrao()?)?;
    let contexto = controle::Contexto::novo(&identidade)?;
    let controle = porta::tcp(PORTA_CONTROLE)?;
    let descoberta = porta::udp(PORTA_DESCOBERTA)?;
    let nome = std::env::var("COMPUTERNAME").unwrap_or_default();

    println!("Impressao digital deste PC: {}", contexto.impressao);
    println!("PIN de pareamento: {}", contexto.porteiro().pin());
    println!("Aguardando conexao (TCP {PORTA_CONTROLE}, UDP {PORTA_DESCOBERTA}). Ctrl+C encerra.");

    std::thread::spawn(move || descoberta::servir(&descoberta, &nome));
    controle::servir(&controle, contexto);
    Ok(())
}

fn testar() -> io::Result<()> {
    let identidade = identidade::carregar_ou_criar(&identidade::pasta_padrao()?)?;
    let impressao = identidade::impressao_digital(&identidade.certificado);
    let endereco = ([127, 0, 0, 1], PORTA_CONTROLE).into();

    let mut canal = cliente::conectar(endereco, Some(&impressao))?;
    controle::enviar(&mut canal, &json!({"type": "hello", "v": 1}))?;
    controle::receber(&mut canal)?;
    let inicio = Instant::now();
    controle::enviar(&mut canal, &json!({"type": "ping"}))?;
    let resposta = controle::receber(&mut canal)?;
    if resposta["type"] != "pong" {
        return Err(io::Error::other("resposta inesperada ao ping"));
    }
    println!(
        "OK: conexao {:?} e PING/PONG em {:.1} ms.",
        canal.conn.protocol_version(),
        inicio.elapsed().as_secs_f64() * 1000.0
    );

    let mut falso = cliente::conectar(endereco, Some(&"0".repeat(64)))?;
    if controle::enviar(&mut falso, &json!({"type": "hello", "v": 1})).is_ok() {
        return Err(io::Error::other("certificado falso foi aceito"));
    }
    println!("OK: certificado desconhecido foi recusado.");
    Ok(())
}

fn parear(pin: &str) -> io::Result<()> {
    if pin.len() != 6 || !pin.bytes().all(|b| b.is_ascii_digit()) {
        return Err(io::Error::other("o PIN tem exatamente 6 numeros"));
    }
    let mut canal = cliente::conectar(([127, 0, 0, 1], PORTA_CONTROLE).into(), None)?;
    controle::enviar(&mut canal, &json!({"type": "hello", "v": 1}))?;
    controle::receber(&mut canal)?;
    cliente::parear(&mut canal, pin)?;
    println!("OK: pareado com o PIN.");
    Ok(())
}

fn main() -> ExitCode {
    let mut argumentos = std::env::args().skip(1);
    let resultado = match argumentos.next().as_deref() {
        None => esperar(),
        Some("--procurar") => procurar(),
        Some("--testar") => testar(),
        Some("--parear") => parear(&argumentos.next().unwrap_or_default()),
        Some(_) => {
            println!("Uso: servidor [--procurar | --testar | --parear PIN]");
            return ExitCode::FAILURE;
        }
    };
    match resultado {
        Ok(()) => ExitCode::SUCCESS,
        Err(erro) => {
            println!("Erro: {erro}");
            ExitCode::FAILURE
        }
    }
}

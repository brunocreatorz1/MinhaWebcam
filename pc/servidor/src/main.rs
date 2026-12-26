//! Servidor do MinhaWebcam. Por enquanto apenas se deixa encontrar na rede.
//!
//! `servidor`            espera perguntas
//! `servidor --procurar` procura servidores, como o celular fara

mod descoberta;

use std::collections::BTreeSet;
use std::io;
use std::net::UdpSocket;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use descoberta::{PERGUNTA, PORTA_DESCOBERTA};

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
    let socket = UdpSocket::bind(("0.0.0.0", PORTA_DESCOBERTA))?;
    let nome = std::env::var("COMPUTERNAME").unwrap_or_default();
    println!("Aguardando perguntas na porta UDP {PORTA_DESCOBERTA}. Ctrl+C encerra.");
    descoberta::servir(&socket, &nome)
}

fn main() -> ExitCode {
    let resultado = match std::env::args().nth(1).as_deref() {
        None => esperar(),
        Some("--procurar") => procurar(),
        Some(_) => {
            println!("Uso: servidor [--procurar]");
            return ExitCode::FAILURE;
        }
    };
    match resultado {
        Ok(()) => ExitCode::SUCCESS,
        Err(erro) => {
            println!("Erro de rede: {erro}");
            ExitCode::FAILURE
        }
    }
}

//! Descoberta por broadcast UDP (veja `protocol/README.md`, secao 2).

use std::io;
use std::net::{IpAddr, SocketAddr, UdpSocket};

pub const PORTA_DESCOBERTA: u16 = 47810;
pub const PORTA_CONTROLE: u16 = 47811;
pub const PERGUNTA: &[u8] = b"MINHAWEBCAM_DISCOVER 1";

/// Aceita apenas a rede local e o proprio computador. Nunca a internet.
pub fn origem_permitida(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_link_local() || ip.is_loopback(),
        IpAddr::V6(_) => false,
    }
}

/// Deixa no nome so caracteres seguros, para nao quebrar o JSON.
pub fn nome_seguro(nome: &str) -> String {
    let limpo: String = nome
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(63)
        .collect();
    if limpo.is_empty() {
        "PC".to_string()
    } else {
        limpo
    }
}

/// Decide o que responder. `None` significa ignorar em silencio.
pub fn responder(pacote: &[u8], origem: IpAddr, nome: &str) -> Option<String> {
    if !origem_permitida(origem) || pacote != PERGUNTA {
        return None;
    }
    Some(format!(
        r#"{{"v":1,"name":"{}","port":{PORTA_CONTROLE}}}"#,
        nome_seguro(nome)
    ))
}

/// Fica respondendo perguntas. Um pacote ruim nunca encerra o laco.
pub fn servir(socket: &UdpSocket, nome: &str) -> io::Result<()> {
    // Um byte a mais que a pergunta: pacote maior nunca sera igual a ela.
    let mut buffer = [0u8; 64];
    // O celular pergunta a cada poucos segundos: avisamos uma vez por aparelho.
    let mut vistos = std::collections::HashSet::new();
    loop {
        let (tamanho, origem): (usize, SocketAddr) = match socket.recv_from(&mut buffer) {
            Ok(recebido) => recebido,
            // O Windows devolve erro para pacote grande demais ou porta fechada
            // do outro lado. Nenhum dos dois deve derrubar o servidor.
            Err(_) => {
                std::thread::sleep(std::time::Duration::from_millis(10));
                continue;
            }
        };
        if let Some(resposta) = responder(&buffer[..tamanho], origem.ip(), nome)
            && socket.send_to(resposta.as_bytes(), origem).is_ok()
            && vistos.len() < 64
            && vistos.insert(origem.ip())
        {
            println!("Celular ou cliente procurando: {}", origem.ip());
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn ip(texto: &str) -> IpAddr {
        texto.parse().unwrap()
    }

    #[test]
    fn responde_a_rede_local() {
        for origem in [
            "10.1.2.3",
            "172.16.0.9",
            "192.168.0.5",
            "169.254.1.1",
            "127.0.0.1",
        ] {
            let resposta = responder(PERGUNTA, ip(origem), "MEU-PC").unwrap();
            assert_eq!(resposta, r#"{"v":1,"name":"MEU-PC","port":47811}"#);
        }
    }

    #[test]
    fn ignora_a_internet() {
        for origem in ["8.8.8.8", "172.32.0.1", "192.169.0.1", "::1"] {
            assert!(responder(PERGUNTA, ip(origem), "PC").is_none());
        }
    }

    #[test]
    fn ignora_pacotes_invalidos() {
        let ruins: [&[u8]; 5] = [
            b"",
            b"oi",
            b"MINHAWEBCAM_DISCOVER 2",
            b"MINHAWEBCAM_DISCOVER 1 ",
            &[0xFF; 64],
        ];
        for pacote in ruins {
            assert!(responder(pacote, ip("192.168.0.5"), "PC").is_none());
        }
    }

    #[test]
    fn limpa_o_nome() {
        assert_eq!(nome_seguro("a\"b\\c d\n"), "abcd");
        assert_eq!(nome_seguro("\"\""), "PC");
        assert_eq!(nome_seguro(&"x".repeat(200)).len(), 63);
    }

    #[test]
    fn servidor_sobrevive_a_pacote_ruim() {
        let servidor = UdpSocket::bind("127.0.0.1:0").unwrap();
        let endereco = servidor.local_addr().unwrap();
        std::thread::spawn(move || servir(&servidor, "TESTE"));

        let cliente = UdpSocket::bind("127.0.0.1:0").unwrap();
        cliente
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        cliente.send_to(&[0u8; 5000], endereco).unwrap();
        cliente.send_to(PERGUNTA, endereco).unwrap();

        let mut buffer = [0u8; 512];
        let (tamanho, _) = cliente.recv_from(&mut buffer).unwrap();
        assert!(buffer[..tamanho].starts_with(br#"{"v":1,"name":"TESTE""#));
    }
}

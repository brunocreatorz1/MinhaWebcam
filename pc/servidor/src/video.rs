//! Recebe o video de um celular autenticado e mostra quanto esta chegando.

use std::io::{self, Write};
use std::net::{IpAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use aws_lc_rs::rand;
use midia::{DATAGRAMA_MAXIMO, Receptor};
use pareamento::para_hex;
use serde_json::{Value, json};

/// A recepcao dura enquanto este valor existir (junto com a conexao TLS).
pub struct Recepcao {
    parar: Arc<AtomicBool>,
    /// Quadros completos recebidos ate agora.
    pub quadros: Arc<AtomicU64>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Recepcao {
    fn drop(&mut self) {
        self.parar.store(true, Ordering::SeqCst);
        // Espera a linha do video terminar antes das proximas mensagens.
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Abre uma porta UDP e monta o `start_stream` com sessao e chave novas.
pub fn iniciar(celular: IpAddr) -> io::Result<(Recepcao, Value)> {
    let mut chave = [0u8; 32];
    let mut sessao = [0u8; 4];
    rand::fill(&mut chave).map_err(|_| io::Error::other("sem numeros aleatorios"))?;
    rand::fill(&mut sessao).map_err(|_| io::Error::other("sem numeros aleatorios"))?;
    let sessao = u32::from_be_bytes(sessao);

    let socket = crate::porta::udp_video()?;
    socket.set_read_timeout(Some(Duration::from_millis(200)))?;
    let inicio = json!({
        "type": "start_stream",
        "codec": "h264",
        "width": 1280,
        "height": 720,
        "fps": 30,
        "bitrate": 6_000_000,
        "port": socket.local_addr()?.port(),
        "session": sessao,
        "key": para_hex(&chave),
    });

    let mut recepcao = Recepcao {
        parar: Arc::new(AtomicBool::new(false)),
        quadros: Arc::new(AtomicU64::new(0)),
        thread: None,
    };
    let (parar, quadros) = (recepcao.parar.clone(), recepcao.quadros.clone());
    let receptor = Receptor::novo(&chave, sessao);
    recepcao.thread = Some(std::thread::spawn(move || {
        receber(&socket, celular, receptor, &parar, &quadros)
    }));
    Ok((recepcao, inicio))
}

fn receber(
    socket: &UdpSocket,
    celular: IpAddr,
    mut receptor: Receptor,
    parar: &AtomicBool,
    total: &AtomicU64,
) {
    // Um byte a mais para perceber datagramas maiores que o permitido.
    let mut buffer = [0u8; DATAGRAMA_MAXIMO + 1];
    let mut marco = Instant::now();
    let (mut quadros, mut bytes, mut perdidos) = (0u64, 0u64, 0u64);
    let mut ultimo: Option<u32> = None;
    let mut mostrou = false;

    while !parar.load(Ordering::SeqCst) {
        if let Ok((tamanho, origem)) = socket.recv_from(&mut buffer)
            && origem.ip() == celular
            && let Some(quadro) = receptor.receber(&buffer[..tamanho])
        {
            if let Some(anterior) = ultimo {
                perdidos += u64::from(quadro.numero.saturating_sub(anterior + 1));
            }
            ultimo = Some(quadro.numero);
            quadros += 1;
            bytes += quadro.dados.len() as u64;
            total.fetch_add(1, Ordering::SeqCst);
        }

        let passou = marco.elapsed().as_millis() as u64;
        if passou >= 1000 {
            let texto = format!(
                "Video: {} quadros/s, {} kbps, {perdidos} perdidos",
                quadros * 1000 / passou,
                bytes * 8 / passou
            );
            // `\r` volta ao inicio da linha; os espacos apagam o texto anterior.
            print!("\r{texto:<60}");
            let _ = io::stdout().flush();
            mostrou = true;
            marco = Instant::now();
            (quadros, bytes, perdidos) = (0, 0, 0);
        }
    }
    if mostrou {
        println!();
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use midia::Emissor;
    use pareamento::de_hex;

    #[test]
    fn conta_os_quadros_que_chegam() {
        let (recepcao, inicio) = iniciar([127, 0, 0, 1].into()).unwrap();
        let chave: [u8; 32] = de_hex(inicio["key"].as_str().unwrap())
            .unwrap()
            .try_into()
            .unwrap();
        let sessao = inicio["session"].as_u64().unwrap() as u32;
        let porta = inicio["port"].as_u64().unwrap() as u16;
        let mut emissor = Emissor::novo(&chave, sessao);

        let celular = UdpSocket::bind("127.0.0.1:0").unwrap();
        for pacote in emissor.pacotes(&[9; 5000], true, 0).unwrap() {
            celular.send_to(&pacote, ("127.0.0.1", porta)).unwrap();
        }
        let fim = Instant::now() + Duration::from_secs(3);
        while recepcao.quadros.load(Ordering::SeqCst) == 0 && Instant::now() < fim {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(recepcao.quadros.load(Ordering::SeqCst), 1);
    }
}

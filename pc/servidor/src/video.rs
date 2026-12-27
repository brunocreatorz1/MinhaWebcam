//! Recebe o video de um celular autenticado, decodifica e publica na ponte
//! para a camera virtual, mostrando quanto esta chegando.

use std::io::{self, Write};
use std::net::{IpAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use aws_lc_rs::rand;
use decodificador::Decodificador;
use midia::{DATAGRAMA_MAXIMO, Quadro, Receptor};
use pareamento::para_hex;
use serde_json::{Value, json};

/// A recepcao dura enquanto este valor existir (junto com a conexao TLS).
pub struct Recepcao {
    parar: Arc<AtomicBool>,
    /// Quadros completos recebidos ate agora.
    pub quadros: Arc<AtomicU64>,
    /// Quantas vezes ja pedimos um keyframe novo ao celular.
    pub pedidos_de_keyframe: Arc<AtomicU64>,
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

/// Qualidade combinada entre o celular e o PC para esta sessao.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Qualidade {
    pub largura: u32,
    pub altura: u32,
    pub fps: u32,
    pub bitrate: u32,
}

/// Tamanhos que sabemos usar, na ordem de preferencia. 720p vem primeiro
/// porque e o tamanho nativo da camera virtual; os outros sao reescalados
/// na ponte. Todos sao 16:9 com lados pares, como o NV12 pede.
const PREFERENCIA: [(u32, u32); 5] = [
    (1280, 720),
    (1920, 1080),
    (960, 540),
    (854, 480),
    (640, 360),
];

/// Le o `capabilities` do celular e escolhe a qualidade da sessao.
///
/// Sem lista de tamanhos (app antigo), vale o padrao 1280x720 a 30 fps.
/// Devolve `None` so se o celular disser que nao fala H.264.
pub fn escolher(capabilities: &Value) -> Option<Qualidade> {
    let codecs = capabilities["codecs"].as_array();
    let fala_h264 = codecs.is_none_or(|lista| lista.iter().any(|c| c == "h264"));
    let cameras: Vec<Vec<(u32, u32)>> = capabilities["cameras"]
        .as_array()
        .map(|lista| {
            lista
                .iter()
                .filter_map(|camera| camera["sizes"].as_array())
                .map(|tamanhos| {
                    tamanhos
                        .iter()
                        .filter_map(|t| {
                            let par = t.as_array()?;
                            Some((
                                u32::try_from(par.first()?.as_u64()?).ok()?,
                                u32::try_from(par.get(1)?.as_u64()?).ok()?,
                            ))
                        })
                        .collect()
                })
                .filter(|tamanhos: &Vec<(u32, u32)>| !tamanhos.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let max_fps = capabilities["max_fps"]
        .as_u64()
        .and_then(|fps| u32::try_from(fps).ok());
    // Tamanho que o usuario escolheu no app, se escolheu algum.
    let preferido = capabilities["prefer"].as_array().and_then(|par| {
        Some((
            u32::try_from(par.first()?.as_u64()?).ok()?,
            u32::try_from(par.get(1)?.as_u64()?).ok()?,
        ))
    });
    escolher_de(fala_h264, &cameras, max_fps, preferido)
}

/// A escolha em si, separada da leitura do JSON para poder testar.
fn escolher_de(
    fala_h264: bool,
    cameras: &[Vec<(u32, u32)>],
    max_fps: Option<u32>,
    preferido: Option<(u32, u32)>,
) -> Option<Qualidade> {
    if !fala_h264 {
        return None;
    }
    // Um tamanho que todas as cameras aceitam: trocar de camera no meio
    // da transmissao nao pode quebrar o codificador.
    let comuns: Vec<(u32, u32)> = match cameras.split_first() {
        Some((primeira, resto)) => primeira
            .iter()
            .copied()
            .filter(|tamanho| resto.iter().all(|camera| camera.contains(tamanho)))
            .collect(),
        None => Vec::new(),
    };
    let candidatos: Vec<(u32, u32)> = if comuns.is_empty() {
        cameras.iter().flatten().copied().collect()
    } else {
        comuns
    };
    // O usuario mandou: se o tamanho escolhido couber nas cameras, e
    // ele; se nao couber, o maior que couber sem passar dele.
    let do_usuario = preferido.and_then(|querido| {
        if candidatos.contains(&querido) {
            Some(querido)
        } else {
            candidatos
                .iter()
                .copied()
                .filter(|(l, a)| l % 2 == 0 && a % 2 == 0 && *a <= querido.1)
                .max_by_key(|(l, a)| u64::from(*l) * u64::from(*a))
                .or_else(|| {
                    candidatos
                        .iter()
                        .copied()
                        .filter(|(l, a)| l % 2 == 0 && a % 2 == 0)
                        .min_by_key(|(l, a)| u64::from(*l) * u64::from(*a))
                })
        }
    });
    let (largura, altura) = do_usuario
        .or_else(|| {
            PREFERENCIA
                .iter()
                .copied()
                .find(|tamanho| candidatos.contains(tamanho))
        })
        .or_else(|| {
            // Fora da escada: o maior tamanho par ate 1080p que ofereceram.
            candidatos
                .iter()
                .copied()
                .filter(|(l, a)| l % 2 == 0 && a % 2 == 0 && *l <= 1920 && *a <= 1080)
                .max_by_key(|(l, a)| u64::from(*l) * u64::from(*a))
        })
        .unwrap_or((1280, 720));
    let fps = max_fps.unwrap_or(30).clamp(10, 30);
    // Bitrate de referencia a 30 fps, proporcional se o fps for menor.
    let base = match altura {
        1080 => 10_000_000,
        720 => 6_000_000,
        540 => 3_500_000,
        480 => 2_500_000,
        360 => 1_200_000,
        _ => (u64::from(largura) * u64::from(altura) * 30 * 22 / 100)
            .clamp(800_000, 12_000_000) as u32,
    };
    Some(Qualidade {
        largura,
        altura,
        fps,
        bitrate: base * fps / 30,
    })
}

/// Abre uma porta UDP e monta o `start_stream` com sessao e chave novas.
pub fn iniciar(celular: IpAddr, qualidade: &Qualidade) -> io::Result<(Recepcao, Value)> {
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
        "width": qualidade.largura,
        "height": qualidade.altura,
        "fps": qualidade.fps,
        "bitrate": qualidade.bitrate,
        "port": socket.local_addr()?.port(),
        "session": sessao,
        "key": para_hex(&chave),
    });

    let mut recepcao = Recepcao {
        parar: Arc::new(AtomicBool::new(false)),
        quadros: Arc::new(AtomicU64::new(0)),
        pedidos_de_keyframe: Arc::new(AtomicU64::new(0)),
        thread: None,
    };
    let (parar, quadros, pedidos) = (
        recepcao.parar.clone(),
        recepcao.quadros.clone(),
        recepcao.pedidos_de_keyframe.clone(),
    );
    let receptor = Receptor::novo(&chave, sessao);
    recepcao.thread = Some(std::thread::spawn(move || {
        receber(&socket, celular, receptor, &parar, &quadros, &pedidos)
    }));
    Ok((recepcao, inicio))
}

/// Decodifica so o que faz sentido: depois de uma perda, os quadros seguintes
/// dependem do que faltou, entao espera o proximo keyframe.
struct Imagens {
    decodificador: Option<Decodificador>,
    esperando_keyframe: bool,
    largura: u32,
    altura: u32,
}

impl Imagens {
    fn novo() -> Self {
        let decodificador = Decodificador::novo()
            .inspect_err(|erro| println!("Sem decodificador de video: {erro}"))
            .ok();
        Self {
            decodificador,
            esperando_keyframe: true,
            largura: 0,
            altura: 0,
        }
    }

    /// Devolve quantas imagens sairam deste quadro.
    fn decodificar(&mut self, quadro: &Quadro, houve_perda: bool) -> u64 {
        self.esperando_keyframe |= houve_perda;
        if self.esperando_keyframe && !quadro.keyframe {
            return 0;
        }
        self.esperando_keyframe = false;
        let Some(decodificador) = self.decodificador.as_mut() else {
            return 0;
        };
        match decodificador.decodificar(&quadro.dados, quadro.tempo_us) {
            Ok(imagens) => {
                if let Some(imagem) = imagens.last() {
                    (self.largura, self.altura) = (imagem.largura, imagem.altura);
                    crate::ponte::publicar(imagem.largura, imagem.altura, &imagem.dados);
                }
                imagens.len() as u64
            }
            Err(erro) => {
                println!("\nFalha ao decodificar: {erro}");
                self.esperando_keyframe = true;
                0
            }
        }
    }
}

fn receber(
    socket: &UdpSocket,
    celular: IpAddr,
    mut receptor: Receptor,
    parar: &AtomicBool,
    total: &AtomicU64,
    pedidos_de_keyframe: &AtomicU64,
) {
    // Um byte a mais para perceber datagramas maiores que o permitido.
    let mut buffer = [0u8; DATAGRAMA_MAXIMO + 1];
    let mut marco = Instant::now();
    let (mut quadros, mut bytes, mut perdidos) = (0u64, 0u64, 0u64);
    let mut ultimo: Option<u32> = None;
    let mut mostrou = false;
    let mut imagens = Imagens::novo();
    let mut decodificados = 0u64;
    // No maximo um pedido de keyframe a cada meio segundo.
    let mut ultimo_pedido = Instant::now() - Duration::from_secs(1);

    while !parar.load(Ordering::SeqCst) {
        if let Ok((tamanho, origem)) = socket.recv_from(&mut buffer)
            && origem.ip() == celular
            && let Some(quadro) = receptor.receber(&buffer[..tamanho])
        {
            let faltaram = ultimo.map_or(0, |a| quadro.numero.saturating_sub(a + 1));
            perdidos += u64::from(faltaram);
            ultimo = Some(quadro.numero);
            quadros += 1;
            bytes += quadro.dados.len() as u64;
            total.fetch_add(1, Ordering::SeqCst);
            decodificados += imagens.decodificar(&quadro, faltaram > 0);
            // Perdeu pacote ou falhou a decodificacao: pede um keyframe
            // novo em vez de esperar o periodico de 2 segundos.
            if imagens.esperando_keyframe
                && ultimo_pedido.elapsed() >= Duration::from_millis(500)
            {
                ultimo_pedido = Instant::now();
                pedidos_de_keyframe.fetch_add(1, Ordering::SeqCst);
                println!("\nPerda de pacotes: pedindo keyframe ao celular.");
            }
        }

        let passou = marco.elapsed().as_millis() as u64;
        if passou >= 1000 {
            let texto = format!(
                "Video: {} quadros/s, {} kbps, {perdidos} perdidos, {} decodificados {}x{}",
                quadros * 1000 / passou,
                bytes * 8 / passou,
                decodificados * 1000 / passou,
                imagens.largura,
                imagens.altura
            );
            // `\r` volta ao inicio da linha; os espacos apagam o texto anterior.
            print!("\r{texto:<78}");
            let _ = io::stdout().flush();
            mostrou = true;
            marco = Instant::now();
            (quadros, bytes, perdidos, decodificados) = (0, 0, 0, 0);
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
    fn sem_capabilities_vale_o_padrao() {
        let q = escolher(&json!({"type": "capabilities"})).unwrap();
        assert_eq!((q.largura, q.altura, q.fps, q.bitrate), (1280, 720, 30, 6_000_000));
    }

    #[test]
    fn prefere_720p_e_respeita_as_duas_cameras() {
        // A frontal nao tem 1080p: 720p e o maior tamanho comum util.
        let frontal = vec![(1280, 720), (640, 360)];
        let traseira = vec![(1920, 1080), (1280, 720)];
        let q = escolher_de(true, &[frontal, traseira], Some(30), None).unwrap();
        assert_eq!((q.largura, q.altura), (1280, 720));
    }

    #[test]
    fn sem_720p_sobe_para_1080p_e_sem_h264_recusa() {
        let q = escolher_de(true, &[vec![(1920, 1080), (854, 480)]], Some(24), None).unwrap();
        assert_eq!((q.largura, q.altura, q.fps), (1920, 1080, 24));
        assert_eq!(q.bitrate, 8_000_000);
        assert!(escolher_de(false, &[vec![(1280, 720)]], None, None).is_none());
    }

    #[test]
    fn respeita_a_qualidade_escolhida_no_app() {
        let cameras = [vec![(1920, 1080), (1280, 720), (854, 480)]];
        // Pediu 480p (Wi-Fi fraco): e 480p, mesmo tendo 720p.
        let q = escolher_de(true, &cameras, Some(30), Some((854, 480))).unwrap();
        assert_eq!((q.largura, q.altura, q.bitrate), (854, 480, 2_500_000));
        // Pediu 1080p mas a outra camera nao tem: cai para o maior comum.
        let cameras = [
            vec![(1920, 1080), (1280, 720)],
            vec![(1280, 720), (854, 480)],
        ];
        let q = escolher_de(true, &cameras, Some(30), Some((1920, 1080))).unwrap();
        assert_eq!((q.largura, q.altura), (1280, 720));
    }

    #[test]
    fn conta_os_quadros_que_chegam() {
        let qualidade = escolher(&json!({"type": "capabilities"})).unwrap();
        let (recepcao, inicio) = iniciar([127, 0, 0, 1].into(), &qualidade).unwrap();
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

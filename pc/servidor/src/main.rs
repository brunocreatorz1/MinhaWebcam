//! Servidor do MinhaWebcam: deixa-se encontrar na rede e aceita conexoes seguras.
//!
//! `servidor`            espera o celular
//! `servidor --procurar` procura servidores, como o celular fara
//! `servidor --testar`   conecta ao servidor deste PC e confere a seguranca
//! `servidor --parear N` pareia com o servidor deste PC usando o PIN N
//! `servidor --qr LINK`    pareia usando o link do QR Code
//! `servidor --reconectar` entra de novo sem PIN, como o celular pareado
//! `servidor --aparelhos`  lista os aparelhos pareados
//! `servidor --revogar X`  remove o aparelho de id X (ou "todos")

mod anuncio;
mod camera_virtual;
mod aparelhos;
mod cliente;
mod controle;
mod convite;
mod descoberta;
mod identidade;
mod ponte;
mod porta;
mod rede;
#[cfg(test)]
mod testes_de_conexao;
mod video;

use std::collections::BTreeSet;
use std::io;
use std::net::{SocketAddr, UdpSocket};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use aparelhos::Aparelhos;
use convite::Link;
use descoberta::{PERGUNTA, PORTA_CONTROLE, PORTA_DESCOBERTA};
use serde_json::{Value, json};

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
        println!("Broadcast UDP: nenhum servidor encontrado.");
    }
    for (ip, resposta) in achados {
        println!("Broadcast UDP: encontrado em {ip}: {resposta}");
    }

    let por_mdns = anuncio::procurar(Duration::from_secs(3))?;
    if por_mdns.is_empty() {
        println!("mDNS: nenhum servidor encontrado.");
    }
    for linha in por_mdns {
        println!("mDNS: encontrado {linha}");
    }
    Ok(())
}

fn esperar() -> io::Result<()> {
    let pasta = identidade::pasta_padrao()?;
    let identidade = identidade::carregar_ou_criar(&pasta)?;
    let contexto = controle::Contexto::novo(&identidade, &pasta)?;
    ponte::iniciar();
    // Um executavel so: o servidor cria a propria camera virtual.
    // O valor precisa continuar vivo; com `let _` a camera cairia na hora.
    let _camera = camera_virtual::iniciar();
    let controle = porta::tcp(PORTA_CONTROLE)?;
    let descoberta = porta::udp(PORTA_DESCOBERTA)?;
    let nome = std::env::var("COMPUTERNAME").unwrap_or_default();

    println!("Impressao digital deste PC: {}", contexto.impressao);
    mostrar_convite(&contexto);
    println!("Aguardando conexao (TCP {PORTA_CONTROLE}, UDP {PORTA_DESCOBERTA}). Ctrl+C encerra.");

    // Sem mDNS o broadcast continua funcionando, entao a falha so avisa.
    if let Err(erro) = anuncio::anunciar(nome.clone(), PORTA_CONTROLE) {
        println!("Anuncio mDNS desligado: {erro}");
    }
    std::thread::spawn(move || descoberta::servir(&descoberta, &nome));

    // QR Code novo sem apertar Enter: quando um aparelho autenticado
    // desconecta, quando leem um QR vencido/usado, ou quando o QR expira
    // sem ninguem conectado. Enter continua gerando um novo na hora.
    let (aviso, pedidos) = std::sync::mpsc::channel::<()>();
    contexto.definir_aviso(aviso);
    let para_os_pedidos = contexto.clone();
    std::thread::spawn(move || {
        while pedidos.recv().is_ok() {
            // Junta pedidos repetidos num so QR novo.
            while pedidos.try_recv().is_ok() {}
            para_os_pedidos.porteiro().novo_pin();
            mostrar_convite(&para_os_pedidos);
        }
    });
    let para_vigiar = contexto.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(15));
        if para_vigiar.autenticados() == 0 && !para_vigiar.convite.valido(Instant::now()) {
            para_vigiar.pedir_novo_convite();
        }
    });

    let para_o_teclado = contexto.clone();
    std::thread::spawn(move || {
        // Cada Enter gera um convite novo. Sem teclado, o laco termina.
        for linha in io::stdin().lines() {
            if linha.is_err() {
                break;
            }
            para_o_teclado.pedir_novo_convite();
        }
    });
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

/// Onde o "celular de teste" guarda a credencial. O app Android usara o
/// Android Keystore, que cifra a senha.
fn arquivo_do_celular_de_teste() -> io::Result<PathBuf> {
    Ok(identidade::pasta_padrao()?.join("celular-teste.json"))
}

fn guardar_no_celular_de_teste(
    impressao: &str,
    credencial: &aparelhos::Credencial,
) -> io::Result<()> {
    let dados = json!({
        "fp": impressao,
        "device": credencial.aparelho,
        "token": pareamento::para_hex(&credencial.senha),
    });
    std::fs::write(arquivo_do_celular_de_teste()?, dados.to_string())
}

fn apresentar(impressao: Option<&str>) -> io::Result<cliente::Canal> {
    apresentar_em(([127, 0, 0, 1], PORTA_CONTROLE).into(), impressao)
}

fn apresentar_em(endereco: SocketAddr, impressao: Option<&str>) -> io::Result<cliente::Canal> {
    let mut canal = cliente::conectar(endereco, impressao)?;
    controle::enviar(&mut canal, &json!({"type": "hello", "v": 1}))?;
    controle::receber(&mut canal)?;
    Ok(canal)
}

fn parear(pin: &str) -> io::Result<()> {
    if pin.len() != 6 || !pin.bytes().all(|b| b.is_ascii_digit()) {
        return Err(io::Error::other("o PIN tem exatamente 6 numeros"));
    }
    let mut canal = apresentar(None)?;
    let credencial = cliente::parear(&mut canal, pin, "Celular-de-teste")?;
    let impressao = canal
        .conn
        .peer_certificates()
        .and_then(|lista| lista.first())
        .map(|certificado| identidade::impressao_digital(certificado))
        .unwrap_or_default();
    guardar_no_celular_de_teste(&impressao, &credencial)?;
    println!("OK: pareado com o PIN.");
    Ok(())
}

/// Faz o que o celular fara depois de ler o QR Code.
fn parear_por_qr(texto: &str) -> io::Result<()> {
    let link = Link::ler(texto).ok_or_else(|| io::Error::other("link do QR Code invalido"))?;
    let mut ultimo_erro = io::Error::other("nenhum endereco respondeu");
    for ip in &link.enderecos {
        match apresentar_em((*ip, link.porta).into(), Some(&link.impressao)) {
            Ok(mut canal) => {
                let credencial = cliente::parear_qr(&mut canal, &link.codigo, "Celular-de-teste")?;
                guardar_no_celular_de_teste(&link.impressao, &credencial)?;
                println!("OK: pareado pelo QR Code em {ip}.");
                return Ok(());
            }
            Err(erro) => ultimo_erro = erro,
        }
    }
    Err(ultimo_erro)
}

/// Gera um convite novo e mostra o QR Code e o PIN.
fn mostrar_convite(contexto: &controle::Contexto) {
    let enderecos = rede::enderecos_locais();
    if enderecos.is_empty() {
        println!("Sem rede local: conecte o PC ao roteador para usar o QR Code.");
    } else {
        let link = Link {
            enderecos,
            porta: PORTA_CONTROLE,
            impressao: contexto.impressao.clone(),
            codigo: contexto.convite.gerar(Instant::now()),
        };
        if let Some(desenho) = link.desenho() {
            println!("\n{desenho}\n");
        }
        println!(
            "Link do QR Code (vale 5 minutos, uma unica vez):\n{}\n",
            link.texto()
        );
        for ip in &link.enderecos {
            println!("IP deste PC na rede: {ip}");
        }
    }
    println!("PIN de pareamento: {}", contexto.porteiro().pin());
    println!("Aperte Enter para gerar um novo QR Code e um novo PIN.");
}

fn reconectar() -> io::Result<()> {
    let texto = std::fs::read(arquivo_do_celular_de_teste()?)
        .map_err(|_| io::Error::other("pareie primeiro, com --parear"))?;
    let dados: Value = serde_json::from_slice(&texto)?;
    let (Some(impressao), Some(aparelho), Some(senha)) = (
        dados["fp"].as_str(),
        dados["device"].as_str(),
        dados["token"].as_str().and_then(pareamento::de_hex),
    ) else {
        return Err(io::Error::other("credencial salva danificada"));
    };
    let mut canal = apresentar(Some(impressao))?;
    let credencial = aparelhos::Credencial {
        aparelho: aparelho.to_string(),
        senha,
    };
    cliente::autenticar(&mut canal, &credencial)?;
    println!("OK: reconectado sem PIN.");
    Ok(())
}

fn listar_aparelhos() -> io::Result<()> {
    let lista = Aparelhos::em(&identidade::pasta_padrao()?).listar()?;
    if lista.is_empty() {
        println!("Nenhum aparelho pareado.");
    }
    for (id, nome) in lista {
        println!("{id}  {nome}");
    }
    Ok(())
}

fn revogar(alvo: &str) -> io::Result<()> {
    let quantos = Aparelhos::em(&identidade::pasta_padrao()?).revogar(alvo)?;
    println!("Aparelhos removidos: {quantos}");
    Ok(())
}

fn main() -> ExitCode {
    let mut argumentos = std::env::args().skip(1);
    let resultado = match argumentos.next().as_deref() {
        None => esperar(),
        Some("--procurar") => procurar(),
        Some("--testar") => testar(),
        Some("--parear") => parear(&argumentos.next().unwrap_or_default()),
        Some("--reconectar") => reconectar(),
        Some("--qr") => parear_por_qr(&argumentos.next().unwrap_or_default()),
        Some("--aparelhos") => listar_aparelhos(),
        Some("--revogar") => revogar(&argumentos.next().unwrap_or_default()),
        Some(_) => {
            println!(
                "Uso: servidor [--procurar | --testar | --parear PIN | --qr LINK | --reconectar | --aparelhos | --revogar ID]"
            );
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

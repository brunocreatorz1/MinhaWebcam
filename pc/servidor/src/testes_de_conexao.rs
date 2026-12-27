//! Testes com conexoes TLS de verdade, dentro do proprio computador.

use std::io::{Read, Write};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::aparelhos::Credencial;
use crate::cliente::{Canal, autenticar, conectar, parear, parear_qr};
use crate::controle::{self, Contexto, enviar, receber};
use crate::identidade;

fn pasta_temporaria(nome: &str) -> PathBuf {
    let pasta = std::env::temp_dir().join(format!("minhawebcam-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pasta);
    pasta
}

fn ligar_servidor(nome: &str) -> (SocketAddr, String, Arc<Contexto>) {
    let pasta = pasta_temporaria(nome);
    let identidade = identidade::carregar_ou_criar(&pasta).unwrap();
    let contexto = Contexto::novo(&identidade, &pasta).unwrap();
    let porta = crate::porta::tcp(0).unwrap();
    let mut endereco = porta.local_addr().unwrap();
    endereco.set_ip([127, 0, 0, 1].into());
    let para_o_servidor = contexto.clone();
    std::thread::spawn(move || controle::servir(&porta, para_o_servidor));
    let _ = std::fs::remove_dir_all(&pasta);
    (endereco, contexto.impressao.clone(), contexto)
}

fn pedir(canal: &mut Canal, mensagem: Value) -> Value {
    enviar(canal, &mensagem).unwrap();
    receber(canal).unwrap()
}

#[test]
fn hello_e_ping() {
    let (endereco, impressao, _) = ligar_servidor("ping");
    let mut canal = conectar(endereco, Some(&impressao)).unwrap();
    assert_eq!(
        pedir(&mut canal, json!({"type": "hello", "v": 1}))["type"],
        "hello"
    );
    assert_eq!(pedir(&mut canal, json!({"type": "ping"}))["type"], "pong");
}

#[test]
fn recusa_certificado_desconhecido() {
    let (endereco, _, _) = ligar_servidor("falso");
    let mut canal = conectar(endereco, Some(&"0".repeat(64))).unwrap();
    assert!(enviar(&mut canal, &json!({"type": "hello", "v": 1})).is_err());
}

#[test]
fn comando_antes_do_hello_encerra() {
    let (endereco, impressao, _) = ligar_servidor("ordem");
    let mut canal = conectar(endereco, Some(&impressao)).unwrap();
    assert_eq!(pedir(&mut canal, json!({"type": "ping"}))["type"], "error");
    assert!(receber(&mut canal).is_err());
}

#[test]
fn pacotes_quebrados_encerram_sem_derrubar_o_servidor() {
    let (endereco, impressao, _) = ligar_servidor("lixo");
    let ruins: [&[u8]; 3] = [
        &[0xFF, 0xFF, 0xFF, 0xFF], // diz ter 4 GB
        &[0, 0, 0, 0],             // vazio
        &[0, 0, 0, 2, b'{', b'{'], // JSON quebrado
    ];
    for pacote in ruins {
        let mut canal = conectar(endereco, Some(&impressao)).unwrap();
        canal.write_all(pacote).unwrap();
        let mut resto = [0u8; 16];
        assert!(!matches!(canal.read(&mut resto), Ok(n) if n > 0));
    }
    let mut canal = conectar(endereco, Some(&impressao)).unwrap();
    assert_eq!(
        pedir(&mut canal, json!({"type": "hello", "v": 1}))["type"],
        "hello"
    );
}

#[test]
fn identidade_nao_muda_entre_aberturas() {
    let pasta = pasta_temporaria("identidade");
    let primeira = identidade::carregar_ou_criar(&pasta).unwrap();
    let segunda = identidade::carregar_ou_criar(&pasta).unwrap();
    assert_eq!(primeira.certificado, segunda.certificado);
    let _ = std::fs::remove_dir_all(&pasta);
}

fn apresentar(endereco: SocketAddr) -> Canal {
    let mut canal = conectar(endereco, None).unwrap();
    pedir(&mut canal, json!({"type": "hello", "v": 1}));
    canal
}

/// Um PIN de 6 digitos com certeza diferente do correto.
fn outro_pin(certo: &str) -> &'static str {
    if certo == "000000" {
        "000001"
    } else {
        "000000"
    }
}

#[test]
fn pin_certo_pareia_e_muda_o_pin() {
    let (endereco, _, contexto) = ligar_servidor("pin-certo");
    let pin = contexto.porteiro().pin().to_string();
    let mut canal = apresentar(endereco);
    parear(&mut canal, &pin, "teste").unwrap();
    assert_eq!(pedir(&mut canal, json!({"type": "ping"}))["type"], "pong");
    assert_ne!(contexto.porteiro().pin(), pin);
}

#[test]
fn cinco_erros_bloqueiam_ate_o_pin_certo() {
    let (endereco, _, contexto) = ligar_servidor("bloqueio");
    for _ in 0..5 {
        let pin = contexto.porteiro().pin().to_string();
        let erro = parear(&mut apresentar(endereco), outro_pin(&pin), "x")
            .err()
            .unwrap();
        assert_eq!(erro.to_string(), "PIN errado");
    }
    let pin = contexto.porteiro().pin().to_string();
    let erro = parear(&mut apresentar(endereco), &pin, "x").err().unwrap();
    assert!(erro.to_string().starts_with("bloqueado"));
}

#[test]
fn mensagem_de_pareamento_invalida_encerra() {
    let (endereco, _, _) = ligar_servidor("pake-ruim");
    for ruim in [json!("zz"), json!("00"), json!("ff".repeat(33)), json!(7)] {
        let mut canal = apresentar(endereco);
        let resposta = pedir(&mut canal, json!({"type": "pair", "pake": ruim}));
        assert_eq!(resposta["type"], "error");
    }
}

fn parear_novo(endereco: SocketAddr, contexto: &Contexto) -> Credencial {
    let pin = contexto.porteiro().pin().to_string();
    parear(&mut apresentar(endereco), &pin, "Meu\ncelular").unwrap()
}

#[test]
fn reconecta_sem_pin_e_revogacao_bloqueia() {
    let (endereco, impressao, contexto) = ligar_servidor("auth");
    let credencial = parear_novo(endereco, &contexto);

    let mut canal = conectar(endereco, Some(&impressao)).unwrap();
    pedir(&mut canal, json!({"type": "hello", "v": 1}));
    autenticar(&mut canal, &credencial).unwrap();
    assert_eq!(pedir(&mut canal, json!({"type": "ping"}))["type"], "pong");

    assert_eq!(contexto.aparelhos.revogar("todos").unwrap(), 1);
    assert!(autenticar(&mut apresentar(endereco), &credencial).is_err());
}

#[test]
fn senha_errada_ou_de_outro_aparelho_e_recusada() {
    let (endereco, _, contexto) = ligar_servidor("auth-ruim");
    let primeiro = parear_novo(endereco, &contexto);
    let segundo = parear_novo(endereco, &contexto);
    let misturada = Credencial {
        aparelho: primeiro.aparelho.clone(),
        senha: segundo.senha.clone(),
    };
    assert!(autenticar(&mut apresentar(endereco), &misturada).is_err());
    autenticar(&mut apresentar(endereco), &primeiro).unwrap();

    // Remover um nao afeta o outro.
    assert_eq!(contexto.aparelhos.revogar(&primeiro.aparelho).unwrap(), 1);
    assert!(autenticar(&mut apresentar(endereco), &primeiro).is_err());
    autenticar(&mut apresentar(endereco), &segundo).unwrap();
}

#[test]
fn qr_pareia_uma_unica_vez() {
    let (endereco, impressao, contexto) = ligar_servidor("qr");
    let codigo = contexto.convite.gerar(std::time::Instant::now());

    let abrir = || {
        let mut canal = conectar(endereco, Some(&impressao)).unwrap();
        pedir(&mut canal, json!({"type": "hello", "v": 1}));
        canal
    };
    let credencial = parear_qr(&mut abrir(), &codigo, "teste").unwrap();
    autenticar(&mut abrir(), &credencial).unwrap();
    assert!(parear_qr(&mut abrir(), &codigo, "teste").is_err());
}

#[test]
fn video_so_depois_de_autenticar() {
    let (endereco, _, contexto) = ligar_servidor("video");

    let mut intruso = apresentar(endereco);
    let resposta = pedir(&mut intruso, json!({"type": "capabilities"}));
    assert_eq!(resposta["type"], "error");

    let credencial = parear_novo(endereco, &contexto);
    let mut canal = apresentar(endereco);
    autenticar(&mut canal, &credencial).unwrap();
    let resposta = pedir(&mut canal, json!({"type": "capabilities"}));
    assert_eq!(resposta["type"], "start_stream");
    assert!(resposta["port"].as_u64().unwrap() > 0);
    assert_eq!(resposta["key"].as_str().unwrap().len(), 64);
}

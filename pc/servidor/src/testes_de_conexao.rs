//! Testes com conexoes TLS de verdade, dentro do proprio computador.

use std::io::{Read, Write};
use std::net::SocketAddr;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::cliente::{Canal, conectar};
use crate::controle::{self, enviar, receber};
use crate::identidade::{self, impressao_digital};

fn pasta_temporaria(nome: &str) -> PathBuf {
    let pasta = std::env::temp_dir().join(format!("minhawebcam-{nome}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&pasta);
    pasta
}

fn ligar_servidor(nome: &str) -> (SocketAddr, String) {
    let pasta = pasta_temporaria(nome);
    let identidade = identidade::carregar_ou_criar(&pasta).unwrap();
    let configuracao = controle::configurar(&identidade).unwrap();
    let porta = crate::porta::tcp(0).unwrap();
    let mut endereco = porta.local_addr().unwrap();
    endereco.set_ip([127, 0, 0, 1].into());
    std::thread::spawn(move || controle::servir(&porta, configuracao));
    let _ = std::fs::remove_dir_all(&pasta);
    (endereco, impressao_digital(&identidade.certificado))
}

fn pedir(canal: &mut Canal, mensagem: Value) -> Value {
    enviar(canal, &mensagem).unwrap();
    receber(canal).unwrap()
}

#[test]
fn hello_e_ping() {
    let (endereco, impressao) = ligar_servidor("ping");
    let mut canal = conectar(endereco, &impressao).unwrap();
    assert_eq!(
        pedir(&mut canal, json!({"type": "hello", "v": 1}))["type"],
        "hello"
    );
    assert_eq!(pedir(&mut canal, json!({"type": "ping"}))["type"], "pong");
}

#[test]
fn recusa_certificado_desconhecido() {
    let (endereco, _) = ligar_servidor("falso");
    let mut canal = conectar(endereco, &"0".repeat(64)).unwrap();
    assert!(enviar(&mut canal, &json!({"type": "hello", "v": 1})).is_err());
}

#[test]
fn comando_antes_do_hello_encerra() {
    let (endereco, impressao) = ligar_servidor("ordem");
    let mut canal = conectar(endereco, &impressao).unwrap();
    assert_eq!(pedir(&mut canal, json!({"type": "ping"}))["type"], "error");
    assert!(receber(&mut canal).is_err());
}

#[test]
fn pacotes_quebrados_encerram_sem_derrubar_o_servidor() {
    let (endereco, impressao) = ligar_servidor("lixo");
    let ruins: [&[u8]; 3] = [
        &[0xFF, 0xFF, 0xFF, 0xFF], // diz ter 4 GB
        &[0, 0, 0, 0],             // vazio
        &[0, 0, 0, 2, b'{', b'{'], // JSON quebrado
    ];
    for pacote in ruins {
        let mut canal = conectar(endereco, &impressao).unwrap();
        canal.write_all(pacote).unwrap();
        let mut resto = [0u8; 16];
        assert!(!matches!(canal.read(&mut resto), Ok(n) if n > 0));
    }
    let mut canal = conectar(endereco, &impressao).unwrap();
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

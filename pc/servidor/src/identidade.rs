//! A "identidade" do PC: certificado e chave privada, criados na primeira vez.
//! Ficam na pasta de dados do usuario, nunca dentro do projeto.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::{fs, fs::OpenOptions};

pub struct Identidade {
    pub certificado: Vec<u8>,
    pub chave: Vec<u8>,
}

pub fn pasta_padrao() -> io::Result<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .map(|base| base.join("MinhaWebcam"))
        .ok_or_else(|| io::Error::other("pasta de dados do usuario nao encontrada"))
}

/// Impressao digital: resumo unico do certificado, que o celular vai conferir.
pub fn impressao_digital(certificado: &[u8]) -> String {
    let resumo = aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, certificado);
    resumo.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn gravar_novo(caminho: &Path, dados: &[u8]) -> io::Result<()> {
    // `create_new` nunca sobrescreve um arquivo existente.
    let mut arquivo = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(caminho)?;
    arquivo.write_all(dados)?;
    arquivo.sync_all()
}

/// Le a identidade salva ou cria uma nova.
pub fn carregar_ou_criar(pasta: &Path) -> io::Result<Identidade> {
    let arquivo_certificado = pasta.join("certificado.der");
    let arquivo_chave = pasta.join("chave.der");

    if arquivo_certificado.exists() && arquivo_chave.exists() {
        return Ok(Identidade {
            certificado: fs::read(arquivo_certificado)?,
            chave: fs::read(arquivo_chave)?,
        });
    }

    let gerado = rcgen::generate_simple_self_signed(vec!["minhawebcam.local".to_string()])
        .map_err(io::Error::other)?;
    let identidade = Identidade {
        certificado: gerado.cert.der().to_vec(),
        chave: gerado.signing_key.serialize_der(),
    };

    fs::create_dir_all(pasta)?;
    // Restos de uma criacao interrompida sao descartados.
    let _ = fs::remove_file(&arquivo_certificado);
    let _ = fs::remove_file(&arquivo_chave);
    gravar_novo(&arquivo_chave, &identidade.chave)?;
    gravar_novo(&arquivo_certificado, &identidade.certificado)?;
    Ok(identidade)
}

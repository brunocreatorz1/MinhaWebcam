//! Aparelhos pareados. O PC guarda somente o RESUMO (SHA-256) de cada senha
//! de aparelho: quem ler o arquivo nao consegue se passar pelo celular.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::{fs, fs::File};

use aws_lc_rs::{constant_time, digest, rand};
use pareamento::para_hex;
use serde_json::{Value, json};

use crate::descoberta::nome_seguro;

const MAXIMO: usize = 32;

/// O que o celular recebe ao parear e usa para se reconectar.
pub struct Credencial {
    pub aparelho: String,
    pub senha: Vec<u8>,
}

pub struct Aparelhos {
    arquivo: PathBuf,
    /// Impede duas conexoes de gravar o arquivo ao mesmo tempo.
    trava: Mutex<()>,
}

fn resumo(senha: &[u8]) -> String {
    para_hex(digest::digest(&digest::SHA256, senha).as_ref())
}

fn aleatorio(tamanho: usize) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0u8; tamanho];
    rand::fill(&mut bytes).map_err(|_| io::Error::other("sem numeros aleatorios"))?;
    Ok(bytes)
}

impl Aparelhos {
    pub fn em(pasta: &Path) -> Self {
        Self {
            arquivo: pasta.join("aparelhos.json"),
            trava: Mutex::new(()),
        }
    }

    // Le o arquivo a cada uso: assim uma revogacao vale imediatamente.
    fn ler(&self) -> io::Result<Vec<Value>> {
        let texto = match fs::read(&self.arquivo) {
            Ok(texto) => texto,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        // Arquivo estragado vira erro, para nunca apagar a lista sem avisar.
        serde_json::from_slice(&texto)
            .map_err(|_| io::Error::other("arquivo de aparelhos danificado"))
    }

    // Grava em um arquivo temporario e troca: uma queda nao corta a lista.
    fn gravar(&self, lista: &[Value]) -> io::Result<()> {
        if let Some(pasta) = self.arquivo.parent() {
            fs::create_dir_all(pasta)?;
        }
        let temporario = self.arquivo.with_extension("tmp");
        let mut arquivo = File::create(&temporario)?;
        arquivo.write_all(Value::from(lista.to_vec()).to_string().as_bytes())?;
        arquivo.sync_all()?;
        drop(arquivo);
        fs::rename(temporario, &self.arquivo)
    }

    /// Cria a credencial de um aparelho que acabou de provar que sabe o PIN.
    pub fn registrar(&self, nome: &str) -> io::Result<Credencial> {
        let _trava = self.trava.lock().unwrap_or_else(|e| e.into_inner());
        let mut lista = self.ler()?;
        // Lista cheia: sai o aparelho mais antigo.
        while lista.len() >= MAXIMO {
            lista.remove(0);
        }
        let aparelho = para_hex(&aleatorio(16)?);
        let senha = aleatorio(32)?;
        lista.push(json!({
            "id": aparelho,
            "nome": nome_seguro(nome),
            "resumo": resumo(&senha),
        }));
        self.gravar(&lista)?;
        Ok(Credencial { aparelho, senha })
    }

    pub fn confere(&self, aparelho: &str, senha: &[u8]) -> io::Result<bool> {
        let informado = resumo(senha);
        Ok(self.ler()?.iter().any(|item| {
            item["id"] == aparelho
                && item["resumo"].as_str().is_some_and(|guardado| {
                    constant_time::verify_slices_are_equal(
                        guardado.as_bytes(),
                        informado.as_bytes(),
                    )
                    .is_ok()
                })
        }))
    }

    /// Pares (id, nome).
    pub fn listar(&self) -> io::Result<Vec<(String, String)>> {
        let texto = |v: &Value| v.as_str().unwrap_or_default().to_string();
        Ok(self
            .ler()?
            .iter()
            .map(|item| (texto(&item["id"]), texto(&item["nome"])))
            .collect())
    }

    /// Remove um aparelho pelo id, ou todos com "todos". Devolve quantos.
    pub fn revogar(&self, alvo: &str) -> io::Result<usize> {
        let _trava = self.trava.lock().unwrap_or_else(|e| e.into_inner());
        let mut lista = self.ler()?;
        let antes = lista.len();
        lista.retain(|item| alvo != "todos" && item["id"] != alvo);
        self.gravar(&lista)?;
        Ok(antes - lista.len())
    }
}

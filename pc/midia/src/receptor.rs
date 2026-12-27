use std::collections::BTreeMap;

use aws_lc_rs::aead::{Aad, LessSafeKey};

use crate::*;

/// Quantos quadros incompletos podem esperar ao mesmo tempo.
const QUADROS_PENDENTES: usize = 3;
/// Janela contra repeticao, em pacotes (precisa caber o maior quadro).
const JANELA: u64 = 4096;

/// Um quadro completo, pronto para o decodificador.
#[derive(Debug, PartialEq)]
pub struct Quadro {
    pub numero: u32,
    pub tempo_us: u64,
    pub keyframe: bool,
    pub dados: Vec<u8>,
}

struct Montagem {
    tempo_us: u64,
    keyframe: bool,
    partes: Vec<Option<Vec<u8>>>,
    faltam: usize,
}

/// Lado que recebe.
pub struct Receptor {
    chave: LessSafeKey,
    sessao: u32,
    maior_sequencia: u64,
    vistas: Vec<u64>,
    pendentes: BTreeMap<u32, Montagem>,
    ultimo_entregue: Option<u32>,
}

impl Receptor {
    pub fn novo(chave: &[u8; 32], sessao: u32) -> Self {
        Self {
            chave: chave_aes(chave),
            sessao,
            maior_sequencia: 0,
            // Guarda sequencia + 1; zero significa posicao vazia.
            vistas: vec![0; JANELA as usize],
            pendentes: BTreeMap::new(),
            ultimo_entregue: None,
        }
    }

    /// Recebe um datagrama. Devolve um quadro quando ele fica completo.
    /// Pacote invalido, repetido, velho ou de outra sessao e ignorado.
    pub fn receber(&mut self, pacote: &[u8]) -> Option<Quadro> {
        if pacote.len() > DATAGRAMA_MAXIMO || pacote.len() <= TAMANHO_CABECALHO + TAMANHO_ETIQUETA {
            return None;
        }
        let (cabecalho, cifrado) = pacote.split_at(TAMANHO_CABECALHO);
        let u16_em = |i: usize| u16::from_be_bytes([cabecalho[i], cabecalho[i + 1]]) as usize;
        let u32_em = |i: usize| u32::from_be_bytes(cabecalho[i..i + 4].try_into().unwrap());
        let u64_em = |i: usize| u64::from_be_bytes(cabecalho[i..i + 8].try_into().unwrap());

        let (sessao, sequencia, numero) = (u32_em(4), u64_em(8), u32_em(24));
        let (indice, total, tamanho) = (u16_em(28), u16_em(30), u16_em(32));
        if cabecalho[0] != VERSAO
            || cabecalho[1] != TIPO_VIDEO
            || sessao != self.sessao
            || total == 0
            || total > FRAGMENTOS_MAXIMOS
            || indice >= total
            || tamanho + TAMANHO_ETIQUETA != cifrado.len()
            || self.repetida(sequencia)
        {
            return None;
        }

        // So daqui para baixo o conteudo e confiavel: a etiqueta confere.
        let mut dados = cifrado.to_vec();
        let claro = self
            .chave
            .open_in_place(nonce(sequencia), Aad::from(cabecalho), &mut dados)
            .ok()?
            .len();
        dados.truncate(claro);
        self.marcar(sequencia);

        // Quadro igual ou anterior ao ultimo entregue: atrasado.
        if self.ultimo_entregue.is_some_and(|ultimo| numero <= ultimo) {
            return None;
        }

        let montagem = self.pendentes.entry(numero).or_insert_with(|| Montagem {
            tempo_us: u64_em(16),
            keyframe: cabecalho[2] & FLAG_KEYFRAME != 0,
            partes: vec![None; total],
            faltam: total,
        });
        if montagem.partes.len() != total || montagem.partes[indice].is_some() {
            return None;
        }
        montagem.partes[indice] = Some(dados);
        montagem.faltam -= 1;

        if montagem.faltam > 0 {
            // Nada de fila: o quadro incompleto mais velho sai.
            while self.pendentes.len() > QUADROS_PENDENTES {
                self.pendentes.pop_first();
            }
            return None;
        }

        let montagem = self.pendentes.remove(&numero)?;
        self.ultimo_entregue = Some(numero);
        self.pendentes.retain(|&outro, _| outro > numero);
        Some(Quadro {
            numero,
            tempo_us: montagem.tempo_us,
            keyframe: montagem.keyframe,
            dados: montagem.partes.into_iter().flatten().flatten().collect(),
        })
    }

    fn repetida(&self, sequencia: u64) -> bool {
        sequencia == u64::MAX
            || sequencia.saturating_add(JANELA) <= self.maior_sequencia
            || self.vistas[(sequencia % JANELA) as usize] == sequencia + 1
    }

    fn marcar(&mut self, sequencia: u64) {
        self.maior_sequencia = self.maior_sequencia.max(sequencia);
        self.vistas[(sequencia % JANELA) as usize] = sequencia + 1;
    }
}

//! Ponte de video: recebe do servidor o ultimo quadro do celular.
//!
//! Uma linha de fundo le o Named Pipe `\\.\pipe\MinhaWebcamVideo` sem parar e
//! guarda o quadro mais recente. O fluxo da camera copia esse quadro quando
//! ele e novo (ate 2 segundos); sem video, voltam as barras coloridas.

use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_NONE, OPEN_EXISTING, ReadFile,
};
use windows::core::w;

use crate::quadro::{ALTURA, LARGURA};

/// (quando chegou, NV12 compacto 1280x720)
static ATUAL: Mutex<Option<(Instant, Arc<Vec<u8>>)>> = Mutex::new(None);
static LEITOR: Once = Once::new();

/// Copia o quadro mais recente para `destino` (linhas de `passo` bytes).
/// Devolve `false` se nao ha video novo; ai quem chama desenha as barras.
pub fn copiar_atual(destino: &mut [u8], passo: usize) -> bool {
    LEITOR.call_once(|| {
        std::thread::spawn(ler_sem_parar);
    });
    let quadro = {
        let atual = ATUAL.lock().unwrap_or_else(|e| e.into_inner());
        match &*atual {
            Some((quando, dados)) if quando.elapsed() <= Duration::from_secs(2) => {
                dados.clone()
            }
            _ => return false,
        }
    };
    if quadro.len() != LARGURA * ALTURA * 3 / 2 || passo < LARGURA {
        return false;
    }
    let (brilho, cor) = destino.split_at_mut(passo * ALTURA);
    for (linha, origem) in brilho
        .chunks_mut(passo)
        .zip(quadro[..LARGURA * ALTURA].chunks(LARGURA))
    {
        linha[..LARGURA].copy_from_slice(origem);
    }
    for (linha, origem) in cor
        .chunks_mut(passo)
        .take(ALTURA / 2)
        .zip(quadro[LARGURA * ALTURA..].chunks(LARGURA))
    {
        linha[..LARGURA].copy_from_slice(origem);
    }
    true
}

fn ler_sem_parar() {
    loop {
        if let Some(pipe) = conectar() {
            receber(pipe);
            // SAFETY: o pipe foi aberto em `conectar` e nao sera reusado.
            let _ = unsafe { CloseHandle(pipe) };
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

fn conectar() -> Option<HANDLE> {
    // SAFETY: nome valido; sem atributos de seguranca proprios.
    unsafe {
        CreateFileW(
            w!(r"\\.\pipe\MinhaWebcamVideo"),
            GENERIC_READ.0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
        .ok()
    }
}

/// Le quadros ate o servidor fechar o pipe.
fn receber(pipe: HANDLE) {
    let esperado = (LARGURA * ALTURA * 3 / 2) as u32;
    loop {
        let mut cabecalho = [0u8; 24];
        if !ler_exato(pipe, &mut cabecalho) {
            return;
        }
        let largura = u32::from_le_bytes(cabecalho[4..8].try_into().unwrap());
        let altura = u32::from_le_bytes(cabecalho[8..12].try_into().unwrap());
        let tamanho = u32::from_le_bytes(cabecalho[20..24].try_into().unwrap());
        if &cabecalho[0..4] != b"MWV1"
            || largura != LARGURA as u32
            || altura != ALTURA as u32
            || tamanho != esperado
        {
            return;
        }
        let mut dados = vec![0u8; tamanho as usize];
        if !ler_exato(pipe, &mut dados) {
            return;
        }
        let mut atual = ATUAL.lock().unwrap_or_else(|e| e.into_inner());
        *atual = Some((Instant::now(), Arc::new(dados)));
    }
}

fn ler_exato(pipe: HANDLE, destino: &mut [u8]) -> bool {
    let mut lidos = 0usize;
    while lidos < destino.len() {
        let mut agora = 0u32;
        // SAFETY: o pipe esta aberto e o destino e valido.
        let resultado = unsafe {
            ReadFile(
                pipe,
                Some(&mut destino[lidos..]),
                Some(&mut agora),
                None,
            )
        };
        if resultado.is_err() || agora == 0 {
            return false;
        }
        lidos += agora as usize;
    }
    true
}

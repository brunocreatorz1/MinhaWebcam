//! Ponte de video: entrega o ultimo quadro decodificado para a camera virtual.
//!
//! A DLL da camera roda dentro do servico de cameras do Windows (FrameServer,
//! como LOCAL SERVICE na Sessao 0), por isso a ligacao e um Named Pipe com
//! permissao para esse servico, e nao memoria compartilhada.
//!
//! Formato de cada quadro no pipe: cabecalho de 24 bytes
//! ("MWV1", largura, altura, sequencia, tamanho) seguido do NV12 compacto.

/// Tamanho que a camera virtual aceita.
pub const LARGURA: u32 = 1280;
pub const ALTURA: u32 = 720;

/// Prepara um quadro NV12 para a camera virtual: se ja estiver em
/// 1280x720, passa direto; outro tamanho par e reescalado (bilinear)
/// para 1280x720. E isso que permite negociar 1080p ou 480p com o
/// celular sem mudar o formato da camera virtual.
pub fn para_camera_virtual(largura: u32, altura: u32, dados: &[u8]) -> Option<Vec<u8>> {
    if largura == 0 || altura == 0 || largura % 2 != 0 || altura % 2 != 0 {
        return None;
    }
    if dados.len() != (largura as usize * altura as usize * 3 / 2) {
        return None;
    }
    if largura == LARGURA && altura == ALTURA {
        return Some(dados.to_vec());
    }
    let (lw, lh) = (largura as usize, altura as usize);
    let (dw, dh) = (LARGURA as usize, ALTURA as usize);
    let mut saida = escalar_plano(&dados[..lw * lh], lw, lh, dw, dh, 1);
    // Plano de cor: metade da largura e da altura, 2 bytes por pixel (UV).
    saida.extend(escalar_plano(&dados[lw * lh..], lw / 2, lh / 2, dw / 2, dh / 2, 2));
    Some(saida)
}

/// Reescala um plano com interpolacao bilinear. `bytes_por_pixel` e 1
/// para o brilho (Y) e 2 para a cor (UV entrelacado).
fn escalar_plano(
    origem: &[u8],
    lw: usize,
    lh: usize,
    dw: usize,
    dh: usize,
    bytes_por_pixel: usize,
) -> Vec<u8> {
    let mut destino = vec![0u8; dw * dh * bytes_por_pixel];
    for y in 0..dh {
        let sy = ((y as f32 + 0.5) * lh as f32 / dh as f32 - 0.5).clamp(0.0, (lh - 1) as f32);
        let y0 = sy.floor() as usize;
        let y1 = (y0 + 1).min(lh - 1);
        let fy = sy - y0 as f32;
        for x in 0..dw {
            let sx = ((x as f32 + 0.5) * lw as f32 / dw as f32 - 0.5).clamp(0.0, (lw - 1) as f32);
            let x0 = sx.floor() as usize;
            let x1 = (x0 + 1).min(lw - 1);
            let fx = sx - x0 as f32;
            for b in 0..bytes_por_pixel {
                let p = |xx: usize, yy: usize| {
                    f32::from(origem[(yy * lw + xx) * bytes_por_pixel + b])
                };
                let valor = p(x0, y0) * (1.0 - fx) * (1.0 - fy)
                    + p(x1, y0) * fx * (1.0 - fy)
                    + p(x0, y1) * (1.0 - fx) * fy
                    + p(x1, y1) * fx * fy;
                destino[(y * dw + x) * bytes_por_pixel + b] = valor.round() as u8;
            }
        }
    }
    destino
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn tamanho_nativo_passa_direto() {
        let quadro = vec![7u8; (LARGURA * ALTURA * 3 / 2) as usize];
        assert_eq!(para_camera_virtual(LARGURA, ALTURA, &quadro), Some(quadro));
    }

    #[test]
    fn outro_tamanho_e_reescalado() {
        // 640x360 todo cinza: continua cinza, agora em 1280x720.
        let quadro = vec![100u8; 640 * 360 * 3 / 2];
        let saida = para_camera_virtual(640, 360, &quadro).unwrap();
        assert_eq!(saida.len(), (LARGURA * ALTURA * 3 / 2) as usize);
        assert!(saida.iter().all(|&b| b == 100));
    }

    #[test]
    fn tamanho_invalido_e_recusado() {
        assert!(para_camera_virtual(641, 360, &[0u8; 10]).is_none());
        assert!(para_camera_virtual(640, 360, &[0u8; 10]).is_none());
    }
}

#[cfg(windows)]
mod windows_impl {
    use std::ffi::c_void;
    use std::sync::{Arc, Condvar, Mutex, OnceLock};

    use windows::Win32::Foundation::{
        ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree,
    };
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_OUTBOUND, WriteFile,
    };
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
    };
    use windows::core::{BOOL, w};

    use super::{ALTURA, LARGURA};

    struct Estado {
        /// (sequencia, ultimo quadro NV12 compacto)
        atual: Mutex<(u64, Option<Arc<Vec<u8>>>)>,
        mudou: Condvar,
    }

    static ESTADO: OnceLock<Arc<Estado>> = OnceLock::new();

    /// Abre o pipe e passa a atender a camera virtual. Chamar uma vez.
    pub fn iniciar() {
        let estado = Arc::new(Estado {
            atual: Mutex::new((0, None)),
            mudou: Condvar::new(),
        });
        if ESTADO.set(estado.clone()).is_err() {
            return;
        }
        std::thread::spawn(move || atender(&estado));
    }

    /// Publica um quadro decodificado, reescalado se preciso.
    pub fn publicar(largura: u32, altura: u32, dados: &[u8]) {
        let Some(quadro) = super::para_camera_virtual(largura, altura, dados) else {
            return;
        };
        let Some(estado) = ESTADO.get() else { return };
        {
            let mut atual = estado.atual.lock().unwrap_or_else(|e| e.into_inner());
            atual.0 += 1;
            atual.1 = Some(Arc::new(quadro));
        }
        estado.mudou.notify_all();
    }

    fn atender(estado: &Estado) {
        let Some(pipe) = criar_pipe() else {
            println!("Ponte de video: nao consegui abrir o pipe da camera virtual.");
            return;
        };
        println!("Ponte de video pronta para a camera virtual.");
        loop {
            // SAFETY: o pipe e valido; espera a DLL conectar.
            let conectado = unsafe { ConnectNamedPipe(pipe, None) }
                .or_else(|erro| {
                    if erro.code() == ERROR_PIPE_CONNECTED.to_hresult() {
                        Ok(())
                    } else {
                        Err(erro)
                    }
                })
                .is_ok();
            if conectado {
                servir(pipe, estado);
                // SAFETY: encerra esta conexao antes de aceitar a proxima.
                let _ = unsafe { DisconnectNamedPipe(pipe) };
            } else {
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        }
    }

    /// Manda cada quadro novo para a DLL, ate ela desconectar.
    fn servir(pipe: HANDLE, estado: &Estado) {
        let mut enviada = 0u64;
        loop {
            let (sequencia, quadro) = {
                let mut atual = estado.atual.lock().unwrap_or_else(|e| e.into_inner());
                while atual.0 == enviada || atual.1.is_none() {
                    atual = estado
                        .mudou
                        .wait(atual)
                        .unwrap_or_else(|e| e.into_inner());
                }
                (atual.0, atual.1.clone().unwrap())
            };
            let mut cabecalho = [0u8; 24];
            cabecalho[0..4].copy_from_slice(b"MWV1");
            cabecalho[4..8].copy_from_slice(&LARGURA.to_le_bytes());
            cabecalho[8..12].copy_from_slice(&ALTURA.to_le_bytes());
            cabecalho[12..20].copy_from_slice(&sequencia.to_le_bytes());
            cabecalho[20..24].copy_from_slice(&(quadro.len() as u32).to_le_bytes());
            if escrever(pipe, &cabecalho).is_err() || escrever(pipe, &quadro).is_err() {
                return;
            }
            enviada = sequencia;
        }
    }

    fn escrever(pipe: HANDLE, dados: &[u8]) -> windows::core::Result<()> {
        let mut escrito = 0u32;
        // SAFETY: o pipe esta conectado e o destino do total e valido.
        unsafe { WriteFile(pipe, Some(dados), Some(&mut escrito), None) }
    }

    fn criar_pipe() -> Option<HANDLE> {
        // Permissao: SYSTEM, administradores, LOCAL SERVICE (FrameServer) e o dono.
        let mut descritor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: textos validos; o descritor e liberado no fim.
        let convertido = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                w!("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;LS)(A;;GA;;;OW)"),
                SDDL_REVISION_1,
                &mut descritor,
                None,
            )
        };
        if convertido.is_err() {
            return None;
        }
        let atributos = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descritor.0,
            bInheritHandle: BOOL(0),
        };
        // SAFETY: nome e atributos validos durante a chamada.
        let pipe = unsafe {
            CreateNamedPipeW(
                w!(r"\\.\pipe\MinhaWebcamVideo"),
                PIPE_ACCESS_OUTBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                2 * 1024 * 1024,
                4096,
                0,
                Some(&atributos),
            )
        };
        // SAFETY: libera o descritor criado acima.
        unsafe {
            let _ = LocalFree(Some(HLOCAL(descritor.0)));
        }
        if pipe == INVALID_HANDLE_VALUE {
            None
        } else {
            Some(pipe)
        }
    }

    // Evita aviso de import nao usado fora do Windows.
    #[allow(dead_code)]
    fn _marcador(_: *mut c_void) {}
}

#[cfg(windows)]
pub use windows_impl::{iniciar, publicar};

#[cfg(not(windows))]
pub fn iniciar() {}

#[cfg(not(windows))]
pub fn publicar(_largura: u32, _altura: u32, _dados: &[u8]) {}

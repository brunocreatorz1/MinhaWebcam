use std::mem::ManuallyDrop;

use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::core::{Error, Result};

use crate::Imagem;

/// Liga o COM e o Media Foundation nesta thread e desliga no final.
struct Ambiente;

impl Ambiente {
    fn iniciar() -> Result<Self> {
        // SAFETY: chamadas em par com as de `drop`, na mesma thread.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(erro) = MFStartup(MF_VERSION, MFSTARTUP_LITE) {
                CoUninitialize();
                return Err(erro);
            }
        }
        Ok(Self)
    }
}

impl Drop for Ambiente {
    fn drop(&mut self) {
        // SAFETY: desfaz o que `iniciar` fez.
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

pub struct Decodificador {
    // A ordem importa: o decodificador e liberado antes do ambiente.
    transformacao: IMFTransform,
    largura: u32,
    altura: u32,
    _ambiente: Ambiente,
}

impl Decodificador {
    pub fn novo() -> Result<Self> {
        let ambiente = Ambiente::iniciar()?;
        // SAFETY: objetos criados e usados somente nesta thread.
        unsafe {
            let transformacao: IMFTransform =
                CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER)?;
            // Sem segurar quadros: pouco atraso. Se nao aceitar, segue sem.
            if let Ok(atributos) = transformacao.GetAttributes() {
                let _ = atributos.SetUINT32(&MF_LOW_LATENCY, 1);
            }
            let entrada = MFCreateMediaType()?;
            entrada.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            entrada.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
            transformacao.SetInputType(0, &entrada, 0)?;

            let mut decodificador = Self {
                transformacao,
                largura: 0,
                altura: 0,
                _ambiente: ambiente,
            };
            decodificador.escolher_saida()?;
            decodificador
                .transformacao
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            decodificador
                .transformacao
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            Ok(decodificador)
        }
    }

    /// Entrega um quadro comprimido e devolve as imagens que ficaram prontas.
    pub fn decodificar(&mut self, dados: &[u8], tempo_us: u64) -> Result<Vec<Imagem>> {
        let amostra = criar_entrada(dados, tempo_us)?;
        let mut imagens = Vec::new();
        // SAFETY: a amostra e valida durante a chamada.
        unsafe {
            if let Err(erro) = self.transformacao.ProcessInput(0, &amostra, 0) {
                if erro.code() != MF_E_NOTACCEPTING {
                    return Err(erro);
                }
                // Havia imagem esperando: retira e entrega de novo.
                self.retirar(&mut imagens)?;
                self.transformacao.ProcessInput(0, &amostra, 0)?;
            }
        }
        self.retirar(&mut imagens)?;
        Ok(imagens)
    }

    /// Escolhe NV12 entre as saidas oferecidas e le o tamanho da imagem.
    fn escolher_saida(&mut self) -> Result<()> {
        for indice in 0.. {
            // SAFETY: o laco termina com o erro do proprio Media Foundation.
            unsafe {
                let tipo = self.transformacao.GetOutputAvailableType(0, indice)?;
                if tipo.GetGUID(&MF_MT_SUBTYPE)? != MFVideoFormat_NV12 {
                    continue;
                }
                self.transformacao.SetOutputType(0, &tipo, 0)?;
                (self.largura, self.altura) = tamanho_visivel(&tipo);
            }
            break;
        }
        Ok(())
    }

    fn retirar(&mut self, imagens: &mut Vec<Imagem>) -> Result<()> {
        loop {
            // SAFETY: a estrutura de saida e devolvida e liberada abaixo.
            unsafe {
                let informacao = self.transformacao.GetOutputStreamInfo(0)?;
                let amostra = MFCreateSample()?;
                amostra.AddBuffer(&MFCreateMemoryBuffer(informacao.cbSize)?)?;
                let mut saida = [MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: ManuallyDrop::new(Some(amostra)),
                    dwStatus: 0,
                    pEvents: ManuallyDrop::new(None),
                }];
                let mut estado = 0;
                let resultado = self.transformacao.ProcessOutput(0, &mut saida, &mut estado);
                let [saida] = saida;
                let amostra = ManuallyDrop::into_inner(saida.pSample);
                drop(ManuallyDrop::into_inner(saida.pEvents));

                match resultado {
                    Ok(()) => {
                        let amostra = amostra.ok_or_else(|| Error::from(MF_E_UNEXPECTED))?;
                        imagens.push(Imagem {
                            largura: self.largura,
                            altura: self.altura,
                            dados: copiar(&amostra)?,
                        });
                    }
                    Err(erro) if erro.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                    // O tamanho do video ficou conhecido (ou mudou).
                    Err(erro) if erro.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                        self.escolher_saida()?;
                    }
                    Err(erro) => return Err(erro),
                }
            }
        }
    }
}

/// O decodificador trabalha em blocos de 16; a "abertura" diz o que aparece.
fn tamanho_visivel(tipo: &IMFMediaType) -> (u32, u32) {
    let mut abertura = MFVideoArea::default();
    // SAFETY: o destino tem exatamente o tamanho da estrutura.
    unsafe {
        let bytes = std::slice::from_raw_parts_mut(
            (&raw mut abertura).cast::<u8>(),
            size_of::<MFVideoArea>(),
        );
        if tipo
            .GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, bytes, None)
            .is_ok()
        {
            return (abertura.Area.cx as u32, abertura.Area.cy as u32);
        }
        let tamanho = tipo.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0);
        ((tamanho >> 32) as u32, tamanho as u32)
    }
}

fn criar_entrada(dados: &[u8], tempo_us: u64) -> Result<IMFSample> {
    let tamanho = u32::try_from(dados.len()).map_err(|_| Error::from(MF_E_UNEXPECTED))?;
    // SAFETY: o buffer tem `tamanho` bytes e fica travado durante a copia.
    unsafe {
        let buffer = MFCreateMemoryBuffer(tamanho)?;
        let mut destino = std::ptr::null_mut();
        buffer.Lock(&mut destino, None, None)?;
        std::ptr::copy_nonoverlapping(dados.as_ptr(), destino, dados.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(tamanho)?;

        let amostra = MFCreateSample()?;
        amostra.AddBuffer(&buffer)?;
        // O Media Foundation conta o tempo em unidades de 100 ns.
        amostra.SetSampleTime(tempo_us.saturating_mul(10) as i64)?;
        Ok(amostra)
    }
}

fn copiar(amostra: &IMFSample) -> Result<Vec<u8>> {
    // SAFETY: o ponteiro vale entre `Lock` e `Unlock`, com `tamanho` bytes.
    unsafe {
        let buffer = amostra.ConvertToContiguousBuffer()?;
        let mut origem = std::ptr::null_mut();
        let mut tamanho = 0;
        buffer.Lock(&mut origem, None, Some(&mut tamanho))?;
        let dados = std::slice::from_raw_parts(origem, tamanho as usize).to_vec();
        buffer.Unlock()?;
        Ok(dados)
    }
}

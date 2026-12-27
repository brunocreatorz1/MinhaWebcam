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
    /// Distancia em bytes entre duas linhas na memoria do decodificador.
    passo: usize,
    /// Altura com as bordas de alinhamento (onde comeca o plano de cor).
    altura_codificada: usize,
    deslocamento_x: usize,
    deslocamento_y: usize,
    /// Buffer de saida reaproveitado a cada quadro, sem realocar.
    /// A amostra em si e nova a cada quadro: o decodificador recusa
    /// amostra reaproveitada (CopyDecodedFrame failed).
    saida: Option<IMFMediaBuffer>,
    saida_capacidade: u32,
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
                passo: 0,
                altura_codificada: 0,
                deslocamento_x: 0,
                deslocamento_y: 0,
                saida: None,
                saida_capacidade: 0,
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
                (
                    self.largura,
                    self.altura,
                    self.passo,
                    self.altura_codificada,
                    self.deslocamento_x,
                    self.deslocamento_y,
                ) = geometria(&tipo);
            }
            break;
        }
        Ok(())
    }

    /// Monta a amostra de saida reaproveitando o buffer, do tamanho que
    /// o decodificador pede. So realoca se o tamanho necessario crescer.
    fn preparar_saida(&mut self) -> Result<IMFSample> {
        // SAFETY: consulta simples ao decodificador desta thread.
        let necessario = unsafe { self.transformacao.GetOutputStreamInfo(0)?.cbSize };
        if self.saida.is_none() || self.saida_capacidade < necessario {
            // SAFETY: objeto novo, usado so nesta thread.
            self.saida = Some(unsafe { MFCreateMemoryBuffer(necessario)? });
            self.saida_capacidade = necessario;
        }
        let buffer = self.saida.clone().unwrap();
        // SAFETY: zera o comprimento para o decodificador encher de novo.
        unsafe {
            buffer.SetCurrentLength(0)?;
            let amostra = MFCreateSample()?;
            amostra.AddBuffer(&buffer)?;
            Ok(amostra)
        }
    }

    fn retirar(&mut self, imagens: &mut Vec<Imagem>) -> Result<()> {
        loop {
            let amostra = self.preparar_saida()?;
            // SAFETY: a estrutura de saida e devolvida e liberada abaixo.
            // O buffer dentro da amostra e reaproveitado no proximo quadro.
            unsafe {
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
                            dados: copiar(
                                &amostra,
                                self.largura as usize,
                                self.altura as usize,
                                self.passo,
                                self.altura_codificada,
                                self.deslocamento_x,
                                self.deslocamento_y,
                            )?,
                        });
                    }
                    Err(erro) if erro.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                    // O tamanho do video ficou conhecido (ou mudou).
                    Err(erro) if erro.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                        self.escolher_saida()?;
                        // O tamanho novo pode pedir outra amostra de saida.
                        self.saida = None;
                        self.saida_capacidade = 0;
                    }
                    Err(erro) => return Err(erro),
                }
            }
        }
    }
}

/// O decodificador trabalha em blocos de 16; a "abertura" diz o que aparece.
/// Devolve (largura, altura, passo, altura codificada, deslocamento x, y).
fn geometria(tipo: &IMFMediaType) -> (u32, u32, usize, usize, usize, usize) {
    // SAFETY: leituras simples de atributos do tipo de midia.
    unsafe {
        let tamanho = tipo.GetUINT64(&MF_MT_FRAME_SIZE).unwrap_or(0);
        let (largura_codificada, altura_codificada) =
            ((tamanho >> 32) as u32, tamanho as u32);
        let passo = tipo
            .GetUINT32(&MF_MT_DEFAULT_STRIDE)
            .map(|valor| (valor as i32).unsigned_abs() as usize)
            .unwrap_or(largura_codificada as usize)
            .max(largura_codificada as usize);

        let mut abertura = MFVideoArea::default();
        let bytes = std::slice::from_raw_parts_mut(
            (&raw mut abertura).cast::<u8>(),
            size_of::<MFVideoArea>(),
        );
        if tipo
            .GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, bytes, None)
            .is_ok()
            && abertura.Area.cx > 0
            && abertura.Area.cy > 0
        {
            return (
                abertura.Area.cx as u32,
                abertura.Area.cy as u32,
                passo,
                altura_codificada as usize,
                abertura.OffsetX.value.max(0) as usize,
                abertura.OffsetY.value.max(0) as usize,
            );
        }
        (
            largura_codificada,
            altura_codificada,
            passo,
            altura_codificada as usize,
            0,
            0,
        )
    }
}

/// Copia a imagem tirando as bordas: sai NV12 compacto, linha apos linha,
/// com exatamente `largura * altura * 3 / 2` bytes.
fn copiar(
    amostra: &IMFSample,
    largura: usize,
    altura: usize,
    passo: usize,
    altura_codificada: usize,
    deslocamento_x: usize,
    deslocamento_y: usize,
) -> Result<Vec<u8>> {
    // SAFETY: o ponteiro vale entre `Lock` e `Unlock`, com `tamanho` bytes.
    unsafe {
        // A amostra tem um unico buffer, criado por nos: sem copia extra.
        let buffer = amostra.GetBufferByIndex(0)?;
        let mut origem = std::ptr::null_mut();
        let mut tamanho = 0;
        buffer.Lock(&mut origem, None, Some(&mut tamanho))?;
        let bruto = std::slice::from_raw_parts(origem, tamanho as usize);
        let resultado = compactar(
            bruto,
            largura,
            altura,
            passo,
            altura_codificada,
            deslocamento_x,
            deslocamento_y,
        );
        buffer.Unlock()?;
        resultado
    }
}

fn compactar(
    bruto: &[u8],
    largura: usize,
    altura: usize,
    passo: usize,
    altura_codificada: usize,
    deslocamento_x: usize,
    deslocamento_y: usize,
) -> Result<Vec<u8>> {
    let altura_codificada = altura_codificada.max(altura);
    let necessario = passo * altura_codificada * 3 / 2;
    if largura == 0 || altura == 0 || passo < largura || bruto.len() < necessario {
        return Err(Error::from(MF_E_UNEXPECTED));
    }
    // Sem bordas: ja esta compacto.
    if passo == largura && altura_codificada == altura && deslocamento_x == 0 && deslocamento_y == 0
    {
        return Ok(bruto[..largura * altura * 3 / 2].to_vec());
    }
    let mut dados = Vec::with_capacity(largura * altura * 3 / 2);
    let inicio_y = deslocamento_y * passo + deslocamento_x;
    for linha in 0..altura {
        let comeco = inicio_y + linha * passo;
        dados.extend_from_slice(&bruto[comeco..comeco + largura]);
    }
    // O plano de cor (UV) comeca depois de toda a altura codificada.
    let inicio_uv = passo * altura_codificada + (deslocamento_y / 2) * passo + deslocamento_x;
    for linha in 0..altura / 2 {
        let comeco = inicio_uv + linha * passo;
        dados.extend_from_slice(&bruto[comeco..comeco + largura]);
    }
    Ok(dados)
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


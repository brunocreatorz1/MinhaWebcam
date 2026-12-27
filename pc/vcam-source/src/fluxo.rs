//! O "fluxo" de video: entrega um quadro cada vez que o Windows pede.

use std::ffi::c_void;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use windows::Win32::Media::KernelStreaming::{
    IKsControl, IKsControl_Impl, KSIDENTIFIER, PINNAME_VIDEO_CAPTURE,
};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::core::{Error, GUID, HRESULT, IUnknown, Interface, Ref, Result, implement};

use crate::ponte;
use crate::quadro::{self, ALTURA, LARGURA};

const QUADROS_POR_SEGUNDO: u32 = 30;
const FOURCC_NV12: u32 = u32::from_le_bytes(*b"NV12");
/// Resposta padrao para controles de camera que ainda nao temos.
pub const SEM_CONTROLE: HRESULT = HRESULT(0x8007_0492_u32 as i32);

struct Estado {
    fonte: Option<IMFMediaSource>,
    situacao: MF_STREAM_STATE,
    alocador: Option<IMFVideoSampleAllocator>,
    proximo: Instant,
    numero: u64,
    desligado: bool,
}

/// Dados do fluxo, compartilhados entre a camera e o objeto entregue ao Windows.
pub struct Fluxo {
    pub fila: IMFMediaEventQueue,
    pub descritor: IMFStreamDescriptor,
    estado: Mutex<Estado>,
}

// SAFETY: os objetos do Media Foundation aceitam chamadas de varias tarefas
// (threads), e o que muda aqui dentro fica protegido por Mutex.
unsafe impl Send for Fluxo {}
unsafe impl Sync for Fluxo {}

fn tipo_de_video() -> Result<IMFMediaType> {
    // SAFETY: chamadas simples em um objeto recem-criado.
    unsafe {
        let tipo = MFCreateMediaType()?;
        tipo.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        tipo.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        tipo.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        tipo.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        tipo.SetUINT64(&MF_MT_FRAME_SIZE, ((LARGURA as u64) << 32) | ALTURA as u64)?;
        tipo.SetUINT64(&MF_MT_FRAME_RATE, ((QUADROS_POR_SEGUNDO as u64) << 32) | 1)?;
        tipo.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1 << 32) | 1)?;
        tipo.SetUINT32(&MF_MT_DEFAULT_STRIDE, LARGURA as u32)?;
        let bits = (LARGURA * ALTURA * 12) as u32 * QUADROS_POR_SEGUNDO;
        tipo.SetUINT32(&MF_MT_AVG_BITRATE, bits)?;
        Ok(tipo)
    }
}

impl Fluxo {
    pub fn novo() -> Result<Arc<Self>> {
        let tipo = tipo_de_video()?;
        // SAFETY: os objetos usados acabaram de ser criados.
        unsafe {
            let descritor = MFCreateStreamDescriptor(0, &[Some(tipo.clone())])?;
            descritor
                .GetMediaTypeHandler()?
                .SetCurrentMediaType(&tipo)?;
            descritor.SetGUID(&MF_DEVICESTREAM_STREAM_CATEGORY, &PINNAME_VIDEO_CAPTURE)?;
            descritor.SetUINT32(&MF_DEVICESTREAM_STREAM_ID, 0)?;
            descritor.SetUINT32(&MF_DEVICESTREAM_FRAMESERVER_SHARED, 1)?;
            descritor.SetUINT32(
                &MF_DEVICESTREAM_ATTRIBUTE_FRAMESOURCE_TYPES,
                MFFrameSourceTypes_Color.0 as u32,
            )?;
            Ok(Arc::new(Self {
                fila: MFCreateEventQueue()?,
                descritor,
                estado: Mutex::new(Estado {
                    fonte: None,
                    situacao: MF_STREAM_STATE_STOPPED,
                    alocador: None,
                    proximo: Instant::now(),
                    numero: 0,
                    desligado: false,
                }),
            }))
        }
    }

    fn estado(&self) -> MutexGuard<'_, Estado> {
        self.estado.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn ligar_a_fonte(&self, fonte: IMFMediaSource) {
        self.estado().fonte = Some(fonte);
    }

    pub fn usar_alocador(&self, alocador: IMFVideoSampleAllocator) {
        self.estado().alocador = Some(alocador);
    }

    fn avisar(&self, evento: MF_EVENT_TYPE) -> Result<()> {
        // SAFETY: a fila e valida e o valor vazio e aceito.
        unsafe {
            self.fila.QueueEventParamVar(
                evento.0 as u32,
                &GUID::zeroed(),
                HRESULT(0),
                &PROPVARIANT::default(),
            )
        }
    }

    pub fn iniciar(&self, tipo: &IMFMediaType) -> Result<()> {
        {
            let mut estado = self.estado();
            if let Some(alocador) = &estado.alocador {
                // SAFETY: o alocador foi fornecido pelo Windows.
                unsafe {
                    let _ = alocador.UninitializeSampleAllocator();
                    alocador.InitializeSampleAllocator(10, tipo)?;
                }
            }
            estado.situacao = MF_STREAM_STATE_RUNNING;
            estado.proximo = Instant::now();
        }
        self.avisar(MEStreamStarted)
    }

    pub fn parar(&self) -> Result<()> {
        {
            let mut estado = self.estado();
            estado.situacao = MF_STREAM_STATE_STOPPED;
            if let Some(alocador) = &estado.alocador {
                // SAFETY: o alocador foi fornecido pelo Windows.
                let _ = unsafe { alocador.UninitializeSampleAllocator() };
            }
        }
        self.avisar(MEStreamStopped)
    }

    pub fn desligar(&self) {
        let mut estado = self.estado();
        estado.desligado = true;
        estado.situacao = MF_STREAM_STATE_STOPPED;
        estado.alocador = None;
        estado.fonte = None; // quebra o ciclo camera <-> fluxo
        // SAFETY: desligar a fila e sempre permitido.
        let _ = unsafe { self.fila.Shutdown() };
    }

    fn entregar(&self, ficha: Option<&IUnknown>) -> Result<()> {
        let periodo = Duration::from_secs(1) / QUADROS_POR_SEGUNDO;

        // Controla o ritmo: nao deixa passar de 30 quadros por segundo.
        let alvo = {
            let mut estado = self.estado();
            if estado.desligado {
                return Err(Error::from(MF_E_SHUTDOWN));
            }
            if estado.situacao != MF_STREAM_STATE_RUNNING {
                return Err(Error::from(MF_E_INVALIDREQUEST));
            }
            let alvo = estado.proximo.max(Instant::now());
            estado.proximo = alvo + periodo;
            alvo
        };
        // A espera acontece sem travar o resto da camera.
        std::thread::sleep(alvo.saturating_duration_since(Instant::now()));

        let (alocador, numero) = {
            let mut estado = self.estado();
            estado.numero += 1;
            (estado.alocador.clone(), estado.numero)
        };

        // SAFETY: a memoria e travada antes de escrever e liberada em seguida.
        unsafe {
            let amostra = match alocador {
                Some(alocador) => alocador.AllocateSample()?,
                None => {
                    let amostra = MFCreateSample()?;
                    let memoria =
                        MFCreate2DMediaBuffer(LARGURA as u32, ALTURA as u32, FOURCC_NV12, false)?;
                    amostra.AddBuffer(&memoria)?;
                    amostra
                }
            };
            let memoria = amostra.GetBufferByIndex(0)?;
            let plana: IMF2DBuffer = memoria.cast()?;

            let mut inicio = std::ptr::null_mut();
            let mut passo = 0i32;
            plana.Lock2D(&mut inicio, &mut passo)?;
            let valido = !inicio.is_null() && passo >= LARGURA as i32;
            if valido {
                let passo = passo as usize;
                let destino = std::slice::from_raw_parts_mut(inicio, passo * ALTURA * 3 / 2);
                // Video do celular se estiver chegando; senao, barras.
                if !ponte::copiar_atual(destino, passo) {
                    quadro::desenhar(destino, passo, numero);
                }
            }
            plana.Unlock2D()?;
            if !valido {
                return Err(Error::from(MF_E_INVALIDMEDIATYPE));
            }
            memoria.SetCurrentLength(plana.GetContiguousLength()?)?;

            amostra.SetSampleTime(MFGetSystemTime())?;
            amostra.SetSampleDuration(10_000_000 / i64::from(QUADROS_POR_SEGUNDO))?;
            if let Some(ficha) = ficha {
                amostra.SetUnknown(&MFSampleExtension_Token, ficha)?;
            }
            self.fila.QueueEventParamUnk(
                MEMediaSample.0 as u32,
                &GUID::zeroed(),
                HRESULT(0),
                &amostra,
            )
        }
    }
}

#[implement(IMFMediaStream2, IKsControl)]
pub struct ObjetoFluxo(pub Arc<Fluxo>);

impl IMFMediaEventGenerator_Impl for ObjetoFluxo_Impl {
    fn GetEvent(&self, opcoes: MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS) -> Result<IMFMediaEvent> {
        unsafe { self.0.fila.GetEvent(opcoes.0) }
    }
    fn BeginGetEvent(&self, retorno: Ref<IMFAsyncCallback>, estado: Ref<IUnknown>) -> Result<()> {
        unsafe { self.0.fila.BeginGetEvent(retorno.as_ref(), estado.as_ref()) }
    }
    fn EndGetEvent(&self, resultado: Ref<IMFAsyncResult>) -> Result<IMFMediaEvent> {
        unsafe { self.0.fila.EndGetEvent(resultado.as_ref()) }
    }
    fn QueueEvent(
        &self,
        tipo: u32,
        extra: *const GUID,
        status: HRESULT,
        valor: *const PROPVARIANT,
    ) -> Result<()> {
        unsafe { self.0.fila.QueueEventParamVar(tipo, extra, status, valor) }
    }
}

impl IMFMediaStream_Impl for ObjetoFluxo_Impl {
    fn GetMediaSource(&self) -> Result<IMFMediaSource> {
        self.0
            .estado()
            .fonte
            .clone()
            .ok_or_else(|| Error::from(MF_E_SHUTDOWN))
    }
    fn GetStreamDescriptor(&self) -> Result<IMFStreamDescriptor> {
        Ok(self.0.descritor.clone())
    }
    fn RequestSample(&self, ficha: Ref<IUnknown>) -> Result<()> {
        self.0.entregar(ficha.as_ref())
    }
}

impl IMFMediaStream2_Impl for ObjetoFluxo_Impl {
    fn SetStreamState(&self, nova: MF_STREAM_STATE) -> Result<()> {
        if nova == MF_STREAM_STATE_RUNNING {
            let tipo = unsafe {
                self.0
                    .descritor
                    .GetMediaTypeHandler()?
                    .GetCurrentMediaType()?
            };
            self.0.iniciar(&tipo)
        } else if nova == MF_STREAM_STATE_STOPPED {
            self.0.parar()
        } else {
            self.0.estado().situacao = nova;
            Ok(())
        }
    }
    fn GetStreamState(&self) -> Result<MF_STREAM_STATE> {
        Ok(self.0.estado().situacao)
    }
}

impl IKsControl_Impl for ObjetoFluxo_Impl {
    fn KsProperty(
        &self,
        _: *const KSIDENTIFIER,
        _: u32,
        _: *mut c_void,
        _: u32,
        _: *mut u32,
    ) -> Result<()> {
        Err(Error::from(SEM_CONTROLE))
    }
    fn KsMethod(
        &self,
        _: *const KSIDENTIFIER,
        _: u32,
        _: *mut c_void,
        _: u32,
        _: *mut u32,
    ) -> Result<()> {
        Err(Error::from(SEM_CONTROLE))
    }
    fn KsEvent(
        &self,
        _: *const KSIDENTIFIER,
        _: u32,
        _: *mut c_void,
        _: u32,
        _: *mut u32,
    ) -> Result<()> {
        Err(Error::from(SEM_CONTROLE))
    }
}

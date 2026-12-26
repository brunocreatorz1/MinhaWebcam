//! A camera em si (Media Source): descreve o que ela oferece, liga e desliga.

use std::ffi::c_void;
use std::sync::{Arc, Mutex, MutexGuard};

use windows::Win32::Foundation::E_POINTER;
use windows::Win32::Media::KernelStreaming::{
    IKsControl, IKsControl_Impl, KSCAMERAPROFILE_Legacy, KSIDENTIFIER,
};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::core::{Error, GUID, HRESULT, IUnknown, Interface, PCWSTR, Ref, Result, implement, w};

use crate::fluxo::{Fluxo, ObjetoFluxo, SEM_CONTROLE};

struct Estado {
    fluxo_publico: Option<IMFMediaStream2>,
    fluxo_anunciado: bool,
    desligada: bool,
}

#[implement(IMFMediaSourceEx, IMFGetService, IKsControl, IMFSampleAllocatorControl)]
struct Fonte {
    fila: IMFMediaEventQueue,
    atributos: IMFAttributes,
    apresentacao: IMFPresentationDescriptor,
    fluxo: Arc<Fluxo>,
    estado: Mutex<Estado>,
}

// SAFETY: os objetos do Media Foundation aceitam chamadas de varias tarefas
// (threads), e o que muda aqui dentro fica protegido por Mutex.
unsafe impl Send for Fonte {}
unsafe impl Sync for Fonte {}

fn atributos_da_camera() -> Result<IMFAttributes> {
    let mut atributos = None;
    // SAFETY: o destino e valido; o texto do filtro e constante.
    unsafe {
        MFCreateAttributes(&mut atributos, 1)?;
        let atributos = atributos.ok_or_else(|| Error::from(E_POINTER))?;
        // Informa ao Windows o perfil basico: qualquer resolucao, ate 30 quadros.
        let perfis = MFCreateSensorProfileCollection()?;
        let perfil = MFCreateSensorProfile(&KSCAMERAPROFILE_Legacy, 0, PCWSTR::null())?;
        perfil.AddProfileFilter(0, w!("((RES==;FRT<=30,1;SUT==))"))?;
        perfis.AddProfile(&perfil)?;
        atributos.SetUnknown(&MF_DEVICEMFT_SENSORPROFILE_COLLECTION, &perfis)?;
        Ok(atributos)
    }
}

pub fn criar() -> Result<IMFMediaSource> {
    let fluxo = Fluxo::novo()?;
    // SAFETY: os objetos usados acabaram de ser criados.
    let (fila, apresentacao) = unsafe {
        (
            MFCreateEventQueue()?,
            MFCreatePresentationDescriptor(Some(&[Some(fluxo.descritor.clone())]))?,
        )
    };
    unsafe { apresentacao.SelectStream(0)? };

    let fonte: IMFMediaSourceEx = Fonte {
        fila,
        atributos: atributos_da_camera()?,
        apresentacao,
        fluxo: fluxo.clone(),
        estado: Mutex::new(Estado {
            fluxo_publico: Some(ObjetoFluxo(fluxo.clone()).into()),
            fluxo_anunciado: false,
            desligada: false,
        }),
    }
    .into();
    let fonte: IMFMediaSource = fonte.cast()?;
    fluxo.ligar_a_fonte(fonte.clone());
    Ok(fonte)
}

impl Fonte {
    /// Trava o estado e recusa o pedido se a camera ja foi desligada.
    fn estado(&self) -> Result<MutexGuard<'_, Estado>> {
        let estado = self.estado.lock().unwrap_or_else(|e| e.into_inner());
        if estado.desligada {
            return Err(Error::from(MF_E_SHUTDOWN));
        }
        Ok(estado)
    }
}

impl IMFMediaEventGenerator_Impl for Fonte_Impl {
    fn GetEvent(&self, opcoes: MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS) -> Result<IMFMediaEvent> {
        unsafe { self.fila.GetEvent(opcoes.0) }
    }
    fn BeginGetEvent(&self, retorno: Ref<IMFAsyncCallback>, estado: Ref<IUnknown>) -> Result<()> {
        unsafe { self.fila.BeginGetEvent(retorno.as_ref(), estado.as_ref()) }
    }
    fn EndGetEvent(&self, resultado: Ref<IMFAsyncResult>) -> Result<IMFMediaEvent> {
        unsafe { self.fila.EndGetEvent(resultado.as_ref()) }
    }
    fn QueueEvent(
        &self,
        tipo: u32,
        extra: *const GUID,
        status: HRESULT,
        valor: *const PROPVARIANT,
    ) -> Result<()> {
        unsafe { self.fila.QueueEventParamVar(tipo, extra, status, valor) }
    }
}

impl IMFMediaSource_Impl for Fonte_Impl {
    fn GetCharacteristics(&self) -> Result<u32> {
        let _estado = self.estado()?;
        Ok(MFMEDIASOURCE_IS_LIVE.0 as u32)
    }

    fn CreatePresentationDescriptor(&self) -> Result<IMFPresentationDescriptor> {
        let _estado = self.estado()?;
        unsafe { self.apresentacao.Clone() }
    }

    fn Start(
        &self,
        pedido: Ref<IMFPresentationDescriptor>,
        formato: *const GUID,
        _posicao: *const PROPVARIANT,
    ) -> Result<()> {
        // SAFETY: o ponteiro, quando presente, vem do Windows.
        if !formato.is_null() && unsafe { *formato } != GUID::zeroed() {
            return Err(Error::from(MF_E_UNSUPPORTED_TIME_FORMAT));
        }
        let pedido = pedido.ok()?;
        let mut estado = self.estado()?;
        let publico = estado
            .fluxo_publico
            .clone()
            .ok_or_else(|| Error::from(MF_E_SHUTDOWN))?;

        // SAFETY: descritores e filas sao validos enquanto a camera existe.
        unsafe {
            let mut escolhido = windows::core::BOOL::default();
            let mut descritor = None;
            pedido.GetStreamDescriptorByIndex(0, &mut escolhido, &mut descritor)?;
            let descritor = descritor.ok_or_else(|| Error::from(E_POINTER))?;

            if escolhido.as_bool() {
                let tipo = descritor.GetMediaTypeHandler()?.GetCurrentMediaType()?;
                self.apresentacao.SelectStream(0)?;
                let evento = if estado.fluxo_anunciado {
                    MEUpdatedStream
                } else {
                    MENewStream
                };
                self.fila.QueueEventParamUnk(
                    evento.0 as u32,
                    &GUID::zeroed(),
                    HRESULT(0),
                    &publico,
                )?;
                estado.fluxo_anunciado = true;
                self.fluxo.iniciar(&tipo)?;
            } else {
                self.apresentacao.DeselectStream(0)?;
            }

            self.fila.QueueEventParamVar(
                MESourceStarted.0 as u32,
                &GUID::zeroed(),
                HRESULT(0),
                &PROPVARIANT::from(MFGetSystemTime()),
            )
        }
    }

    fn Stop(&self) -> Result<()> {
        let _estado = self.estado()?;
        self.fluxo.parar()?;
        unsafe {
            self.apresentacao.DeselectStream(0)?;
            self.fila.QueueEventParamVar(
                MESourceStopped.0 as u32,
                &GUID::zeroed(),
                HRESULT(0),
                &PROPVARIANT::from(MFGetSystemTime()),
            )
        }
    }

    fn Pause(&self) -> Result<()> {
        // Uma camera ao vivo nao pausa.
        Err(Error::from(MF_E_INVALID_STATE_TRANSITION))
    }

    fn Shutdown(&self) -> Result<()> {
        let mut estado = self.estado()?;
        estado.desligada = true;
        estado.fluxo_publico = None;
        self.fluxo.desligar();
        unsafe { self.fila.Shutdown() }
    }
}

impl IMFMediaSourceEx_Impl for Fonte_Impl {
    fn GetSourceAttributes(&self) -> Result<IMFAttributes> {
        let _estado = self.estado()?;
        Ok(self.atributos.clone())
    }
    fn GetStreamAttributes(&self, fluxo: u32) -> Result<IMFAttributes> {
        let _estado = self.estado()?;
        if fluxo != 0 {
            return Err(Error::from(MF_E_INVALIDSTREAMNUMBER));
        }
        self.fluxo.descritor.cast()
    }
    fn SetD3DManager(&self, _gerente: Ref<IUnknown>) -> Result<()> {
        // A imagem de teste e desenhada pelo processador, sem placa de video.
        Ok(())
    }
}

impl IMFSampleAllocatorControl_Impl for Fonte_Impl {
    fn SetDefaultAllocator(&self, fluxo: u32, alocador: Ref<IUnknown>) -> Result<()> {
        let _estado = self.estado()?;
        if fluxo != 0 {
            return Err(Error::from(MF_E_INVALIDSTREAMNUMBER));
        }
        self.fluxo.usar_alocador(alocador.ok()?.cast()?);
        Ok(())
    }
    fn GetAllocatorUsage(
        &self,
        fluxo: u32,
        entrada: *mut u32,
        uso: *mut MFSampleAllocatorUsage,
    ) -> Result<()> {
        if entrada.is_null() || uso.is_null() {
            return Err(Error::from(E_POINTER));
        }
        if fluxo != 0 {
            return Err(Error::from(MF_E_INVALIDSTREAMNUMBER));
        }
        // SAFETY: os ponteiros foram conferidos acima.
        unsafe {
            *entrada = 0;
            *uso = MFSampleAllocatorUsage_UsesProvidedAllocator;
        }
        Ok(())
    }
}

impl IMFGetService_Impl for Fonte_Impl {
    fn GetService(&self, _: *const GUID, _: *const GUID, saida: *mut *mut c_void) -> Result<()> {
        if !saida.is_null() {
            // SAFETY: ponteiro conferido.
            unsafe { *saida = std::ptr::null_mut() };
        }
        Err(Error::from(MF_E_UNSUPPORTED_SERVICE))
    }
}

impl IKsControl_Impl for Fonte_Impl {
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

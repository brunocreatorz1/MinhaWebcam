//! "Ativador": o primeiro objeto que o Windows pede. Ele cria a camera.
//! Tambem funciona como uma lista de atributos (IMFAttributes), que aqui
//! apenas repassamos para uma lista pronta do Windows.

use std::ffi::c_void;
use std::sync::Mutex;

use windows::Win32::Foundation::E_POINTER;
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFActivate_Impl, IMFAttributes, IMFAttributes_Impl, IMFMediaSource,
    MF_ATTRIBUTE_TYPE, MF_ATTRIBUTES_MATCH_TYPE,
    MF_VIRTUALCAMERA_PROVIDE_ASSOCIATED_CAMERA_SOURCES, MFCreateAttributes,
    MFT_TRANSFORM_CLSID_Attribute,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::core::{
    BOOL, Error, GUID, IUnknown, Interface, PCWSTR, PWSTR, Ref, Result, implement,
};

#[implement(IMFActivate)]
struct Ativador {
    atributos: IMFAttributes,
    fonte: Mutex<Option<IMFMediaSource>>,
}

// SAFETY: os objetos do Media Foundation aceitam chamadas de varias tarefas
// (threads), e o que muda aqui dentro fica protegido por Mutex.
unsafe impl Send for Ativador {}
unsafe impl Sync for Ativador {}

pub fn criar() -> Result<IMFActivate> {
    let mut atributos = None;
    // SAFETY: o destino e valido.
    unsafe { MFCreateAttributes(&mut atributos, 2)? };
    let atributos = atributos.ok_or_else(|| Error::from(E_POINTER))?;
    // SAFETY: chamadas simples em um objeto recem-criado.
    unsafe {
        atributos.SetUINT32(&MF_VIRTUALCAMERA_PROVIDE_ASSOCIATED_CAMERA_SOURCES, 1)?;
        atributos.SetGUID(
            &MFT_TRANSFORM_CLSID_Attribute,
            &GUID::from_u128(vcam_id::CLSID),
        )?;
    }
    Ok(Ativador {
        atributos,
        fonte: Mutex::new(None),
    }
    .into())
}

impl IMFActivate_Impl for Ativador_Impl {
    fn ActivateObject(&self, iid: *const GUID, saida: *mut *mut c_void) -> Result<()> {
        if iid.is_null() || saida.is_null() {
            return Err(Error::from(E_POINTER));
        }
        let mut guardada = self.fonte.lock().unwrap_or_else(|e| e.into_inner());
        let fonte = match guardada.as_ref() {
            Some(fonte) => fonte.clone(),
            None => {
                let nova = crate::fonte::criar()?;
                *guardada = Some(nova.clone());
                nova
            }
        };
        // SAFETY: os ponteiros foram conferidos acima.
        unsafe { fonte.query(iid, saida).ok() }
    }

    fn ShutdownObject(&self) -> Result<()> {
        // O servico de cameras descarta o ativador logo depois de ativar e
        // continua usando a camera. Por isso nada e desligado aqui.
        Ok(())
    }

    fn DetachObject(&self) -> Result<()> {
        *self.fonte.lock().unwrap_or_else(|e| e.into_inner()) = None;
        Ok(())
    }
}

// Repasse dos atributos. Os ponteiros vem do Windows e sao apenas encaminhados.
impl IMFAttributes_Impl for Ativador_Impl {
    fn GetItem(&self, k: *const GUID, v: *mut PROPVARIANT) -> Result<()> {
        unsafe { self.atributos.GetItem(k, (!v.is_null()).then_some(v)) }
    }
    fn GetItemType(&self, k: *const GUID) -> Result<MF_ATTRIBUTE_TYPE> {
        unsafe { self.atributos.GetItemType(k) }
    }
    fn CompareItem(&self, k: *const GUID, v: *const PROPVARIANT) -> Result<BOOL> {
        unsafe { self.atributos.CompareItem(k, v) }
    }
    fn Compare(&self, outro: Ref<IMFAttributes>, tipo: MF_ATTRIBUTES_MATCH_TYPE) -> Result<BOOL> {
        unsafe { self.atributos.Compare(outro.as_ref(), tipo) }
    }
    fn GetUINT32(&self, k: *const GUID) -> Result<u32> {
        unsafe { self.atributos.GetUINT32(k) }
    }
    fn GetUINT64(&self, k: *const GUID) -> Result<u64> {
        unsafe { self.atributos.GetUINT64(k) }
    }
    fn GetDouble(&self, k: *const GUID) -> Result<f64> {
        unsafe { self.atributos.GetDouble(k) }
    }
    fn GetGUID(&self, k: *const GUID) -> Result<GUID> {
        unsafe { self.atributos.GetGUID(k) }
    }
    fn GetStringLength(&self, k: *const GUID) -> Result<u32> {
        unsafe { self.atributos.GetStringLength(k) }
    }
    fn GetString(&self, k: *const GUID, texto: PWSTR, tamanho: u32, lido: *mut u32) -> Result<()> {
        if texto.is_null() {
            return Err(Error::from(E_POINTER));
        }
        unsafe {
            let destino = std::slice::from_raw_parts_mut(texto.0, tamanho as usize);
            self.atributos
                .GetString(k, destino, (!lido.is_null()).then_some(lido))
        }
    }
    fn GetAllocatedString(&self, k: *const GUID, texto: *mut PWSTR, lido: *mut u32) -> Result<()> {
        unsafe { self.atributos.GetAllocatedString(k, texto, lido) }
    }
    fn GetBlobSize(&self, k: *const GUID) -> Result<u32> {
        unsafe { self.atributos.GetBlobSize(k) }
    }
    fn GetBlob(&self, k: *const GUID, dados: *mut u8, tamanho: u32, lido: *mut u32) -> Result<()> {
        if dados.is_null() {
            return Err(Error::from(E_POINTER));
        }
        unsafe {
            let destino = std::slice::from_raw_parts_mut(dados, tamanho as usize);
            self.atributos
                .GetBlob(k, destino, (!lido.is_null()).then_some(lido))
        }
    }
    fn GetAllocatedBlob(&self, k: *const GUID, dados: *mut *mut u8, lido: *mut u32) -> Result<()> {
        unsafe { self.atributos.GetAllocatedBlob(k, dados, lido) }
    }
    fn GetUnknown(&self, k: *const GUID, iid: *const GUID, saida: *mut *mut c_void) -> Result<()> {
        if iid.is_null() || saida.is_null() {
            return Err(Error::from(E_POINTER));
        }
        unsafe {
            let objeto: IUnknown = self.atributos.GetUnknown(k)?;
            objeto.query(iid, saida).ok()
        }
    }
    fn SetItem(&self, k: *const GUID, v: *const PROPVARIANT) -> Result<()> {
        unsafe { self.atributos.SetItem(k, v) }
    }
    fn DeleteItem(&self, k: *const GUID) -> Result<()> {
        unsafe { self.atributos.DeleteItem(k) }
    }
    fn DeleteAllItems(&self) -> Result<()> {
        unsafe { self.atributos.DeleteAllItems() }
    }
    fn SetUINT32(&self, k: *const GUID, v: u32) -> Result<()> {
        unsafe { self.atributos.SetUINT32(k, v) }
    }
    fn SetUINT64(&self, k: *const GUID, v: u64) -> Result<()> {
        unsafe { self.atributos.SetUINT64(k, v) }
    }
    fn SetDouble(&self, k: *const GUID, v: f64) -> Result<()> {
        unsafe { self.atributos.SetDouble(k, v) }
    }
    fn SetGUID(&self, k: *const GUID, v: *const GUID) -> Result<()> {
        unsafe { self.atributos.SetGUID(k, v) }
    }
    fn SetString(&self, k: *const GUID, v: &PCWSTR) -> Result<()> {
        unsafe { self.atributos.SetString(k, *v) }
    }
    fn SetBlob(&self, k: *const GUID, dados: *const u8, tamanho: u32) -> Result<()> {
        if dados.is_null() {
            return Err(Error::from(E_POINTER));
        }
        unsafe {
            let origem = std::slice::from_raw_parts(dados, tamanho as usize);
            self.atributos.SetBlob(k, origem)
        }
    }
    fn SetUnknown(&self, k: *const GUID, objeto: Ref<IUnknown>) -> Result<()> {
        unsafe { self.atributos.SetUnknown(k, objeto.as_ref()) }
    }
    fn LockStore(&self) -> Result<()> {
        unsafe { self.atributos.LockStore() }
    }
    fn UnlockStore(&self) -> Result<()> {
        unsafe { self.atributos.UnlockStore() }
    }
    fn GetCount(&self) -> Result<u32> {
        unsafe { self.atributos.GetCount() }
    }
    fn GetItemByIndex(&self, i: u32, k: *mut GUID, v: *mut PROPVARIANT) -> Result<()> {
        unsafe {
            self.atributos
                .GetItemByIndex(i, k, (!v.is_null()).then_some(v))
        }
    }
    fn CopyAllItems(&self, destino: Ref<IMFAttributes>) -> Result<()> {
        unsafe { self.atributos.CopyAllItems(destino.as_ref()) }
    }
}

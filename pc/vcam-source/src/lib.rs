//! Componente da camera virtual: a DLL que o Windows carrega.
//! Aqui ficam a instalacao e a "fabrica"; a camera esta nos outros arquivos.

mod ativador;
mod fluxo;
mod fonte;
mod ponte;
mod quadro;

use std::ffi::c_void;

use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_POINTER, HMODULE, S_FALSE, S_OK,
};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteTreeW, RegSetValueExW,
};
use windows::core::{
    BOOL, Error, GUID, HRESULT, IUnknown, Interface, PCWSTR, Ref, Result, implement,
};

/// "Fabrica" que o Windows usa para pedir um objeto do nosso componente.
#[implement(IClassFactory)]
struct Fabrica;

impl IClassFactory_Impl for Fabrica_Impl {
    fn CreateInstance(
        &self,
        externo: Ref<IUnknown>,
        iid: *const GUID,
        saida: *mut *mut c_void,
    ) -> Result<()> {
        if iid.is_null() || saida.is_null() {
            return Err(Error::from(E_POINTER));
        }
        // SAFETY: o ponteiro foi conferido acima.
        unsafe { *saida = std::ptr::null_mut() };
        if !externo.is_null() {
            return Err(Error::from(CLASS_E_NOAGGREGATION));
        }
        let ativador = ativador::criar()?;
        // SAFETY: os ponteiros foram conferidos acima.
        unsafe { ativador.query(iid, saida).ok() }
    }

    fn LockServer(&self, _travar: BOOL) -> Result<()> {
        Ok(())
    }
}

/// Chamada pelo Windows para obter a fabrica.
///
/// # Safety
/// Os ponteiros sao fornecidos pelo sistema COM do Windows.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    iid: *const GUID,
    saida: *mut *mut c_void,
) -> HRESULT {
    if clsid.is_null() || iid.is_null() || saida.is_null() {
        return E_POINTER;
    }
    // SAFETY: os tres ponteiros foram conferidos acima.
    unsafe {
        *saida = std::ptr::null_mut();
        if *clsid != GUID::from_u128(vcam_id::CLSID) {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        let fabrica: IClassFactory = Fabrica.into();
        fabrica.query(iid, saida)
    }
}

/// Responde que a DLL deve continuar carregada (opcao simples e segura).
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

fn texto_windows(texto: &str) -> Vec<u16> {
    texto.encode_utf16().chain(Some(0)).collect()
}

fn chave_do_componente() -> Vec<u16> {
    let guid = GUID::from_u128(vcam_id::CLSID);
    texto_windows(&format!("SOFTWARE\\Classes\\CLSID\\{{{guid:?}}}"))
}

/// Descobre em que pasta esta DLL esta, sem nenhum caminho fixo no codigo.
fn caminho_desta_dll() -> Result<Vec<u16>> {
    let mut modulo = HMODULE::default();
    let endereco = DllCanUnloadNow as *const () as *const u16;
    // SAFETY: o endereco pertence a esta DLL e o destino e valido.
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(endereco),
            &mut modulo,
        )?;
    }
    let mut buffer = vec![0u16; 32_768];
    // SAFETY: o Windows respeita o tamanho do buffer.
    let tamanho = unsafe { GetModuleFileNameW(Some(modulo), &mut buffer) } as usize;
    if tamanho == 0 || tamanho >= buffer.len() {
        return Err(Error::from_thread());
    }
    buffer.truncate(tamanho + 1);
    Ok(buffer)
}

fn gravar_valor(chave: HKEY, nome: PCWSTR, valor: &[u16]) -> Result<()> {
    let bytes: Vec<u8> = valor.iter().flat_map(|c| c.to_le_bytes()).collect();
    // SAFETY: a chave esta aberta e os dados vivem durante a chamada.
    unsafe { RegSetValueExW(chave, nome, None, REG_SZ, Some(&bytes)).ok() }
}

fn registrar() -> Result<()> {
    let caminho = caminho_desta_dll()?;
    let mut subchave = chave_do_componente();
    subchave.pop();
    subchave.extend(texto_windows("\\InprocServer32"));

    let mut chave = HKEY::default();
    // SAFETY: os textos terminam em zero e o destino e valido.
    unsafe {
        RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subchave.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut chave,
            None,
        )
        .ok()?;
    }

    let modelo = texto_windows("ThreadingModel");
    let resultado = gravar_valor(chave, PCWSTR::null(), &caminho)
        .and_then(|()| gravar_valor(chave, PCWSTR(modelo.as_ptr()), &texto_windows("Both")));

    // SAFETY: a chave foi aberta acima. Falha ao fechar nao muda o resultado.
    let _ = unsafe { RegCloseKey(chave) };
    resultado
}

fn como_hresult(resultado: Result<()>) -> HRESULT {
    match resultado {
        Ok(()) => S_OK,
        Err(erro) => erro.code(),
    }
}

/// Chamada por `regsvr32` na instalacao (exige administrador).
#[unsafe(no_mangle)]
pub extern "system" fn DllRegisterServer() -> HRESULT {
    como_hresult(registrar())
}

/// Chamada por `regsvr32 /u` na remocao.
#[unsafe(no_mangle)]
pub extern "system" fn DllUnregisterServer() -> HRESULT {
    let chave = chave_do_componente();
    // SAFETY: o texto termina em zero.
    let resultado = unsafe { RegDeleteTreeW(HKEY_LOCAL_MACHINE, PCWSTR(chave.as_ptr())).ok() };
    como_hresult(resultado)
}

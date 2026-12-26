//! Diagnostico da camera virtual. Nao cria nem altera nada no Windows.

use std::process::ExitCode;

use windows::Win32::Media::MediaFoundation::{
    MF_VERSION, MFSTARTUP_FULL, MFIsVirtualCameraTypeSupported, MFShutdown, MFStartup,
    MFVirtualCameraType_SoftwareCameraSource,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoGetClassObject, CoInitializeEx, CoUninitialize,
    IClassFactory,
};
use windows::core::{GUID, Result};

fn camera_virtual_suportada() -> Result<bool> {
    // "unsafe" marca chamadas diretas ao Windows, que o Rust nao consegue verificar.
    // MFStartup liga o Media Foundation, a parte do Windows que cuida de video.
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL)? };

    let resposta =
        unsafe { MFIsVirtualCameraTypeSupported(MFVirtualCameraType_SoftwareCameraSource) };

    // Desliga o Media Foundation antes de olhar a resposta, mesmo se ela for um erro.
    unsafe { MFShutdown()? };

    Ok(resposta?.as_bool())
}

/// Tenta carregar o componente instalado, como o Windows fara com a camera.
fn carregar_componente() -> Result<()> {
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let clsid = GUID::from_u128(vcam_id::CLSID);
    let resultado: Result<IClassFactory> =
        unsafe { CoGetClassObject(&clsid, CLSCTX_INPROC_SERVER, None) };
    // Solta o objeto antes de desligar o COM.
    let resultado = resultado.map(drop);
    unsafe { CoUninitialize() };
    resultado
}

fn main() -> ExitCode {
    match camera_virtual_suportada() {
        Ok(true) => println!("OK: este Windows permite criar a camera virtual."),
        Ok(false) => {
            println!("Este Windows nao permite criar a camera virtual.");
            return ExitCode::FAILURE;
        }
        Err(erro) => {
            println!("Erro ao consultar o Windows: {erro}");
            return ExitCode::FAILURE;
        }
    }

    match carregar_componente() {
        Ok(()) => println!("Componente da camera: INSTALADO e carregado."),
        Err(erro) => println!("Componente da camera: NAO carregado ({erro})."),
    }
    ExitCode::SUCCESS
}

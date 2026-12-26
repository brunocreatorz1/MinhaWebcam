//! Pergunta ao Windows se ele permite criar uma camera virtual.
//! Nao cria nem instala nada.

use std::process::ExitCode;

use windows::Win32::Media::MediaFoundation::{
    MF_VERSION, MFSTARTUP_FULL, MFIsVirtualCameraTypeSupported, MFShutdown, MFStartup,
    MFVirtualCameraType_SoftwareCameraSource,
};
use windows::core::Result;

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

fn main() -> ExitCode {
    match camera_virtual_suportada() {
        Ok(true) => {
            println!("OK: este Windows permite criar a camera virtual.");
            ExitCode::SUCCESS
        }
        Ok(false) => {
            println!("Este Windows nao permite criar a camera virtual.");
            ExitCode::FAILURE
        }
        Err(erro) => {
            println!("Erro ao consultar o Windows: {erro}");
            ExitCode::FAILURE
        }
    }
}

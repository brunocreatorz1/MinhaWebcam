//! Testa o componente e liga a camera virtual "MinhaWebcam".
//! A camera existe somente enquanto este programa estiver aberto.

use std::process::ExitCode;

use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::core::{GUID, HSTRING, Result, w};

/// Usa a camera dentro deste programa, para achar erros antes de envolver o Windows.
fn autoteste(clsid: &GUID) -> Result<()> {
    unsafe {
        let ativador: IMFActivate = CoCreateInstance(clsid, None, CLSCTX_INPROC_SERVER)?;
        let fonte: IMFMediaSource = ativador.ActivateObject()?;
        let leitor = MFCreateSourceReaderFromMediaSource(&fonte, None)?;

        let mut recebidos = 0;
        for _ in 0..100 {
            let mut amostra = None; let mut bandeiras = 0u32;
            leitor.ReadSample(
                MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                0,
                None,
                Some(&mut bandeiras),
                None,
                Some(&mut amostra),
            )?;
            recebidos += u32::from(amostra.is_some());
            if recebidos == 10 {
                break;
            }
        }
        drop(leitor);
        // O leitor pode ja ter desligado a fonte; um segundo pedido nao e erro.
        let _ = fonte.Shutdown();
        println!("Autoteste: {recebidos} de 10 quadros recebidos.");
        if recebidos < 10 {
            return Err(MF_E_INVALIDREQUEST.into());
        }
    }
    Ok(())
}

fn executar() -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
    }
    let clsid = GUID::from_u128(vcam_id::CLSID);
    autoteste(&clsid).inspect_err(|_| println!("Falhou no AUTOTESTE."))?;

    let identificador = HSTRING::from(format!("{{{clsid:?}}}"));
    let camera = unsafe {
        let camera = MFCreateVirtualCamera(
            MFVirtualCameraType_SoftwareCameraSource,
            MFVirtualCameraLifetime_Session,
            MFVirtualCameraAccess_CurrentUser,
            w!("MinhaWebcam"),
            &identificador,
            None,
        )
        .inspect_err(|_| println!("Falhou ao CRIAR a camera."))?;
        camera
            .Start(None)
            .inspect_err(|_| println!("Falhou ao LIGAR a camera."))?;
        camera
    };

    println!("\nCamera \"MinhaWebcam\" LIGADA. Abra o OBS, o Discord ou o app Camera.");
    println!("Pressione Enter aqui para desligar.");
    let mut linha = String::new();
    let _ = std::io::stdin().read_line(&mut linha);

    unsafe {
        camera.Remove()?;
        camera.Shutdown()?;
        MFShutdown()?;
    }
    println!("Camera removida.");
    Ok(())
}

fn main() -> ExitCode {
    match executar() {
        Ok(()) => ExitCode::SUCCESS,
        Err(erro) => {
            println!("Erro: {erro} ({:#010X})", erro.code().0);
            ExitCode::FAILURE
        }
    }
}

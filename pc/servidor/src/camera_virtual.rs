//! A camera virtual criada pelo proprio servidor: um executavel so.
//!
//! A camera existe enquanto o valor devolvido por `iniciar` estiver vivo.
//! Se o componente nao estiver instalado, o servidor continua sem camera.

#[cfg(windows)]
mod windows_impl {
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
    use windows::core::{GUID, HSTRING, Result, w};

    /// Segura a camera ligada; ao ser descartada, remove a camera.
    pub struct CameraVirtual {
        camera: IMFVirtualCamera,
    }

    impl Drop for CameraVirtual {
        fn drop(&mut self) {
            // SAFETY: desfaz o que `iniciar` fez, na mesma thread.
            unsafe {
                let _ = self.camera.Remove();
                let _ = self.camera.Shutdown();
                let _ = MFShutdown();
                CoUninitialize();
            }
        }
    }

    fn ligar() -> Result<CameraVirtual> {
        // SAFETY: COM e Media Foundation ligados nesta thread; o `Drop`
        // da camera desliga os dois.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            MFStartup(MF_VERSION, MFSTARTUP_FULL)?;
            let clsid = GUID::from_u128(vcam_id::CLSID);
            let identificador = HSTRING::from(format!("{{{clsid:?}}}"));
            let camera = MFCreateVirtualCamera(
                MFVirtualCameraType_SoftwareCameraSource,
                MFVirtualCameraLifetime_Session,
                MFVirtualCameraAccess_CurrentUser,
                w!("MinhaWebcam"),
                &identificador,
                None,
            )?;
            camera.Start(None)?;
            Ok(CameraVirtual { camera })
        }
    }

    pub fn iniciar() -> Option<CameraVirtual> {
        match ligar() {
            Ok(camera) => {
                println!("Camera virtual \"MinhaWebcam\" ligada.");
                Some(camera)
            }
            Err(erro) => {
                println!("Sem camera virtual ({erro}). Instale o componente com instalar-camera.ps1.");
                None
            }
        }
    }
}

#[cfg(windows)]
pub use windows_impl::{CameraVirtual, iniciar};

#[cfg(not(windows))]
pub struct CameraVirtual;

#[cfg(not(windows))]
pub fn iniciar() -> Option<CameraVirtual> {
    None
}

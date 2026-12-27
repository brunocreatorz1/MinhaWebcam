package app.minhawebcam.camera

import android.annotation.SuppressLint
import android.content.Context
import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CameraCharacteristics
import android.hardware.camera2.CameraDevice
import android.hardware.camera2.CameraManager
import android.hardware.camera2.CaptureRequest
import android.hardware.camera2.params.OutputConfiguration
import android.hardware.camera2.params.SessionConfiguration
import android.media.MediaCodec
import android.os.Handler
import android.os.HandlerThread
import android.util.Log
import android.util.Size
import android.view.Surface
import android.view.SurfaceHolder
import app.minhawebcam.video.SaidaDeVideo
import java.util.concurrent.Executor

private const val ETIQUETA = "MinhaWebcam"
private const val ESPERA_PARA_TENTAR_DE_NOVO = 2000L

/**
 * Mostra a camera traseira em uma superficie, usando Camera2.
 *
 * A camera trabalha em uma thread propria para nao travar a tela. A cada
 * `abrir` ou `fechar` a "geracao" muda, e respostas atrasadas sao descartadas.
 *
 * @param aoFalhar recebe `true` quando a camera falha e `false` quando volta.
 * @param aoMedir recebe fps e kbps do codificador de video.
 */
class CameraDeVisualizacao(
    context: Context,
    private val aoFalhar: (Boolean) -> Unit,
    private val aoMedir: (Int, Int) -> Unit,
) {
    private val gerente = context.getSystemService(CameraManager::class.java)
    private val thread = HandlerThread("camera").apply { start() }
    private val fila = Handler(thread.looper)
    private val executor = Executor { fila.post(it) }

    private var superficie: Surface? = null
    private var dispositivo: CameraDevice? = null
    private var codificador: CodificadorH264? = null
    private var geracao = 0

    private fun idDaCamera(): String? {
        val ids = gerente.cameraIdList
        return ids.firstOrNull {
            gerente.getCameraCharacteristics(it).get(CameraCharacteristics.LENS_FACING) ==
                CameraCharacteristics.LENS_FACING_BACK
        } ?: ids.firstOrNull()
    }

    /** Maior tamanho 4:3 ate 1440x1080 que a camera oferece. */
    fun tamanhoIdeal(): Size {
        val padrao = Size(640, 480)
        return try {
            val id = idDaCamera() ?: return padrao
            gerente.getCameraCharacteristics(id)
                .get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
                ?.getOutputSizes(SurfaceHolder::class.java)
                ?.filter { it.width * 3 == it.height * 4 && it.width <= 1440 }
                ?.maxByOrNull { it.width }
                ?: padrao
        } catch (e: Exception) {
            Log.w(ETIQUETA, "Nao foi possivel ler os tamanhos da camera", e)
            padrao
        }
    }

    /** 1280x720 se a camera oferecer; senao o mesmo tamanho da previa. */
    private fun tamanhoDoVideo(): Size {
        val desejado = Size(1280, 720)
        val id = idDaCamera() ?: return tamanhoIdeal()
        val oferecidos = gerente.getCameraCharacteristics(id)
            .get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP)
            ?.getOutputSizes(MediaCodec::class.java)
        return if (oferecidos?.contains(desejado) == true) desejado else tamanhoIdeal()
    }

    /** Sem codificador o app continua funcionando, so com a previa. */
    private fun criarCodificador(): CodificadorH264? = try {
        CodificadorH264(tamanhoDoVideo(), aoMedir) {
            SaidaDeVideo.enviar(it.dados, it.keyframe, it.tempoUs)
        }
    } catch (e: Exception) {
        Log.w(ETIQUETA, "Nao foi possivel criar o codificador", e)
        null
    }

    @Synchronized
    fun abrir(nova: Surface) {
        if (nova == superficie) return
        fechar()
        superficie = nova
        codificador = criarCodificador()
        conectar()
    }

    @Synchronized
    fun fechar() {
        geracao++
        superficie = null
        // Fechar o dispositivo tambem encerra a sessao de imagem.
        dispositivo?.close()
        dispositivo = null
        // So depois de fechar a camera, que desenha na entrada dele.
        codificador?.parar()
        codificador = null
    }

    fun encerrar() {
        fechar()
        thread.quitSafely()
    }

    // A tela so chama `abrir` depois de a permissao ser concedida, e um
    // eventual SecurityException e capturado abaixo.
    @SuppressLint("MissingPermission")
    @Synchronized
    private fun conectar() {
        val minha = geracao
        try {
            val id = idDaCamera() ?: error("aparelho sem camera")
            gerente.openCamera(
                id,
                executor,
                object : CameraDevice.StateCallback() {
                    override fun onOpened(camera: CameraDevice) = iniciarImagem(camera, minha)

                    override fun onDisconnected(camera: CameraDevice) = falhou(camera, minha)

                    override fun onError(camera: CameraDevice, error: Int) = falhou(camera, minha)
                },
            )
        } catch (e: Exception) {
            Log.w(ETIQUETA, "Nao foi possivel abrir a camera", e)
            falhou(null, minha)
        }
    }

    @Synchronized
    private fun iniciarImagem(camera: CameraDevice, minha: Int) {
        val destino = superficie
        if (minha != geracao || destino == null) {
            camera.close()
            return
        }
        dispositivo = camera
        try {
            // A camera desenha na tela e, ao mesmo tempo, no codificador.
            val destinos = listOfNotNull(destino, codificador?.entrada)
            val pedido = camera.createCaptureRequest(CameraDevice.TEMPLATE_RECORD)
                .apply { destinos.forEach { addTarget(it) } }
            camera.createCaptureSession(
                SessionConfiguration(
                    SessionConfiguration.SESSION_REGULAR,
                    destinos.map { OutputConfiguration(it) },
                    executor,
                    object : CameraCaptureSession.StateCallback() {
                        override fun onConfigured(session: CameraCaptureSession) =
                            repetir(session, pedido.build(), camera, minha)

                        override fun onConfigureFailed(session: CameraCaptureSession) {
                            // Se as duas saidas nao couberem, fica so a previa.
                            desistirDoCodificador(minha)
                            falhou(camera, minha)
                        }
                    },
                ),
            )
        } catch (e: Exception) {
            Log.w(ETIQUETA, "Nao foi possivel iniciar a imagem", e)
            falhou(camera, minha)
        }
    }

    @Synchronized
    private fun desistirDoCodificador(minha: Int) {
        if (minha != geracao) return
        codificador?.parar()
        codificador = null
    }

    @Synchronized
    private fun repetir(
        sessao: CameraCaptureSession,
        pedido: CaptureRequest,
        camera: CameraDevice,
        minha: Int,
    ) {
        if (minha != geracao) return
        try {
            sessao.setRepeatingRequest(pedido, null, fila)
            aoFalhar(false)
        } catch (e: Exception) {
            Log.w(ETIQUETA, "A imagem parou", e)
            falhou(camera, minha)
        }
    }

    /** Fecha e tenta de novo depois de um tempo, sem derrubar o app. */
    @Synchronized
    private fun falhou(camera: CameraDevice?, minha: Int) {
        camera?.close()
        if (minha != geracao) return
        dispositivo = null
        geracao++
        aoFalhar(true)
        val proxima = geracao
        fila.postDelayed({ tentarDeNovo(proxima) }, ESPERA_PARA_TENTAR_DE_NOVO)
    }

    @Synchronized
    private fun tentarDeNovo(esperada: Int) {
        if (esperada == geracao && superficie?.isValid == true) conectar()
    }
}

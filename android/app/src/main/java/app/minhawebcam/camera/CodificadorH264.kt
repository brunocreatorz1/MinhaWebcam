package app.minhawebcam.camera

import android.media.MediaCodec
import android.media.MediaCodecInfo
import android.media.MediaFormat
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.os.SystemClock
import android.util.Log
import android.util.Size
import android.view.Surface

private const val ETIQUETA = "MinhaWebcam"
private const val SEGUNDOS_ENTRE_KEYFRAMES = 2

/** Um quadro comprimido. Keyframes ja levam junto SPS e PPS. */
class QuadroCodificado(val dados: ByteArray, val keyframe: Boolean, val tempoUs: Long)

/**
 * Codificador H.264 pelo hardware do celular. A camera desenha em `entrada`
 * e cada quadro comprimido chega em `aoCodificar`, em uma thread propria.
 *
 * @param fps quadros por segundo combinados com o PC.
 * @param bitrate bits por segundo combinados com o PC.
 * @param aoMedir chamado cerca de uma vez por segundo com fps e kbps.
 */
class CodificadorH264(
    tamanho: Size,
    fps: Int,
    bitrate: Int,
    private val aoMedir: (Int, Int) -> Unit,
    private val aoCodificar: (QuadroCodificado) -> Unit = {},
) {
    private val thread = HandlerThread("codificador").apply { start() }
    private val codec = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)

    /** Superficie onde a camera deve desenhar. */
    val entrada: Surface

    @Volatile
    private var parado = false
    private var inicio = SystemClock.elapsedRealtime()
    private var quadros = 0
    private var bytes = 0L

    init {
        val formato = MediaFormat.createVideoFormat(
            MediaFormat.MIMETYPE_VIDEO_AVC,
            tamanho.width,
            tamanho.height,
        ).apply {
            setInteger(
                MediaFormat.KEY_COLOR_FORMAT,
                MediaCodecInfo.CodecCapabilities.COLOR_FormatSurface,
            )
            setInteger(MediaFormat.KEY_BIT_RATE, bitrate)
            setInteger(MediaFormat.KEY_FRAME_RATE, fps)
            setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, SEGUNDOS_ENTRE_KEYFRAMES)
            // Pouco atraso: tempo real e sem quadros que dependem do futuro.
            setInteger(MediaFormat.KEY_PRIORITY, 0)
            setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
            // O protocolo pede SPS e PPS junto de cada keyframe.
            setInteger(MediaFormat.KEY_PREPEND_HEADER_TO_SYNC_FRAMES, 1)
        }
        var superficie: Surface? = null
        try {
            codec.setCallback(respostas(), Handler(thread.looper))
            codec.configure(formato, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
            superficie = codec.createInputSurface()
            codec.start()
        } catch (e: Exception) {
            superficie?.release()
            codec.release()
            thread.quitSafely()
            throw e
        }
        entrada = superficie
    }

    /** Pede um quadro completo (usado quando o PC perder pacotes). */
    fun pedirKeyframe() {
        if (parado) return
        try {
            codec.setParameters(
                Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) },
            )
        } catch (e: IllegalStateException) {
            Log.w(ETIQUETA, "Codificador ja encerrado", e)
        }
    }

    fun parar() {
        if (parado) return
        parado = true
        try {
            codec.stop()
        } catch (e: IllegalStateException) {
            Log.w(ETIQUETA, "Codificador ja parado", e)
        }
        codec.release()
        entrada.release()
        thread.quitSafely()
    }

    private fun respostas() = object : MediaCodec.Callback() {
        // Com entrada por superficie, nao ha buffers de entrada para preencher.
        override fun onInputBufferAvailable(codec: MediaCodec, index: Int) = Unit

        override fun onOutputBufferAvailable(
            codec: MediaCodec,
            index: Int,
            info: MediaCodec.BufferInfo,
        ) {
            if (parado) return
            try {
                val buffer = codec.getOutputBuffer(index)
                val soConfiguracao = info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0
                if (buffer != null && info.size > 0 && !soConfiguracao) {
                    val dados = ByteArray(info.size)
                    buffer.position(info.offset)
                    buffer.get(dados)
                    val keyframe = info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0
                    aoCodificar(QuadroCodificado(dados, keyframe, info.presentationTimeUs))
                    medir(dados.size)
                }
                codec.releaseOutputBuffer(index, false)
            } catch (e: IllegalStateException) {
                // Pode acontecer se `parar` rodar ao mesmo tempo.
                Log.w(ETIQUETA, "Quadro descartado ao encerrar", e)
            }
        }

        override fun onError(codec: MediaCodec, e: MediaCodec.CodecException) {
            Log.w(ETIQUETA, "Falha no codificador", e)
        }

        override fun onOutputFormatChanged(codec: MediaCodec, format: MediaFormat) = Unit
    }

    private fun medir(tamanho: Int) {
        quadros++
        bytes += tamanho
        val agora = SystemClock.elapsedRealtime()
        val passou = agora - inicio
        if (passou < 1000) return
        aoMedir((quadros * 1000 / passou).toInt(), (bytes * 8 / passou).toInt())
        inicio = agora
        quadros = 0
        bytes = 0
    }
}

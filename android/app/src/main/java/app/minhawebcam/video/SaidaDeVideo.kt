package app.minhawebcam.video

import android.util.Log
import java.io.Closeable
import java.io.IOException
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.InetSocketAddress

/** Para onde vao os quadros durante uma sessao de `start_stream`. */
class DestinoDeVideo(ip: String, porta: Int, chave: ByteArray, sessao: Int) : Closeable {
    private val pacotes = PacotesDeVideo(chave, sessao)
    private val socket = DatagramSocket().apply { connect(InetSocketAddress(ip, porta)) }
    private var comecou = false

    /** Chamado somente pela thread do codificador. */
    fun enviar(dados: ByteArray, keyframe: Boolean, tempoUs: Long) {
        // O PC so consegue decodificar a partir de um keyframe.
        if (!comecou && !keyframe) return
        comecou = true
        try {
            pacotes.dividir(dados, keyframe, tempoUs)?.forEach {
                socket.send(DatagramPacket(it, it.size))
            }
        } catch (e: IOException) {
            // Rede caiu ou a sessao acabou: o quadro e descartado.
            Log.d("MinhaWebcam", "Quadro nao enviado", e)
        }
    }

    override fun close() = socket.close()
}

/** Qualidade combinada com o PC no `start_stream`. */
class ConfiguracaoDeVideo(
    val largura: Int,
    val altura: Int,
    val fps: Int,
    val bitrate: Int,
)

/** Liga a camera (que produz os quadros) a conexao (que diz o destino). */
object SaidaDeVideo {
    @Volatile
    private var atual: DestinoDeVideo? = null

    /** Quem sabe pedir um quadro completo ao codificador. */
    @Volatile
    private var aoPedirKeyframe: (() -> Unit)? = null

    fun registrarPedidoDeKeyframe(pedido: () -> Unit) {
        aoPedirKeyframe = pedido
    }

    /** O PC perdeu pacotes e pediu um keyframe novo. */
    fun pedirKeyframe() {
        aoPedirKeyframe?.invoke()
    }

    /** Quem sabe trocar a qualidade do codificador. */
    @Volatile
    private var aoConfigurar: ((ConfiguracaoDeVideo) -> Unit)? = null

    fun registrarConfiguracao(configurar: (ConfiguracaoDeVideo) -> Unit) {
        aoConfigurar = configurar
    }

    /** O PC escolheu a qualidade no `start_stream`: aplica no codificador. */
    fun aplicarConfiguracao(configuracao: ConfiguracaoDeVideo) {
        aoConfigurar?.invoke(configuracao)
    }

    @Synchronized
    fun ligar(destino: DestinoDeVideo) {
        atual = destino
    }

    /** So desliga se ninguem ligou outro destino depois. */
    @Synchronized
    fun desligar(destino: DestinoDeVideo) {
        if (atual === destino) atual = null
    }

    fun enviar(dados: ByteArray, keyframe: Boolean, tempoUs: Long) {
        atual?.enviar(dados, keyframe, tempoUs)
    }
}
